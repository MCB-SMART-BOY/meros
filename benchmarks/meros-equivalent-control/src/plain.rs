//! Plain Rust (std-only, no meros-core) controlled state library.
//!
//! Implements the same guarantees as the meros-core side of the workload:
//! monotonic never-reused identity, schema/role/cardinality/target/reference
//! validation, atomic transactions with incremental undo, deterministic
//! transitive derive with lineage, indexed queries, and a versioned checked
//! binary snapshot. The `PlainBackend` adapter at the end exposes the shared
//! workload trait; the workload and assertions live in `shared.rs`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

// ---- plain state library implementation (std-only, no meros-core) ----

const MAGIC: &[u8; 8] = b"PLAINCTL";
const FORMAT_VERSION: u32 = 1;
const NODE_TYPE: &str = "t.node";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provenance {
    Declared,
    Observed,
    Derived,
    Realized,
}

impl Provenance {
    fn tag(self) -> u8 {
        match self {
            Self::Declared => 1,
            Self::Observed => 2,
            Self::Derived => 3,
            Self::Realized => 4,
        }
    }

    fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            1 => Some(Self::Declared),
            2 => Some(Self::Observed),
            3 => Some(Self::Derived),
            4 => Some(Self::Realized),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlainError {
    NotFound(u64),
    NotRelation(u64),
    SchemaNotFound(String),
    SchemaExists(String),
    UnknownRole(String),
    MissingRole(String),
    DuplicateBinding(String, u64),
    MultiplicityViolation {
        role: String,
        actual: usize,
    },
    TypeMismatch {
        object: u64,
        role: String,
        expected: String,
        actual: String,
    },
    Referenced {
        object: u64,
        blockers: Vec<u64>,
    },
    UnregisteredType(String),
    InvalidSchema(&'static str),
    Version(u32),
    LabelMismatch,
    CounterExhausted,
    Format(&'static str),
}

impl fmt::Display for PlainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for PlainError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Multiplicity {
    ExactlyOne,
    AtMostOne,
    ZeroOrMore,
    OneOrMore,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Any,
    Data(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleSpec {
    pub name: String,
    pub target: Target,
    pub multiplicity: Multiplicity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    Transitive { r_from: String, r_to: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schema {
    pub roles: Vec<RoleSpec>,
    pub rule: Option<Rule>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeData {
    pub label: String,
    pub provenance: Provenance,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationRecord {
    pub schema: String,
    pub bindings: Vec<(String, u64)>,
    pub provenance: Provenance,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lineage {
    pub rule: Rule,
    pub inputs: BTreeSet<u64>,
    pub produced_at: u64,
}

pub struct Store {
    label: String,
    next_id: u64,
    revision: u64,
    type_keys: BTreeSet<String>,
    schemas: BTreeMap<String, Schema>,
    nodes: BTreeMap<u64, NodeData>,
    relations: BTreeMap<u64, RelationRecord>,
    lineages: BTreeMap<u64, Lineage>,
    by_schema: BTreeMap<String, BTreeSet<u64>>,
    participations: BTreeMap<u64, BTreeSet<u64>>,
    by_schema_participant: BTreeMap<(String, u64), BTreeSet<u64>>,
    by_schema_role_participant: BTreeMap<(String, String, u64), BTreeSet<u64>>,
}

fn unindex<K: Ord>(map: &mut BTreeMap<K, BTreeSet<u64>>, key: &K, id: u64) {
    let empty = match map.get_mut(key) {
        Some(set) => {
            set.remove(&id);
            set.is_empty()
        }
        None => false,
    };
    if empty {
        map.remove(key);
    }
}

impl Store {
    pub fn new(label: &str) -> Self {
        Self {
            label: label.to_owned(),
            next_id: 1,
            revision: 0,
            type_keys: BTreeSet::new(),
            schemas: BTreeMap::new(),
            nodes: BTreeMap::new(),
            relations: BTreeMap::new(),
            lineages: BTreeMap::new(),
            by_schema: BTreeMap::new(),
            participations: BTreeMap::new(),
            by_schema_participant: BTreeMap::new(),
            by_schema_role_participant: BTreeMap::new(),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn advance_revision(&mut self) {
        self.revision = self
            .revision
            .checked_add(1)
            .expect("revision space exhausted");
    }

    fn allocate_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1).expect("id space exhausted");
        id
    }

    pub fn register_type(&mut self, key: &str) -> Result<(), PlainError> {
        if self.type_keys.insert(key.to_owned()) {
            self.advance_revision();
        }
        Ok(())
    }

    fn validate_schema_def(&self, schema: &Schema) -> Result<(), PlainError> {
        if schema.roles.is_empty() {
            return Err(PlainError::InvalidSchema("schema has no roles"));
        }
        let mut names = BTreeSet::new();
        for role in &schema.roles {
            if role.name.is_empty() || !names.insert(role.name.as_str()) {
                return Err(PlainError::InvalidSchema("empty or duplicate role"));
            }
            if let Target::Data(key) = &role.target
                && !self.type_keys.contains(key)
            {
                return Err(PlainError::UnregisteredType(key.clone()));
            }
        }
        if let Some(Rule::Transitive { r_from, r_to }) = &schema.rule {
            if !names.contains(r_from.as_str()) || !names.contains(r_to.as_str()) {
                return Err(PlainError::InvalidSchema("annotation role undeclared"));
            }
            if r_from == r_to || schema.roles.len() != 2 {
                return Err(PlainError::InvalidSchema("incompatible annotation"));
            }
        }
        Ok(())
    }

    pub fn register_schema(&mut self, key: &str, roles: Vec<RoleSpec>) -> Result<(), PlainError> {
        if self.schemas.contains_key(key) {
            return Err(PlainError::SchemaExists(key.to_owned()));
        }
        let schema = Schema { roles, rule: None };
        self.validate_schema_def(&schema)?;
        self.schemas.insert(key.to_owned(), schema);
        self.advance_revision();
        Ok(())
    }

    pub fn declare_algebra(&mut self, key: &str, rule: Rule) -> Result<(), PlainError> {
        let schema = self
            .schemas
            .get(key)
            .ok_or_else(|| PlainError::SchemaNotFound(key.to_owned()))?;
        let Rule::Transitive { r_from, r_to } = &rule;
        for role in [r_from, r_to] {
            if !schema.roles.iter().any(|spec| spec.name == *role) {
                return Err(PlainError::UnknownRole(role.clone()));
            }
        }
        if schema.rule.is_some() || r_from == r_to || schema.roles.len() != 2 {
            return Err(PlainError::InvalidSchema("incompatible annotation"));
        }
        if let Some(schema) = self.schemas.get_mut(key) {
            schema.rule = Some(rule);
        }
        self.advance_revision();
        Ok(())
    }

    fn validate_bindings(
        &self,
        schema_key: &str,
        bindings: &[(&str, u64)],
    ) -> Result<(), PlainError> {
        let schema = self
            .schemas
            .get(schema_key)
            .ok_or_else(|| PlainError::SchemaNotFound(schema_key.to_owned()))?;
        let mut seen_pairs = BTreeSet::new();
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for &(role, object) in bindings {
            let spec = schema
                .roles
                .iter()
                .find(|spec| spec.name == role)
                .ok_or_else(|| PlainError::UnknownRole(role.to_owned()))?;
            if !self.nodes.contains_key(&object) && !self.relations.contains_key(&object) {
                return Err(PlainError::NotFound(object));
            }
            if !seen_pairs.insert((role, object)) {
                return Err(PlainError::DuplicateBinding(role.to_owned(), object));
            }
            if let Target::Data(expected) = &spec.target
                && (!self.nodes.contains_key(&object) || expected != NODE_TYPE)
            {
                let actual = if self.nodes.contains_key(&object) {
                    NODE_TYPE.to_owned()
                } else {
                    "relation".to_owned()
                };
                return Err(PlainError::TypeMismatch {
                    object,
                    role: role.to_owned(),
                    expected: expected.clone(),
                    actual,
                });
            }
            *counts.entry(role).or_insert(0) += 1;
        }
        for spec in &schema.roles {
            let actual = counts.get(spec.name.as_str()).copied().unwrap_or(0);
            let ok = match spec.multiplicity {
                Multiplicity::ExactlyOne => actual == 1,
                Multiplicity::AtMostOne => actual <= 1,
                Multiplicity::ZeroOrMore => true,
                Multiplicity::OneOrMore => actual >= 1,
            };
            if !ok {
                if actual == 0 {
                    return Err(PlainError::MissingRole(spec.name.clone()));
                }
                return Err(PlainError::MultiplicityViolation {
                    role: spec.name.clone(),
                    actual,
                });
            }
        }
        Ok(())
    }

    fn insert_node_inner(
        &mut self,
        label: &str,
        provenance: Provenance,
    ) -> Result<u64, PlainError> {
        if !self.type_keys.contains(NODE_TYPE) {
            return Err(PlainError::UnregisteredType(NODE_TYPE.to_owned()));
        }
        let id = self.allocate_id();
        self.nodes.insert(
            id,
            NodeData {
                label: label.to_owned(),
                provenance,
            },
        );
        Ok(id)
    }

    pub fn insert_node(&mut self, label: &str, provenance: Provenance) -> Result<u64, PlainError> {
        let id = self.insert_node_inner(label, provenance)?;
        self.advance_revision();
        Ok(id)
    }

    fn insert_relation_inner(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, u64)],
        provenance: Provenance,
    ) -> Result<u64, PlainError> {
        self.validate_bindings(schema_key, bindings)?;
        let id = self.allocate_id();
        let record = RelationRecord {
            schema: schema_key.to_owned(),
            bindings: bindings
                .iter()
                .map(|&(role, object)| (role.to_owned(), object))
                .collect(),
            provenance,
        };
        self.index_relation(id, &record);
        self.relations.insert(id, record);
        Ok(id)
    }

    pub fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, u64)],
        provenance: Provenance,
    ) -> Result<u64, PlainError> {
        let id = self.insert_relation_inner(schema_key, bindings, provenance)?;
        self.advance_revision();
        Ok(id)
    }

    fn index_relation(&mut self, id: u64, relation: &RelationRecord) {
        self.by_schema
            .entry(relation.schema.clone())
            .or_default()
            .insert(id);
        for (role, object) in &relation.bindings {
            self.participations.entry(*object).or_default().insert(id);
            self.by_schema_participant
                .entry((relation.schema.clone(), *object))
                .or_default()
                .insert(id);
            self.by_schema_role_participant
                .entry((relation.schema.clone(), role.clone(), *object))
                .or_default()
                .insert(id);
        }
    }

    fn unindex_relation(&mut self, id: u64, relation: &RelationRecord) {
        unindex(&mut self.by_schema, &relation.schema, id);
        for (role, object) in &relation.bindings {
            unindex(&mut self.participations, object, id);
            unindex(
                &mut self.by_schema_participant,
                &(relation.schema.clone(), *object),
                id,
            );
            unindex(
                &mut self.by_schema_role_participant,
                &(relation.schema.clone(), role.clone(), *object),
                id,
            );
        }
    }

    fn check_removable(&self, id: u64) -> Result<(), PlainError> {
        if !self.nodes.contains_key(&id) && !self.relations.contains_key(&id) {
            return Err(PlainError::NotFound(id));
        }
        let blockers: Vec<u64> = self
            .participations
            .get(&id)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default();
        if !blockers.is_empty() {
            return Err(PlainError::Referenced {
                object: id,
                blockers,
            });
        }
        Ok(())
    }

    fn apply_remove(&mut self, id: u64) {
        if let Some(relation) = self.relations.remove(&id) {
            self.unindex_relation(id, &relation);
        } else {
            self.nodes.remove(&id);
        }
        self.lineages.remove(&id);
    }

    #[allow(dead_code)]
    pub fn remove(&mut self, id: u64) -> Result<(), PlainError> {
        self.check_removable(id)?;
        self.apply_remove(id);
        self.advance_revision();
        Ok(())
    }

    pub fn exists(&self, id: u64) -> bool {
        self.nodes.contains_key(&id) || self.relations.contains_key(&id)
    }

    pub fn is_node(&self, id: u64) -> bool {
        self.nodes.contains_key(&id)
    }

    pub fn is_relation(&self, id: u64) -> bool {
        self.relations.contains_key(&id)
    }

    pub fn node_label(&self, id: u64) -> Option<&str> {
        self.nodes.get(&id).map(|node| node.label.as_str())
    }

    pub fn provenance_of(&self, id: u64) -> Option<Provenance> {
        self.nodes
            .get(&id)
            .map(|node| node.provenance)
            .or_else(|| self.relations.get(&id).map(|rel| rel.provenance))
    }

    pub fn lineage_of(&self, id: u64) -> Option<&Lineage> {
        self.lineages.get(&id)
    }

    pub fn relations_of(&self, schema_key: &str) -> Result<Vec<u64>, PlainError> {
        if !self.schemas.contains_key(schema_key) {
            return Err(PlainError::SchemaNotFound(schema_key.to_owned()));
        }
        Ok(self
            .by_schema
            .get(schema_key)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default())
    }

    pub fn involving(&self, schema_key: &str, object: u64) -> Result<Vec<u64>, PlainError> {
        if !self.schemas.contains_key(schema_key) {
            return Err(PlainError::SchemaNotFound(schema_key.to_owned()));
        }
        if !self.exists(object) {
            return Err(PlainError::NotFound(object));
        }
        Ok(self
            .by_schema_participant
            .get(&(schema_key.to_owned(), object))
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default())
    }

    pub fn involving_role(
        &self,
        schema_key: &str,
        role: &str,
        object: u64,
    ) -> Result<Vec<u64>, PlainError> {
        let schema = self
            .schemas
            .get(schema_key)
            .ok_or_else(|| PlainError::SchemaNotFound(schema_key.to_owned()))?;
        if !schema.roles.iter().any(|spec| spec.name == role) {
            return Err(PlainError::UnknownRole(role.to_owned()));
        }
        if !self.exists(object) {
            return Err(PlainError::NotFound(object));
        }
        Ok(self
            .by_schema_role_participant
            .get(&(schema_key.to_owned(), role.to_owned(), object))
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default())
    }

    pub fn bindings_of(&self, id: u64) -> Result<Vec<(&str, u64)>, PlainError> {
        if let Some(relation) = self.relations.get(&id) {
            Ok(relation
                .bindings
                .iter()
                .map(|(role, object)| (role.as_str(), *object))
                .collect())
        } else if self.nodes.contains_key(&id) {
            Err(PlainError::NotRelation(id))
        } else {
            Err(PlainError::NotFound(id))
        }
    }

    pub fn find_equivalent(
        &self,
        schema_key: &str,
        bindings: &[(&str, u64)],
    ) -> Result<Option<u64>, PlainError> {
        let schema = self
            .schemas
            .get(schema_key)
            .ok_or_else(|| PlainError::SchemaNotFound(schema_key.to_owned()))?;
        let mut query: BTreeMap<&str, BTreeSet<u64>> = BTreeMap::new();
        for &(role, object) in bindings {
            if !schema.roles.iter().any(|spec| spec.name == role) {
                return Err(PlainError::UnknownRole(role.to_owned()));
            }
            if !self.exists(object) {
                return Err(PlainError::NotFound(object));
            }
            query.entry(role).or_default().insert(object);
        }
        let mut candidates: Option<BTreeSet<u64>> = None;
        for &(role, object) in bindings {
            let hits: BTreeSet<u64> = self
                .by_schema_role_participant
                .get(&(schema_key.to_owned(), role.to_owned(), object))
                .cloned()
                .unwrap_or_default();
            candidates = Some(match candidates {
                Some(previous) => previous.intersection(&hits).copied().collect(),
                None => hits,
            });
        }
        let candidates: BTreeSet<u64> = match candidates {
            Some(set) => set,
            None => self.by_schema.get(schema_key).cloned().unwrap_or_default(),
        };
        for id in candidates {
            let relation = &self.relations[&id];
            let mut groups: BTreeMap<&str, BTreeSet<u64>> = BTreeMap::new();
            for (role, object) in &relation.bindings {
                groups.entry(role.as_str()).or_default().insert(*object);
            }
            if groups == query {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    pub fn derive(&mut self) -> Result<usize, PlainError> {
        self.derive_measured(|| {})
    }

    fn derive_measured(&mut self, planned: impl FnOnce()) -> Result<usize, PlainError> {
        let annotated: Vec<(String, Rule)> = self
            .schemas
            .iter()
            .filter_map(|(key, schema)| schema.rule.clone().map(|rule| (key.clone(), rule)))
            .collect();
        let mut batches = Vec::new();
        for (key, rule) in annotated {
            let plans = self.compute_transitive_plans(&key, &rule);
            if !plans.is_empty() {
                batches.push((key, rule, plans));
            }
        }
        planned();
        if batches.is_empty() {
            return Ok(0);
        }
        let produced_at = self
            .revision
            .checked_add(1)
            .ok_or(PlainError::CounterExhausted)?;
        let mut total = 0usize;
        for (key, rule, plans) in batches {
            let Rule::Transitive { r_from, r_to } = &rule;
            let role_from = r_from.clone();
            let role_to = r_to.clone();
            let mut ids: Vec<u64> = Vec::with_capacity(plans.len());
            for plan in &plans {
                let id = self.insert_relation_inner(
                    &key,
                    &[(&role_from, plan.x), (&role_to, plan.z)],
                    Provenance::Derived,
                )?;
                let resolve = |trigger: TriggerRef| match trigger {
                    TriggerRef::Base(id) => id,
                    TriggerRef::Derived(index) => ids[index],
                };
                let first = resolve(plan.trig1);
                let second = resolve(plan.trig2);
                self.lineages.insert(
                    id,
                    Lineage {
                        rule: rule.clone(),
                        inputs: [first, second].into_iter().collect(),
                        produced_at,
                    },
                );
                ids.push(id);
            }
            total += ids.len();
        }
        self.advance_revision();
        Ok(total)
    }

    fn compute_transitive_plans(&self, schema_key: &str, rule: &Rule) -> Vec<Plan> {
        let Rule::Transitive { r_from, r_to } = rule;
        let mut out: BTreeMap<u64, BTreeMap<u64, TriggerRef>> = BTreeMap::new();
        let mut facts: BTreeSet<(u64, u64)> = BTreeSet::new();
        let mut worklist: VecDeque<(u64, u64, TriggerRef)> = VecDeque::new();
        let instances: Vec<u64> = self
            .by_schema
            .get(schema_key)
            .map(|set| set.iter().copied().collect())
            .unwrap_or_default();
        for instance in instances {
            let Some(relation) = self.relations.get(&instance) else {
                continue;
            };
            let mut from = None;
            let mut to = None;
            let mut multi = false;
            for (role, object) in &relation.bindings {
                let seen = if role == r_from {
                    from.replace(*object)
                } else if role == r_to {
                    to.replace(*object)
                } else {
                    continue;
                };
                if seen.is_some() {
                    multi = true;
                }
            }
            let (Some(x), Some(y)) = (from, to) else {
                continue;
            };
            if multi {
                continue;
            }
            if facts.insert((x, y)) {
                out.entry(x)
                    .or_default()
                    .insert(y, TriggerRef::Base(instance));
                worklist.push_back((x, y, TriggerRef::Base(instance)));
            }
        }
        let mut products = Vec::new();
        while let Some((a, b, trig1)) = worklist.pop_front() {
            let nexts: Vec<(u64, TriggerRef)> = out
                .get(&b)
                .map(|row| row.iter().map(|(&to, &trig)| (to, trig)).collect())
                .unwrap_or_default();
            for (c, trig2) in nexts {
                let pair = (a, c);
                if facts.contains(&pair) {
                    continue;
                }
                if matches!(
                    self.find_equivalent(schema_key, &[(r_from.as_str(), a), (r_to.as_str(), c)]),
                    Ok(Some(_))
                ) {
                    continue;
                }
                facts.insert(pair);
                let index = products.len();
                out.entry(a)
                    .or_default()
                    .insert(c, TriggerRef::Derived(index));
                products.push(Plan {
                    x: a,
                    z: c,
                    trig1,
                    trig2,
                });
                worklist.push_back((a, c, TriggerRef::Derived(index)));
            }
        }
        products
    }

    pub fn export(&self) -> Result<Vec<u8>, PlainError> {
        let mut writer = Writer::new();
        writer.raw(MAGIC);
        writer.u32(FORMAT_VERSION);
        writer.string(&self.label)?;
        writer.u64(self.revision);
        writer.u64(self.next_id);
        writer.count(self.type_keys.len())?;
        for key in &self.type_keys {
            writer.string(key)?;
        }
        writer.count(self.schemas.len())?;
        for (key, schema) in &self.schemas {
            writer.string(key)?;
            writer.count(schema.roles.len())?;
            for role in &schema.roles {
                writer.string(&role.name)?;
                match &role.target {
                    Target::Any => writer.u8(0),
                    Target::Data(key) => {
                        writer.u8(1);
                        writer.string(key)?;
                    }
                }
                writer.u8(match role.multiplicity {
                    Multiplicity::ExactlyOne => 1,
                    Multiplicity::AtMostOne => 2,
                    Multiplicity::ZeroOrMore => 3,
                    Multiplicity::OneOrMore => 4,
                });
            }
            match &schema.rule {
                None => writer.u8(0),
                Some(Rule::Transitive { r_from, r_to }) => {
                    writer.u8(1);
                    writer.string(r_from)?;
                    writer.string(r_to)?;
                }
            }
        }
        writer.count(self.nodes.len())?;
        for (&id, node) in &self.nodes {
            writer.u64(id);
            writer.string(&node.label)?;
            writer.u8(node.provenance.tag());
        }
        writer.count(self.relations.len())?;
        for (&id, relation) in &self.relations {
            writer.u64(id);
            writer.string(&relation.schema)?;
            writer.count(relation.bindings.len())?;
            for (role, object) in &relation.bindings {
                writer.string(role)?;
                writer.u64(*object);
            }
            writer.u8(relation.provenance.tag());
        }
        writer.count(self.lineages.len())?;
        for (&product, lineage) in &self.lineages {
            writer.u64(product);
            match &lineage.rule {
                Rule::Transitive { r_from, r_to } => {
                    writer.u8(1);
                    writer.string(r_from)?;
                    writer.string(r_to)?;
                }
            }
            writer.count(lineage.inputs.len())?;
            for input in &lineage.inputs {
                writer.u64(*input);
            }
            writer.u64(lineage.produced_at);
        }
        let checksum = fnv1a(&writer.bytes);
        writer.u64(checksum);
        Ok(writer.bytes)
    }

    pub fn recover(bytes: &[u8], expected_label: &str) -> Result<Self, PlainError> {
        if bytes.len() < 8 + 4 + 8 {
            return Err(PlainError::Format("truncated header"));
        }
        if &bytes[..8] != MAGIC {
            return Err(PlainError::Format("bad magic"));
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().expect("four bytes"));
        if version != FORMAT_VERSION {
            return Err(PlainError::Version(version));
        }
        let split = bytes.len() - 8;
        let stored = u64::from_le_bytes(bytes[split..].try_into().expect("eight bytes"));
        if fnv1a(&bytes[..split]) != stored {
            return Err(PlainError::Format("checksum mismatch"));
        }
        let mut reader = Reader::new(&bytes[12..split]);
        let label = reader.string()?;
        if label != expected_label {
            return Err(PlainError::LabelMismatch);
        }
        let revision = reader.u64()?;
        let next_id = reader.u64()?;
        if revision == u64::MAX || next_id == u64::MAX {
            return Err(PlainError::CounterExhausted);
        }
        if next_id == 0 {
            return Err(PlainError::Format("invalid next_id"));
        }
        let mut store = Store::new(&label);
        store.revision = revision;
        store.next_id = next_id;

        let type_count = reader.count()?;
        for _ in 0..type_count {
            let key = reader.string()?;
            if !store.type_keys.insert(key) {
                return Err(PlainError::Format("duplicate type key"));
            }
        }
        let schema_count = reader.count()?;
        for _ in 0..schema_count {
            let key = reader.string()?;
            let role_count = reader.count()?;
            let mut roles = Vec::with_capacity(role_count.min(1024));
            for _ in 0..role_count {
                let name = reader.string()?;
                let target = match reader.u8()? {
                    0 => Target::Any,
                    1 => Target::Data(reader.string()?),
                    _ => return Err(PlainError::Format("unknown target tag")),
                };
                let multiplicity = match reader.u8()? {
                    1 => Multiplicity::ExactlyOne,
                    2 => Multiplicity::AtMostOne,
                    3 => Multiplicity::ZeroOrMore,
                    4 => Multiplicity::OneOrMore,
                    _ => return Err(PlainError::Format("unknown multiplicity tag")),
                };
                roles.push(RoleSpec {
                    name,
                    target,
                    multiplicity,
                });
            }
            let rule = match reader.u8()? {
                0 => None,
                1 => Some(Rule::Transitive {
                    r_from: reader.string()?,
                    r_to: reader.string()?,
                }),
                _ => return Err(PlainError::Format("unknown algebra tag")),
            };
            let schema = Schema { roles, rule };
            store.validate_schema_def(&schema)?;
            if store.schemas.insert(key, schema).is_some() {
                return Err(PlainError::Format("duplicate schema"));
            }
        }
        let node_count = reader.count()?;
        for _ in 0..node_count {
            let id = reader.u64()?;
            let label = reader.string()?;
            let provenance = Provenance::from_tag(reader.u8()?)
                .ok_or(PlainError::Format("unknown provenance"))?;
            if id == 0 || id >= next_id || store.exists(id) {
                return Err(PlainError::Format("node id out of range or duplicate"));
            }
            store.nodes.insert(id, NodeData { label, provenance });
        }
        let relation_count = reader.count()?;
        for _ in 0..relation_count {
            let id = reader.u64()?;
            if id == 0 || id >= next_id || store.exists(id) {
                return Err(PlainError::Format("relation id out of range or duplicate"));
            }
            let schema = reader.string()?;
            let binding_count = reader.count()?;
            let mut bindings = Vec::with_capacity(binding_count.min(64));
            for _ in 0..binding_count {
                bindings.push((reader.string()?, reader.u64()?));
            }
            let provenance = Provenance::from_tag(reader.u8()?)
                .ok_or(PlainError::Format("unknown provenance"))?;
            store.relations.insert(
                id,
                RelationRecord {
                    schema,
                    bindings,
                    provenance,
                },
            );
        }
        let lineage_count = reader.count()?;
        for _ in 0..lineage_count {
            let product = reader.u64()?;
            match reader.u8()? {
                1 => {}
                _ => return Err(PlainError::Format("unknown lineage rule tag")),
            }
            let rule = Rule::Transitive {
                r_from: reader.string()?,
                r_to: reader.string()?,
            };
            let input_count = reader.count()?;
            let mut inputs = BTreeSet::new();
            for _ in 0..input_count {
                inputs.insert(reader.u64()?);
            }
            let produced_at = reader.u64()?;
            if store
                .lineages
                .insert(
                    product,
                    Lineage {
                        rule,
                        inputs,
                        produced_at,
                    },
                )
                .is_some()
            {
                return Err(PlainError::Format("duplicate lineage"));
            }
        }
        if reader.remaining() != 0 {
            return Err(PlainError::Format("trailing bytes"));
        }
        for relation in store.relations.values() {
            let pairs: Vec<(&str, u64)> = relation
                .bindings
                .iter()
                .map(|(role, object)| (role.as_str(), *object))
                .collect();
            store.validate_bindings(&relation.schema, &pairs)?;
        }
        store.validate_lineages()?;
        let relations: Vec<(u64, RelationRecord)> = store
            .relations
            .iter()
            .map(|(&id, relation)| (id, relation.clone()))
            .collect();
        for (id, relation) in relations {
            store.index_relation(id, &relation);
        }
        Ok(store)
    }

    fn validate_lineages(&self) -> Result<(), PlainError> {
        for (&product, lineage) in &self.lineages {
            let relation = match self.relations.get(&product) {
                Some(relation) if relation.provenance == Provenance::Derived => relation,
                _ => {
                    return Err(PlainError::Format(
                        "lineage product is not Derived relation",
                    ));
                }
            };
            let schema = self
                .schemas
                .get(&relation.schema)
                .ok_or(PlainError::Format("lineage product schema missing"))?;
            if schema.rule.as_ref() != Some(&lineage.rule) {
                return Err(PlainError::Format("lineage rule mismatch"));
            }
            let Rule::Transitive { r_from, r_to } = &lineage.rule;
            if lineage.inputs.len() != 2 {
                return Err(PlainError::Format("lineage needs exactly two inputs"));
            }
            if lineage.produced_at == 0 || lineage.produced_at > self.revision {
                return Err(PlainError::Format("lineage produced_at out of range"));
            }
            for &input in &lineage.inputs {
                if input == 0 || input >= self.next_id || input >= product {
                    return Err(PlainError::Format("lineage input identity out of bounds"));
                }
                if let Some(input_rel) = self.relations.get(&input) {
                    if input_rel.schema != relation.schema {
                        return Err(PlainError::Format("lineage input schema mismatch"));
                    }
                    if self
                        .lineages
                        .get(&input)
                        .is_some_and(|l| l.produced_at > lineage.produced_at)
                    {
                        return Err(PlainError::Format("lineage produced_at order"));
                    }
                } else if self.nodes.contains_key(&input) {
                    return Err(PlainError::Format("lineage input is not a relation"));
                }
            }
            let (p_from, p_to) = rule_bindings(relation, r_from, r_to)
                .ok_or(PlainError::Format("product bindings invalid"))?;
            let live: Vec<u64> = lineage
                .inputs
                .iter()
                .copied()
                .filter(|id| self.relations.contains_key(id))
                .collect();
            let mut live_edges = Vec::new();
            for &input in &live {
                let edge = rule_bindings(&self.relations[&input], r_from, r_to)
                    .ok_or(PlainError::Format("lineage input bindings invalid"))?;
                live_edges.push(edge);
            }
            if let [(a0, a1), (b0, b1)] = live_edges.as_slice() {
                let compose = (*a0 == p_from && *a1 == *b0 && *b1 == p_to)
                    || (*b0 == p_from && *b1 == *a0 && *a1 == p_to);
                if !compose {
                    return Err(PlainError::Format("lineage inputs do not compose"));
                }
            }
        }
        Ok(())
    }

    pub fn begin_transaction(&mut self) -> Tx<'_> {
        Tx {
            store: self,
            undo: Vec::new(),
            aborted: None,
            committed: false,
        }
    }
}

fn rule_bindings(relation: &RelationRecord, r_from: &str, r_to: &str) -> Option<(u64, u64)> {
    let mut from = None;
    let mut to = None;
    for (role, object) in &relation.bindings {
        let seen = if role == r_from {
            from.replace(*object)
        } else if role == r_to {
            to.replace(*object)
        } else {
            continue;
        };
        if seen.is_some() {
            return None;
        }
    }
    Some((from?, to?))
}

#[derive(Clone, Copy)]
enum TriggerRef {
    Base(u64),
    Derived(usize),
}

struct Plan {
    x: u64,
    z: u64,
    trig1: TriggerRef,
    trig2: TriggerRef,
}

enum Undo {
    InsertedNode(u64),
    InsertedRelation(u64),
    RemovedNode(u64, NodeData),
    RemovedRelation(u64, RelationRecord, Option<Lineage>),
}

pub struct Tx<'a> {
    store: &'a mut Store,
    undo: Vec<Undo>,
    aborted: Option<PlainError>,
    committed: bool,
}

impl Tx<'_> {
    fn rejection(&self) -> Option<PlainError> {
        self.aborted.clone()
    }

    fn abort_with(&mut self, error: PlainError) -> PlainError {
        if self.aborted.is_none() {
            self.aborted = Some(error.clone());
        }
        error
    }

    fn restore(&mut self) {
        for record in std::mem::take(&mut self.undo).into_iter().rev() {
            match record {
                Undo::InsertedNode(id) => {
                    self.store.nodes.remove(&id);
                }
                Undo::InsertedRelation(id) => {
                    if let Some(relation) = self.store.relations.remove(&id) {
                        self.store.unindex_relation(id, &relation);
                    }
                    self.store.lineages.remove(&id);
                }
                Undo::RemovedNode(id, data) => {
                    self.store.nodes.insert(id, data);
                }
                Undo::RemovedRelation(id, relation, lineage) => {
                    self.store.index_relation(id, &relation);
                    self.store.relations.insert(id, relation);
                    if let Some(lineage) = lineage {
                        self.store.lineages.insert(id, lineage);
                    }
                }
            }
        }
    }

    pub fn insert_node(&mut self, label: &str, provenance: Provenance) -> Result<u64, PlainError> {
        if let Some(error) = self.rejection() {
            return Err(error);
        }
        match self.store.insert_node_inner(label, provenance) {
            Ok(id) => {
                self.undo.push(Undo::InsertedNode(id));
                Ok(id)
            }
            Err(error) => Err(self.abort_with(error)),
        }
    }

    pub fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, u64)],
        provenance: Provenance,
    ) -> Result<u64, PlainError> {
        if let Some(error) = self.rejection() {
            return Err(error);
        }
        match self
            .store
            .insert_relation_inner(schema_key, bindings, provenance)
        {
            Ok(id) => {
                self.undo.push(Undo::InsertedRelation(id));
                Ok(id)
            }
            Err(error) => Err(self.abort_with(error)),
        }
    }

    pub fn remove(&mut self, id: u64) -> Result<(), PlainError> {
        if let Some(error) = self.rejection() {
            return Err(error);
        }
        if let Err(error) = self.store.check_removable(id) {
            return Err(self.abort_with(error));
        }
        if let Some(node) = self.store.nodes.get(&id).cloned() {
            self.store.apply_remove(id);
            self.undo.push(Undo::RemovedNode(id, node));
        } else if let Some(relation) = self.store.relations.get(&id).cloned() {
            let lineage = self.store.lineages.remove(&id);
            self.store.apply_remove(id);
            self.undo.push(Undo::RemovedRelation(id, relation, lineage));
        }
        Ok(())
    }

    pub fn rollback(&mut self) {
        self.restore();
    }

    pub fn commit(mut self) -> Result<(), PlainError> {
        if let Some(error) = self.aborted.take() {
            self.committed = true;
            self.restore();
            return Err(error);
        }
        if !self.undo.is_empty() {
            self.store.advance_revision();
        }
        self.committed = true;
        self.undo.clear();
        Ok(())
    }
}

impl Drop for Tx<'_> {
    fn drop(&mut self) {
        if !self.committed {
            self.restore();
        }
    }
}

struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    fn raw(&mut self, data: &[u8]) {
        self.bytes.extend_from_slice(data);
    }

    fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn u32(&mut self, value: u32) {
        self.raw(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.raw(&value.to_le_bytes());
    }

    fn count(&mut self, value: usize) -> Result<(), PlainError> {
        let value = u32::try_from(value).map_err(|_| PlainError::Format("count overflow"))?;
        self.u32(value);
        Ok(())
    }

    fn string(&mut self, value: &str) -> Result<(), PlainError> {
        let bytes = value.as_bytes();
        let len = u32::try_from(bytes.len()).map_err(|_| PlainError::Format("string overflow"))?;
        self.u32(len);
        self.raw(bytes);
        Ok(())
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], PlainError> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|&end| end <= self.bytes.len())
            .ok_or(PlainError::Format("truncated"))?;
        let out = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, PlainError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, PlainError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    fn u64(&mut self) -> Result<u64, PlainError> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("eight bytes"),
        ))
    }

    fn count(&mut self) -> Result<usize, PlainError> {
        Ok(self.u32()? as usize)
    }

    fn string(&mut self) -> Result<String, PlainError> {
        let len = self.count()?;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| PlainError::Format("invalid utf8"))
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

// ---- plain adapter to shared workload trait ------------------------------

pub struct PlainBackend {
    store: Store,
}

impl PlainBackend {
    pub(crate) fn derive_measured(&mut self, planned: impl FnOnce()) -> usize {
        self.store.derive_measured(planned).unwrap()
    }
}

fn prov(prov: crate::shared::Prov) -> Provenance {
    match prov {
        crate::shared::Prov::Declared => Provenance::Declared,
        crate::shared::Prov::Observed => Provenance::Observed,
        crate::shared::Prov::Derived => Provenance::Derived,
        crate::shared::Prov::Realized => Provenance::Realized,
    }
}

fn prov_out(prov: Provenance) -> crate::shared::Prov {
    match prov {
        Provenance::Declared => crate::shared::Prov::Declared,
        Provenance::Observed => crate::shared::Prov::Observed,
        Provenance::Derived => crate::shared::Prov::Derived,
        Provenance::Realized => crate::shared::Prov::Realized,
    }
}

fn map_err<T>(result: Result<T, PlainError>) -> Result<T, String> {
    result.map_err(|error| error.to_string())
}

impl crate::shared::Backend for PlainBackend {
    type Tx<'a> = PlainTx<'a>;

    fn open(label: &str) -> Result<Self, String> {
        Ok(Self {
            store: Store::new(label),
        })
    }

    fn revision(&self) -> u64 {
        self.store.revision()
    }

    fn register_type(&mut self, key: &str) -> Result<(), String> {
        map_err(self.store.register_type(key))
    }

    fn register_edge_schema(
        &mut self,
        schema: &str,
        from: &str,
        to: &str,
        target_type: &str,
    ) -> Result<(), String> {
        let roles = vec![
            RoleSpec {
                name: from.to_owned(),
                target: Target::Data(target_type.to_owned()),
                multiplicity: Multiplicity::ExactlyOne,
            },
            RoleSpec {
                name: to.to_owned(),
                target: Target::Data(target_type.to_owned()),
                multiplicity: Multiplicity::ExactlyOne,
            },
        ];
        map_err(self.store.register_schema(schema, roles))
    }

    fn declare_transitive(&mut self, schema: &str, from: &str, to: &str) -> Result<(), String> {
        map_err(self.store.declare_algebra(
            schema,
            Rule::Transitive {
                r_from: from.to_owned(),
                r_to: to.to_owned(),
            },
        ))
    }

    fn insert_node(&mut self, label: &str, provenance: crate::shared::Prov) -> Result<u64, String> {
        map_err(self.store.insert_node(label, prov(provenance)))
    }

    fn insert_bindings(
        &mut self,
        schema: &str,
        bindings: &[(&str, u64)],
        provenance: crate::shared::Prov,
    ) -> Result<u64, String> {
        map_err(
            self.store
                .insert_relation(schema, bindings, prov(provenance)),
        )
    }

    fn derive(&mut self) -> Result<usize, String> {
        map_err(self.store.derive())
    }

    fn exists(&self, id: u64) -> bool {
        self.store.exists(id)
    }

    fn is_node(&self, id: u64) -> bool {
        self.store.is_node(id)
    }

    fn is_relation(&self, id: u64) -> bool {
        self.store.is_relation(id)
    }

    fn node_label(&self, id: u64) -> Option<String> {
        self.store.node_label(id).map(str::to_owned)
    }

    fn provenance_of(&self, id: u64) -> Option<crate::shared::Prov> {
        self.store.provenance_of(id).map(prov_out)
    }

    fn relations_of(&self, schema: &str) -> Result<Vec<u64>, String> {
        map_err(self.store.relations_of(schema))
    }

    fn involving(&self, schema: &str, object: u64) -> Result<Vec<u64>, String> {
        map_err(self.store.involving(schema, object))
    }

    fn involving_role(&self, schema: &str, role: &str, object: u64) -> Result<Vec<u64>, String> {
        map_err(self.store.involving_role(schema, role, object))
    }

    fn bindings_of(&self, id: u64) -> Result<Vec<(String, u64)>, String> {
        map_err(self.store.bindings_of(id).map(|pairs| {
            pairs
                .into_iter()
                .map(|(role, object)| (role.to_owned(), object))
                .collect()
        }))
    }

    fn find_equivalent(
        &self,
        schema: &str,
        bindings: &[(&str, u64)],
    ) -> Result<Option<u64>, String> {
        map_err(self.store.find_equivalent(schema, bindings))
    }

    fn lineage_of(&self, id: u64) -> Option<crate::shared::LineageView> {
        self.store.lineage_of(id).map(|lineage| {
            let Rule::Transitive { r_from, r_to } = &lineage.rule;
            crate::shared::LineageView {
                r_from: r_from.clone(),
                r_to: r_to.clone(),
                inputs: lineage.inputs.iter().copied().collect(),
                produced_at: lineage.produced_at,
            }
        })
    }

    fn begin_tx(&mut self) -> Self::Tx<'_> {
        PlainTx {
            tx: self.store.begin_transaction(),
        }
    }

    fn export(&self) -> Result<Vec<u8>, String> {
        map_err(self.store.export())
    }

    fn recover(bytes: &[u8], label: &str) -> Result<Self, String> {
        map_err(Store::recover(bytes, label).map(|store| Self { store }))
    }
}

pub struct PlainTx<'a> {
    tx: Tx<'a>,
}

impl crate::shared::TxBackend for PlainTx<'_> {
    fn insert_node(&mut self, label: &str, provenance: crate::shared::Prov) -> Result<u64, String> {
        map_err(self.tx.insert_node(label, prov(provenance)))
    }

    fn insert_bindings(
        &mut self,
        schema: &str,
        bindings: &[(&str, u64)],
        provenance: crate::shared::Prov,
    ) -> Result<u64, String> {
        map_err(self.tx.insert_relation(schema, bindings, prov(provenance)))
    }

    fn remove(&mut self, id: u64) -> Result<(), String> {
        map_err(self.tx.remove(id))
    }

    fn commit(self) -> Result<(), String> {
        map_err(self.tx.commit())
    }

    fn rollback(&mut self) {
        self.tx.rollback();
    }
}

// ---- plain unit tests ----------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::{SMALL_SCALE, closure_from_edges, make_graph};

    fn roles() -> Vec<RoleSpec> {
        vec![
            RoleSpec {
                name: "from".into(),
                target: Target::Data(NODE_TYPE.into()),
                multiplicity: Multiplicity::ExactlyOne,
            },
            RoleSpec {
                name: "to".into(),
                target: Target::Data(NODE_TYPE.into()),
                multiplicity: Multiplicity::ExactlyOne,
            },
        ]
    }

    fn setup() -> Store {
        let mut store = Store::new("test");
        store.register_type(NODE_TYPE).unwrap();
        store.register_schema("t.link", roles()).unwrap();
        store
            .declare_algebra(
                "t.link",
                Rule::Transitive {
                    r_from: "from".into(),
                    r_to: "to".into(),
                },
            )
            .unwrap();
        store
    }

    #[test]
    fn ids_are_monotonic_and_never_reused() {
        let mut store = setup();
        let a = store.insert_node("a", Provenance::Declared).unwrap();
        let b = store.insert_node("b", Provenance::Declared).unwrap();
        let rel = store
            .insert_relation("t.link", &[("from", a), ("to", b)], Provenance::Declared)
            .unwrap();
        assert!(matches!(
            store.remove(b),
            Err(PlainError::Referenced { object, .. }) if object == b
        ));
        store.remove(rel).unwrap();
        store.remove(b).unwrap();
        assert!(!store.exists(b));
        let c = store.insert_node("c", Provenance::Declared).unwrap();
        assert!(c > b && c != rel);

        let mut tx = store.begin_transaction();
        let ghost = tx.insert_node("ghost", Provenance::Declared).unwrap();
        assert!(
            tx.insert_relation(
                "t.link",
                &[("from", a), ("to", 1_000_000)],
                Provenance::Declared
            )
            .is_err()
        );
        assert!(tx.commit().is_err());
        assert!(!store.exists(ghost));
        let fresh = store.insert_node("fresh", Provenance::Declared).unwrap();
        assert!(fresh > ghost && fresh > c);
    }

    #[test]
    fn schema_target_and_binding_validation_rejects() {
        let mut store = Store::new("test");
        store.register_type(NODE_TYPE).unwrap();
        let bad_target = vec![RoleSpec {
            name: "from".into(),
            target: Target::Data("t.absent".into()),
            multiplicity: Multiplicity::ExactlyOne,
        }];
        assert!(matches!(
            store.register_schema("t.bad", bad_target),
            Err(PlainError::UnregisteredType(key)) if key == "t.absent"
        ));
        assert!(
            store
                .register_schema("t.dup", vec![roles()[0].clone(), roles()[0].clone()])
                .is_err()
        );
        assert!(store.register_schema("t.link", roles()).is_ok());
        assert!(matches!(
            store.register_schema("t.link", roles()),
            Err(PlainError::SchemaExists(_))
        ));
        assert!(
            store
                .declare_algebra(
                    "t.link",
                    Rule::Transitive {
                        r_from: "missing".into(),
                        r_to: "to".into(),
                    }
                )
                .is_err()
        );

        let a = store.insert_node("a", Provenance::Declared).unwrap();
        let b = store.insert_node("b", Provenance::Declared).unwrap();
        let rev = store.revision();
        let next = store.next_id;
        assert!(
            store
                .insert_relation("t.absent", &[("from", a)], Provenance::Declared)
                .is_err()
        );
        assert!(
            store
                .insert_relation(
                    "t.link",
                    &[("from", a), ("to", b), ("bogus", a)],
                    Provenance::Declared
                )
                .is_err()
        );
        assert!(
            store
                .insert_relation("t.link", &[("from", a)], Provenance::Declared)
                .is_err()
        );
        assert!(
            store
                .insert_relation(
                    "t.link",
                    &[("from", a), ("from", a), ("to", b)],
                    Provenance::Declared
                )
                .is_err()
        );
        assert!(
            store
                .insert_relation(
                    "t.link",
                    &[("from", a), ("to", 1_000_000)],
                    Provenance::Declared
                )
                .is_err()
        );
        let rel = store
            .insert_relation("t.link", &[("from", a), ("to", b)], Provenance::Declared)
            .unwrap();
        assert!(matches!(
            store.insert_relation("t.link", &[("from", rel), ("to", b)], Provenance::Declared),
            Err(PlainError::TypeMismatch { .. })
        ));
        assert_eq!(store.revision(), rev + 1);
        assert_eq!(store.next_id, next + 1);
        assert!(matches!(
            store.remove(a),
            Err(PlainError::Referenced { blockers, .. }) if blockers == vec![rel]
        ));
    }

    #[test]
    fn transaction_commit_rollback_and_lineage_zero_residue() {
        let mut store = setup();
        let a = store.insert_node("a", Provenance::Declared).unwrap();
        let b = store.insert_node("b", Provenance::Declared).unwrap();
        let c = store.insert_node("c", Provenance::Declared).unwrap();
        let e1 = store
            .insert_relation("t.link", &[("from", a), ("to", b)], Provenance::Declared)
            .unwrap();
        let e2 = store
            .insert_relation("t.link", &[("from", b), ("to", c)], Provenance::Observed)
            .unwrap();
        assert_eq!(store.derive().unwrap(), 1);
        let product = *store
            .relations_of("t.link")
            .unwrap()
            .iter()
            .find(|id| **id != e1 && **id != e2)
            .unwrap();
        let lineage = store.lineage_of(product).cloned();
        assert!(lineage.is_some());
        let rev = store.revision();
        let before = store.relations_of("t.link").unwrap();
        let ghost_id;
        {
            let mut tx = store.begin_transaction();
            assert!(tx.remove(product).is_ok());
            ghost_id = tx.insert_node("ghost", Provenance::Declared).unwrap();
            assert!(
                tx.insert_relation(
                    "t.link",
                    &[("from", ghost_id), ("to", a)],
                    Provenance::Declared
                )
                .is_ok()
            );
            assert!(
                tx.insert_relation(
                    "t.link",
                    &[("from", a), ("to", 1_000_000)],
                    Provenance::Declared
                )
                .is_err()
            );
            assert!(tx.commit().is_err());
        }
        assert_eq!(store.revision(), rev);
        assert_eq!(store.relations_of("t.link").unwrap(), before);
        assert!(store.exists(product));
        assert_eq!(store.lineage_of(product).cloned(), lineage);
        assert!(!store.exists(ghost_id));
        assert!(store.involving("t.link", ghost_id).is_err());
        assert!(store.involving_role("t.link", "from", ghost_id).is_err());
        {
            let mut tx = store.begin_transaction();
            tx.remove(e1).unwrap();
            tx.remove(e2).unwrap();
            let fresh = tx
                .insert_relation("t.link", &[("from", c), ("to", a)], Provenance::Declared)
                .unwrap();
            tx.commit().unwrap();
            assert!(store.exists(fresh));
        }
        assert_eq!(store.revision(), rev + 1);
        assert!(!store.exists(e1) && !store.exists(e2));
        assert!(store.exists(product));
        assert_eq!(store.lineage_of(product).cloned(), lineage);
        let rev2 = store.revision();
        {
            let mut tx = store.begin_transaction();
            tx.remove(product).unwrap();
            tx.rollback();
        }
        assert!(store.exists(product));
        assert_eq!(store.revision(), rev2);
    }

    #[test]
    fn derive_matches_reference_closure_and_deduplicates_content() {
        let mut store = setup();
        let graph = make_graph(&SMALL_SCALE);
        let mut node_ids = Vec::new();
        for label in &graph.labels {
            node_ids.push(store.insert_node(label, Provenance::Declared).unwrap());
        }
        for &(u, v) in &graph.edges {
            store
                .insert_relation(
                    "t.link",
                    &[("from", node_ids[u]), ("to", node_ids[v])],
                    Provenance::Declared,
                )
                .unwrap();
        }
        let edge_set: BTreeSet<(usize, usize)> = graph.edges.iter().copied().collect();
        let closure = closure_from_edges(graph.labels.len(), &edge_set);
        let expected = closure.len() - edge_set.len();
        assert_eq!(store.derive().unwrap(), expected);
        assert_eq!(store.derive().unwrap(), 0);
        let rev = store.revision();
        let node_index: BTreeMap<u64, usize> = node_ids
            .iter()
            .enumerate()
            .map(|(i, &id)| (id, i))
            .collect();
        let mut derived_pairs = BTreeSet::new();
        for id in store.relations_of("t.link").unwrap() {
            let rel = &store.relations[&id];
            let from = rel
                .bindings
                .iter()
                .find(|(role, _)| role == "from")
                .map(|(_, object)| node_index[object])
                .unwrap();
            let to = rel
                .bindings
                .iter()
                .find(|(role, _)| role == "to")
                .map(|(_, object)| node_index[object])
                .unwrap();
            if rel.provenance == Provenance::Derived {
                derived_pairs.insert((from, to));
                let lineage = store.lineage_of(id).unwrap();
                assert_eq!(
                    lineage.rule,
                    Rule::Transitive {
                        r_from: "from".into(),
                        r_to: "to".into()
                    }
                );
                assert_eq!(lineage.inputs.len(), 2);
                assert_eq!(lineage.produced_at, rev);
                assert!(lineage.inputs.iter().all(|&input| input < id));
                let edges: Vec<(usize, usize)> = lineage
                    .inputs
                    .iter()
                    .map(|&input| {
                        let input_rel = &store.relations[&input];
                        let a = input_rel
                            .bindings
                            .iter()
                            .find(|(role, _)| role == "from")
                            .map(|(_, object)| node_index[object])
                            .unwrap();
                        let b = input_rel
                            .bindings
                            .iter()
                            .find(|(role, _)| role == "to")
                            .map(|(_, object)| node_index[object])
                            .unwrap();
                        (a, b)
                    })
                    .collect();
                let (a, b) = edges[0];
                let (c, d) = edges[1];
                assert!((a == from && b == c && d == to) || (c == from && d == a && b == to));
            }
        }
        let expected_products: BTreeSet<(usize, usize)> =
            closure.difference(&edge_set).copied().collect();
        assert_eq!(derived_pairs, expected_products);

        // Existing equivalent content suppresses product creation.
        let mut small = setup();
        let x = small.insert_node("x", Provenance::Declared).unwrap();
        let y = small.insert_node("y", Provenance::Declared).unwrap();
        let z = small.insert_node("z", Provenance::Declared).unwrap();
        let first = small
            .insert_relation("t.link", &[("from", x), ("to", y)], Provenance::Declared)
            .unwrap();
        small
            .insert_relation("t.link", &[("from", x), ("to", y)], Provenance::Observed)
            .unwrap();
        small
            .insert_relation("t.link", &[("from", y), ("to", z)], Provenance::Declared)
            .unwrap();
        assert_eq!(small.derive().unwrap(), 1);
        assert_eq!(
            small
                .find_equivalent("t.link", &[("from", x), ("to", y)])
                .unwrap(),
            Some(first)
        );
    }

    #[test]
    fn persistence_roundtrip_and_corruption_rejection() {
        let mut store = setup();
        let a = store.insert_node("a", Provenance::Declared).unwrap();
        let b = store.insert_node("b", Provenance::Declared).unwrap();
        let c = store.insert_node("c", Provenance::Declared).unwrap();
        let e1 = store
            .insert_relation("t.link", &[("from", a), ("to", b)], Provenance::Declared)
            .unwrap();
        let e2 = store
            .insert_relation("t.link", &[("from", b), ("to", c)], Provenance::Observed)
            .unwrap();
        assert_eq!(store.derive().unwrap(), 1);
        let product = store
            .relations_of("t.link")
            .unwrap()
            .into_iter()
            .find(|id| *id != e1 && *id != e2)
            .unwrap();
        let bytes = store.export().unwrap();
        assert_eq!(bytes, store.export().unwrap());
        let mut recovered = Store::recover(&bytes, "test").unwrap();
        assert_eq!(recovered.revision(), store.revision());
        assert_eq!(recovered.next_id, store.next_id);
        assert_eq!(recovered.node_label(a), Some("a"));
        assert_eq!(recovered.provenance_of(e2), Some(Provenance::Observed));
        assert_eq!(recovered.provenance_of(product), Some(Provenance::Derived));
        assert_eq!(recovered.lineage_of(product), store.lineage_of(product));
        assert_eq!(
            recovered.bindings_of(product).unwrap(),
            store.bindings_of(product).unwrap()
        );
        let src_next = store.insert_node("next", Provenance::Declared).unwrap();
        let rec_next = recovered.insert_node("next", Provenance::Declared).unwrap();
        assert_eq!(src_next, rec_next);
        assert!(rec_next > product);

        assert!(matches!(
            Store::recover(&bytes, "other"),
            Err(PlainError::LabelMismatch)
        ));
        let mut wrong_version = bytes.clone();
        wrong_version[8..12].copy_from_slice(&2u32.to_le_bytes());
        assert!(matches!(
            Store::recover(&wrong_version, "test"),
            Err(PlainError::Version(2))
        ));
        assert!(Store::recover(&bytes[..bytes.len() / 2], "test").is_err());
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(Store::recover(&trailing, "test").is_err());
        let mut flipped = bytes.clone();
        let last = flipped.len() - 1;
        flipped[last] ^= 0x01;
        assert!(Store::recover(&flipped, "test").is_err());
        let mut malformed = bytes.clone();
        malformed[12] ^= 0xFF;
        let split = malformed.len() - 8;
        let sum = fnv1a(&malformed[..split]);
        malformed[split..].copy_from_slice(&sum.to_le_bytes());
        assert!(Store::recover(&malformed, "test").is_err());
    }
}
