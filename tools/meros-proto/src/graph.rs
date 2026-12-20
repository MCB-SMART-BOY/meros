//! The small single-valued record vocabulary shared by both experiments.
use crate::json::invalid;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

/// A trusted, application-supplied vocabulary. Every listed role is required
/// exactly once. Its second component is the required target kind.
pub enum Kind {
    Named,
    Relation(&'static [(&'static str, &'static str)]),
}

pub struct Profile {
    pub contract: &'static str,
    pub kinds: &'static [(&'static str, Kind)],
    pub max_records: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Record {
    Named {
        id: String,
        kind: String,
        name: String,
    },
    Relation {
        id: String,
        kind: String,
        roles: BTreeMap<String, String>,
    },
}

impl Record {
    pub fn id(&self) -> &str {
        match self {
            Self::Named { id, .. } | Self::Relation { id, .. } => id,
        }
    }
    pub fn kind(&self) -> &str {
        match self {
            Self::Named { kind, .. } | Self::Relation { kind, .. } => kind,
        }
    }
    pub fn role(&self, key: &str) -> Option<&str> {
        match self {
            Self::Named { .. } => None,
            Self::Relation { roles, .. } => roles.get(key).map(String::as_str),
        }
    }
}

/// Raw wire data. Validate against the caller's profile before using any row.
#[derive(Debug, Serialize)]
pub struct Delivery {
    pub wire: String,
    pub contract: String,
    pub records: Vec<Record>,
}

// Serde also accepts positional arrays for ordinary Rust structs. On this
// wire the field names are mandatory, including for a nested delivery.
impl<'de> Deserialize<'de> for Delivery {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            wire: String,
            contract: String,
            records: Vec<Record>,
        }
        let fields = serde_json::Map::deserialize(d)?;
        let Fields {
            wire,
            contract,
            records,
        } = Fields::deserialize(serde_json::Value::Object(fields))
            .map_err(serde::de::Error::custom)?;
        Ok(Self {
            wire,
            contract,
            records,
        })
    }
}

impl Delivery {
    pub fn new(profile: &Profile, records: Vec<Record>) -> Self {
        Self {
            wire: "meros-trial/1".into(),
            contract: profile.contract.into(),
            records,
        }
    }

    /// Index all local IDs first, then check all role targets, even if the
    /// consumer only wants a projection of the input.
    pub fn validate(&self, profile: &Profile) -> io::Result<View<'_>> {
        if self.wire != "meros-trial/1" || self.contract != profile.contract {
            return Err(invalid("unknown wire or contract"));
        }
        if self.records.len() > profile.max_records {
            return Err(invalid("record limit exceeded"));
        }
        let mut index = BTreeMap::new();
        for row in &self.records {
            let id = row.id();
            if !(1..=32).contains(&id.len())
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(invalid("invalid local id"));
            }
            if index.insert(id, row).is_some() {
                return Err(invalid(format!("duplicate local id {id}")));
            }
        }
        for row in &self.records {
            let kind = profile
                .kinds
                .iter()
                .find(|(k, _)| *k == row.kind())
                .map(|(_, k)| k);
            match (row, kind) {
                (Record::Named { name, .. }, Some(Kind::Named)) if !name.is_empty() => {}
                (Record::Relation { roles, .. }, Some(Kind::Relation(required)))
                    if roles.len() == required.len() =>
                {
                    for (key, id) in roles {
                        let expected = required.iter().find(|(name, _)| key == name);
                        if !matches!((expected,index.get(id.as_str())),
                            (Some((_,target)),Some(row)) if row.kind() == *target)
                        {
                            return Err(invalid(format!(
                                "{}: invalid or missing role {key}",
                                row.id()
                            )));
                        }
                    }
                }
                _ => {
                    return Err(invalid(format!(
                        "{}: invalid kind, name or roles",
                        row.id()
                    )));
                }
            }
        }
        Ok(View {
            delivery: self,
            index,
        })
    }
}

/// Borrowing the delivery prevents mutation between validation and traversal.
pub struct View<'a> {
    delivery: &'a Delivery,
    index: BTreeMap<&'a str, &'a Record>,
}

impl View<'_> {
    pub fn get(&self, id: &str) -> Option<&Record> {
        self.index.get(id).copied()
    }

    /// Ascending local ID order, including distinct relations with equal endpoints.
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.index.values().copied()
    }

    /// Keep matching roots and every record they refer to, including cycles.
    /// This projection says nothing about completeness in the original domain.
    pub fn select(&self, root: impl Fn(&Record) -> bool) -> Delivery {
        let mut pending: Vec<_> = self.records().filter(|r| root(r)).map(Record::id).collect();
        let mut keep = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if keep.insert(id)
                && let Record::Relation { roles, .. } = self.index[id]
            {
                pending.extend(roles.values().map(String::as_str));
            }
        }
        Delivery {
            wire: self.delivery.wire.clone(),
            contract: self.delivery.contract.clone(),
            records: keep.into_iter().map(|id| self.index[id].clone()).collect(),
        }
    }
}
