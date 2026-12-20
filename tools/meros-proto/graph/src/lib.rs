//! Local record graphs. Build a [Delivery], [check](Delivery::check) the whole
//! graph, then borrow its [View]. The default build needs only core and alloc.
//! The host library supplies bounded JSON input and output.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// A rejected graph. Diagnostic identifiers borrow from the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphError<'a> {
    UnknownWireOrContract,
    RecordLimit,
    InvalidId,
    DuplicateId(&'a str),
    InvalidRecord(&'a str),
    InvalidRole { id: &'a str, role: &'a str },
}

impl fmt::Display for GraphError<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownWireOrContract => f.write_str("unknown wire or contract"),
            Self::RecordLimit => f.write_str("record limit exceeded"),
            Self::InvalidId => f.write_str("invalid local id"),
            Self::DuplicateId(id) => write!(f, "duplicate local id {id}"),
            Self::InvalidRecord(id) => write!(f, "{id}: invalid kind, name or roles"),
            Self::InvalidRole { id, role } => write!(f, "{id}: invalid or missing role {role}"),
        }
    }
}

impl core::error::Error for GraphError<'_> {}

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

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(untagged, deny_unknown_fields)
)]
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
#[derive(Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Delivery {
    pub wire: String,
    pub contract: String,
    pub records: Vec<Record>,
}

// Serde also accepts positional arrays for ordinary Rust structs. On this
// wire the field names are mandatory, including for a nested delivery.
#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Delivery {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Object;

        impl<'de> serde::de::Visitor<'de> for Object {
            type Value = Delivery;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a delivery object")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Delivery, A::Error> {
                use serde::de::value::MapAccessDeserializer;

                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Fields {
                    wire: String,
                    contract: String,
                    records: Vec<Record>,
                }
                let Fields {
                    wire,
                    contract,
                    records,
                } = serde::Deserialize::deserialize(MapAccessDeserializer::new(map))?;
                Ok(Delivery {
                    wire,
                    contract,
                    records,
                })
            }
        }
        d.deserialize_map(Object)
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

    /// The host facade maps graph errors to `InvalidData`.
    #[cfg(feature = "std")]
    pub fn validate(&self, profile: &Profile) -> std::io::Result<View<'_>> {
        use alloc::string::ToString;
        use std::io::{Error, ErrorKind};
        self.check(profile)
            .map_err(|error| Error::new(ErrorKind::InvalidData, error.to_string()))
    }

    /// Index all local IDs first, then check all role targets, even if the
    /// consumer only wants a projection of the input.
    pub fn check(&self, profile: &Profile) -> Result<View<'_>, GraphError<'_>> {
        if self.wire != "meros-trial/1" || self.contract != profile.contract {
            return Err(GraphError::UnknownWireOrContract);
        }
        if self.records.len() > profile.max_records {
            return Err(GraphError::RecordLimit);
        }
        let mut index = BTreeMap::new();
        for row in &self.records {
            let id = row.id();
            if !(1..=32).contains(&id.len())
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(GraphError::InvalidId);
            }
            if index.insert(id, row).is_some() {
                return Err(GraphError::DuplicateId(id));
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
                            return Err(GraphError::InvalidRole {
                                id: row.id(),
                                role: key,
                            });
                        }
                    }
                }
                _ => {
                    return Err(GraphError::InvalidRecord(row.id()));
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
