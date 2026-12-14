//! Meros official default modular composition and compatibility facade.
//!
//! `meros-core` only composes standard contracts with official default
//! implementations and exposes the compatibility public API during the M1–M4
//! migration. It does not define semantic rules of its own.
#![forbid(unsafe_code)]

mod bound_store;

use std::fmt;

use meros_codec_csr::CsrCodec;
pub use meros_derivation::Deriver;
use meros_derivation_transitive::TransitiveDeriver;
pub use meros_query::QueryEngine;
use meros_query_indexed::IndexedQuery;
pub use meros_store::{StoreRead, StoreWrite};
pub use meros_transaction::{TransactionControl, TransactionWrite, TransactionalStore};
pub use meros_types::{Capability, CapabilityProvider};

pub use bound_store::BoundStore;
pub use meros_codec::{CodecError, CodecRegistry};
pub use meros_derivation::Lineage;
pub use meros_provenance::Provenance;
pub use meros_query::StoreSnapshot;
pub use meros_schema::{AlgebraicAnnotation, Multiplicity, RoleSpec, RoleTarget, SchemaDef};
pub use meros_scope::ScopeView;
pub use meros_store_memory::{
    DynamicPredicate, ObjectRef, RelationId, RoleJoin, RoleJoinExt, SchemaId, ScopeId, Store,
    StoreId, Transaction, TypeKey,
};
pub use meros_types::{MerosError, ObjectId, Revision};

/// Required implementation profiles for the official default composition.
pub const REQUIRED_PROFILES: &[&str] = &[
    "store.base",
    "store.transactional",
    "query.base",
    "derivation.base",
    "derivation.transitive",
    "codec.base",
];

/// Error returned when assembling an invalid Meros composition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildError {
    /// A required capability profile is absent from all selected components.
    MissingCapability(&'static str),
    /// A selected component does not implement a supported standard version.
    UnsupportedStandard {
        standard: &'static str,
        version: &'static str,
    },
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingCapability(profile) => {
                write!(f, "missing required implementation capability: {profile}")
            }
            Self::UnsupportedStandard { standard, version } => {
                write!(f, "unsupported standard version: {standard} {version}")
            }
        }
    }
}

impl std::error::Error for BuildError {}

/// Official composed Meros system: store + query + derivation + codec.
pub struct MerosCore<S = Store, Q = IndexedQuery, D = TransitiveDeriver, C = CsrCodec> {
    store: S,
    query: Q,
    derivation: D,
    codec: C,
}

/// Assembly-time builder permitting compile-time/assembly-time replacement of
/// any official default component with a third-party implementation.
pub struct MerosCoreBuilder<S, Q, D, C> {
    store: S,
    query: Q,
    derivation: D,
    codec: C,
}

impl MerosCore<Store, IndexedQuery, TransitiveDeriver, CsrCodec> {
    /// Build the official default composition.
    pub fn builder() -> MerosCoreBuilder<Store, IndexedQuery, TransitiveDeriver, CsrCodec> {
        MerosCoreBuilder {
            store: Store::new(),
            query: IndexedQuery,
            derivation: TransitiveDeriver,
            codec: CsrCodec,
        }
    }
}

impl Default for MerosCore<Store, IndexedQuery, TransitiveDeriver, CsrCodec> {
    fn default() -> Self {
        Self {
            store: Store::new(),
            query: IndexedQuery,
            derivation: TransitiveDeriver,
            codec: CsrCodec,
        }
    }
}

impl<S, Q, D, C> MerosCoreBuilder<S, Q, D, C> {
    /// Replace the Store backend component.
    pub fn store<S2>(self, store: S2) -> MerosCoreBuilder<S2, Q, D, C> {
        MerosCoreBuilder {
            store,
            query: self.query,
            derivation: self.derivation,
            codec: self.codec,
        }
    }
    /// Replace the Query engine component.
    pub fn query<Q2>(self, query: Q2) -> MerosCoreBuilder<S, Q2, D, C> {
        MerosCoreBuilder {
            store: self.store,
            query,
            derivation: self.derivation,
            codec: self.codec,
        }
    }
    /// Replace the Derivation engine component.
    pub fn derivation<D2>(self, derivation: D2) -> MerosCoreBuilder<S, Q, D2, C> {
        MerosCoreBuilder {
            store: self.store,
            query: self.query,
            derivation,
            codec: self.codec,
        }
    }
    /// Replace the Codec component.
    pub fn codec<C2>(self, codec: C2) -> MerosCoreBuilder<S, Q, D, C2> {
        MerosCoreBuilder {
            store: self.store,
            query: self.query,
            derivation: self.derivation,
            codec,
        }
    }

    /// Validate capability/standard declarations and assemble the composition.
    pub fn build(self) -> Result<MerosCore<S, Q, D, C>, BuildError>
    where
        S: CapabilityProvider + StoreRead + StoreWrite,
        Q: CapabilityProvider + QueryEngine<S>,
        D: CapabilityProvider + Deriver<S>,
        C: CapabilityProvider,
    {
        let caps: [Capability; 4] = [
            S::capability(),
            Q::capability(),
            D::capability(),
            C::capability(),
        ];
        for cap in caps {
            if cap.version != "1.0" {
                return Err(BuildError::UnsupportedStandard {
                    standard: cap.standard,
                    version: cap.version,
                });
            }
        }
        for required in REQUIRED_PROFILES {
            if !caps.iter().any(|cap| cap.profiles.contains(required)) {
                return Err(BuildError::MissingCapability(required));
            }
        }
        Ok(MerosCore {
            store: self.store,
            query: self.query,
            derivation: self.derivation,
            codec: self.codec,
        })
    }
}

impl<S, Q, D, C> MerosCore<S, Q, D, C> {
    /// Borrow the selected Store backend.
    pub fn store(&self) -> &S {
        &self.store
    }
    /// Mutably borrow the selected Store backend.
    pub fn store_mut(&mut self) -> &mut S {
        &mut self.store
    }
    /// Borrow the selected Query engine.
    pub fn query(&self) -> &Q {
        &self.query
    }
    /// Borrow the selected Derivation engine.
    pub fn derivation(&self) -> &D {
        &self.derivation
    }
    /// Borrow the selected Codec component.
    pub fn codec(&self) -> &C {
        &self.codec
    }
    /// Consume the composition and return its parts.
    pub fn into_parts(self) -> (S, Q, D, C) {
        (self.store, self.query, self.derivation, self.codec)
    }
    /// Current committed revision.
    pub fn revision(&self) -> Revision
    where
        S: StoreRead,
    {
        self.store.revision()
    }
    /// Current snapshot anchor over the selected store.
    pub fn snapshot(&self) -> StoreSnapshot<'_, S>
    where
        S: StoreRead,
    {
        StoreSnapshot::new(&self.store)
    }
    /// Run the selected derivation engine over the store.
    pub fn derive(&mut self) -> Result<usize, MerosError>
    where
        S: StoreWrite,
        D: Deriver<S>,
    {
        self.derivation.derive(&mut self.store)
    }
    /// Query relation instances via the selected query engine.
    pub fn relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError>
    where
        S: StoreRead,
        Q: QueryEngine<S>,
    {
        self.query.relations_of(&self.store, schema_key)
    }
    /// Query data object ids by type key via the selected query engine.
    pub fn objects_of_type(&self, type_key: &str) -> Vec<ObjectId>
    where
        S: StoreRead,
        Q: QueryEngine<S>,
    {
        self.query.objects_of_type(&self.store, type_key)
    }
    /// Execute a transaction through the selected store backend.
    pub fn transaction<R>(
        &mut self,
        body: impl FnOnce(&mut S::Tx<'_>) -> Result<R, MerosError>,
    ) -> Result<R, MerosError>
    where
        S: TransactionalStore,
    {
        self.store.transaction(body)
    }
}
