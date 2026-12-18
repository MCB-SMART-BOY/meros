//! meros-core driver for the shared equivalent-control workload.
//!
//! Uses only public `meros-core` APIs: `BoundStore`/`Store`, `Transaction`,
//! `CodecRegistry`/CSR `export`/`recover`, `declare_algebra` + `derive`, and
//! `Lineage` queries. All workload inputs and assertions come from
//! `shared.rs`, identical to the plain std implementation.

use meros_core::{
    AlgebraicAnnotation, BoundStore, CodecError, CodecRegistry, DeriveExt, MerosError,
    Multiplicity, ObjectId, Provenance, RoleTarget, StoreId, Transaction, TypeKey,
};

use crate::shared::{Backend, LineageView, Prov, TxBackend};

// ---- meros-core driver adapter (public API only) ----

#[derive(Debug, PartialEq, Eq)]
struct Node(String);

fn encode_node(node: &Node) -> Result<Vec<u8>, CodecError> {
    let bytes = node.0.as_bytes();
    let len = u32::try_from(bytes.len())
        .map_err(|_| CodecError::Payload("node label exceeds u32".into()))?;
    let mut out = Vec::with_capacity(4 + bytes.len());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(bytes);
    Ok(out)
}

fn decode_node(bytes: &[u8]) -> Result<Node, CodecError> {
    if bytes.len() < 4 {
        return Err(CodecError::Payload("truncated node payload".into()));
    }
    let len = u32::from_le_bytes(bytes[..4].try_into().expect("four bytes")) as usize;
    if bytes.len() != 4 + len {
        return Err(CodecError::Payload("node payload length mismatch".into()));
    }
    let label = String::from_utf8(bytes[4..].to_vec())
        .map_err(|_| CodecError::Payload("node label is not utf8".into()))?;
    Ok(Node(label))
}

fn codec_registry() -> Result<CodecRegistry, String> {
    let mut registry = CodecRegistry::new();
    registry
        .register_payload_codec::<Node, _, _>("t.node", 1, encode_node, decode_node)
        .map_err(|error| error.to_string())?;
    Ok(registry)
}

fn oid(raw: u64) -> Result<ObjectId, String> {
    ObjectId::from_raw(raw).ok_or_else(|| "zero object id".to_owned())
}

fn to_prov(prov: Prov) -> Provenance {
    match prov {
        Prov::Declared => Provenance::Declared,
        Prov::Observed => Provenance::Observed,
        Prov::Derived => Provenance::Derived,
        Prov::Realized => Provenance::Realized,
    }
}

fn from_prov(prov: Provenance) -> Prov {
    match prov {
        Provenance::Declared => Prov::Declared,
        Provenance::Observed => Prov::Observed,
        Provenance::Derived => Prov::Derived,
        Provenance::Realized => Prov::Realized,
    }
}

fn err<T>(result: Result<T, MerosError>) -> Result<T, String> {
    result.map_err(|error| error.to_string())
}

pub struct MerosBackend {
    pub(crate) bound: BoundStore,
    registry: CodecRegistry,
}

pub struct MerosTx<'a> {
    tx: Transaction<'a>,
}

impl Backend for MerosBackend {
    type Tx<'a> = MerosTx<'a>;

    fn open(label: &str) -> Result<Self, String> {
        let store_id = StoreId::new(label.as_bytes()).map_err(|e| e.to_string())?;
        Ok(Self {
            bound: BoundStore::new(store_id),
            registry: codec_registry()?,
        })
    }

    fn revision(&self) -> u64 {
        self.bound.revision().as_u64()
    }

    fn register_type(&mut self, key: &str) -> Result<(), String> {
        err(self.bound.register_type::<Node>(key))
    }

    fn register_edge_schema(
        &mut self,
        schema: &str,
        from: &str,
        to: &str,
        target_type: &str,
    ) -> Result<(), String> {
        let target = RoleTarget::Data(TypeKey::from(target_type));
        err(self.bound.register_schema(
            schema,
            [
                (from, target.clone(), Multiplicity::ExactlyOne),
                (to, target, Multiplicity::ExactlyOne),
            ],
        ))
        .map(|_| ())
    }

    fn declare_transitive(&mut self, schema: &str, from: &str, to: &str) -> Result<(), String> {
        err(self.bound.declare_algebra(
            schema,
            AlgebraicAnnotation::Transitive {
                r_from: from.into(),
                r_to: to.into(),
            },
        ))
    }

    fn insert_node(&mut self, label: &str, provenance: Prov) -> Result<u64, String> {
        err(self
            .bound
            .insert(Node(label.to_owned()), to_prov(provenance)))
        .map(ObjectId::as_raw)
    }

    fn insert_bindings(
        &mut self,
        schema: &str,
        bindings: &[(&str, u64)],
        provenance: Prov,
    ) -> Result<u64, String> {
        let mut converted = Vec::with_capacity(bindings.len());
        for &(role, raw) in bindings {
            converted.push((role, oid(raw)?));
        }
        err(self
            .bound
            .insert_relation(schema, &converted, to_prov(provenance)))
        .map(|id| id.object_id().as_raw())
    }

    fn derive(&mut self) -> Result<usize, String> {
        err(self.bound.derive())
    }

    fn exists(&self, id: u64) -> bool {
        oid(id).is_ok_and(|id| self.bound.exists(id))
    }

    fn is_node(&self, id: u64) -> bool {
        oid(id).is_ok_and(|id| {
            self.bound.exists(id)
                && self.bound.type_key(id) == Some("t.node")
                && !self.bound.is_relation(id)
        })
    }

    fn is_relation(&self, id: u64) -> bool {
        oid(id).is_ok_and(|id| self.bound.is_relation(id))
    }

    fn node_label(&self, id: u64) -> Option<String> {
        let id = oid(id).ok()?;
        self.bound.get::<Node>(id).ok().map(|node| node.0.clone())
    }

    fn provenance_of(&self, id: u64) -> Option<Prov> {
        let id = oid(id).ok()?;
        self.bound.provenance_of(id).map(from_prov)
    }

    fn relations_of(&self, schema: &str) -> Result<Vec<u64>, String> {
        err(self.bound.relations_of(schema)).map(|iter| iter.map(ObjectId::as_raw).collect())
    }

    fn involving(&self, schema: &str, object: u64) -> Result<Vec<u64>, String> {
        let object = oid(object)?;
        err(self.bound.involving(schema, object)).map(|iter| iter.map(ObjectId::as_raw).collect())
    }

    fn involving_role(&self, schema: &str, role: &str, object: u64) -> Result<Vec<u64>, String> {
        let object = oid(object)?;
        err(self.bound.involving_role(schema, role, object))
            .map(|iter| iter.map(ObjectId::as_raw).collect())
    }

    fn bindings_of(&self, id: u64) -> Result<Vec<(String, u64)>, String> {
        let id = oid(id)?;
        err(self.bound.bindings_of(id)).map(|iter| {
            iter.map(|(role, object)| (role.to_owned(), object.as_raw()))
                .collect()
        })
    }

    fn find_equivalent(
        &self,
        schema: &str,
        bindings: &[(&str, u64)],
    ) -> Result<Option<u64>, String> {
        let mut converted = Vec::with_capacity(bindings.len());
        for &(role, raw) in bindings {
            converted.push((role, oid(raw)?));
        }
        err(self.bound.find_equivalent(schema, &converted)).map(|found| found.map(ObjectId::as_raw))
    }

    fn lineage_of(&self, id: u64) -> Option<LineageView> {
        let id = oid(id).ok()?;
        let lineage = self.bound.lineage_of(id)?;
        let AlgebraicAnnotation::Transitive { r_from, r_to } = lineage.rule();
        Some(LineageView {
            r_from: r_from.to_string(),
            r_to: r_to.to_string(),
            inputs: lineage.inputs().iter().map(|id| id.as_raw()).collect(),
            produced_at: lineage.produced_at().as_u64(),
        })
    }

    fn begin_tx(&mut self) -> Self::Tx<'_> {
        MerosTx {
            tx: self.bound.begin_transaction(),
        }
    }

    fn export(&self) -> Result<Vec<u8>, String> {
        self.bound.export(&self.registry).map_err(|e| e.to_string())
    }

    fn recover(bytes: &[u8], label: &str) -> Result<Self, String> {
        let store_id = StoreId::new(label.as_bytes()).map_err(|e| e.to_string())?;
        let registry = codec_registry()?;
        let bound =
            BoundStore::recover(bytes, &store_id, &registry).map_err(|error| error.to_string())?;
        Ok(Self { bound, registry })
    }
}

impl TxBackend for MerosTx<'_> {
    fn insert_node(&mut self, label: &str, provenance: Prov) -> Result<u64, String> {
        err(self.tx.insert(Node(label.to_owned()), to_prov(provenance))).map(ObjectId::as_raw)
    }

    fn insert_bindings(
        &mut self,
        schema: &str,
        bindings: &[(&str, u64)],
        provenance: Prov,
    ) -> Result<u64, String> {
        let mut converted = Vec::with_capacity(bindings.len());
        for &(role, raw) in bindings {
            converted.push((role, oid(raw)?));
        }
        err(self
            .tx
            .insert_relation(schema, &converted, to_prov(provenance)))
        .map(|id| id.object_id().as_raw())
    }

    fn remove(&mut self, id: u64) -> Result<(), String> {
        err(self.tx.remove(oid(id)?))
    }

    fn commit(self) -> Result<(), String> {
        err(self.tx.commit())
    }

    fn rollback(&mut self) {
        self.tx.rollback();
    }
}

// ---- meros driver equivalence test ----

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plain::PlainBackend;
    use crate::shared::{SMALL_SCALE, run_workload};

    #[test]
    fn meros_driver_matches_plain_workload_assertions() {
        let plain = run_workload::<PlainBackend>(&SMALL_SCALE);
        let meros = run_workload::<MerosBackend>(&SMALL_SCALE);
        assert_eq!(plain.checks, meros.checks);
        assert_eq!(plain.product_count, meros.product_count);
        assert_eq!(plain.relation_count, meros.relation_count);
        assert_eq!(plain.final_revision, meros.final_revision);
        assert!(meros.checks > 0);
    }
}
