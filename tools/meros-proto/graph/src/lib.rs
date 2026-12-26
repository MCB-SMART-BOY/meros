#![doc = include_str!("../README.md")]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

#[cfg(feature = "serde")]
mod roles;

use alloc::collections::{BTreeMap, btree_map::Entry};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

/// A rejected graph. Diagnostic identifiers borrow from the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphError<'a> {
    /// The format identifier or the application contract does not match.
    UnknownWireOrContract,
    /// The supplied delivery exceeds the application's record limit.
    RecordLimit,
    /// An ID is empty, too long, or contains a disallowed character.
    InvalidId,
    /// Another record in this delivery already uses this local ID.
    DuplicateId(&'a str),
    /// The kind, record shape, name, or number of roles is invalid.
    InvalidRecord(&'a str),
    /// A role is unknown or its target is missing or of the wrong kind.
    InvalidRole {
        /// Local ID of the referring relation.
        id: &'a str,
        /// Role on the referring relation.
        role: &'a str,
    },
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
    /// A record with a nonempty display name.
    Named,
    /// A list of required (role name, target kind) pairs.
    Relation(&'static [(&'static str, &'static str)]),
}

/// Trusted application vocabulary. Kind names must be unique, as must
/// role names within each relation kind.
pub struct Profile {
    /// Application-defined identifier checked against [Delivery::contract].
    pub contract: &'static str,
    /// Mapping from kind names to their record shapes.
    pub kinds: &'static [(&'static str, Kind)],
    /// Maximum records per delivery, checked after decoding.
    pub max_records: usize,
}

/// An unvalidated record. Separate IDs preserve repeated occurrences.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(untagged, deny_unknown_fields)
)]
pub enum Record {
    /// A record identified locally and carrying a name.
    Named {
        /// Local ID, unique across all record kinds.
        id: String,
        /// Application kind from the profile.
        kind: String,
        /// Nonempty name. Names need not be unique.
        name: String,
    },
    /// A relation instance whose roles reference records in this delivery.
    Relation {
        /// Local ID of this instance.
        id: String,
        /// Application kind from the profile.
        kind: String,
        /// Required role names mapped to target IDs.
        #[cfg_attr(feature = "serde", serde(deserialize_with = "roles::deserialize"))]
        roles: BTreeMap<String, String>,
    },
}

impl Record {
    /// Return the local identifier.
    pub fn id(&self) -> &str {
        match self {
            Self::Named { id, .. } | Self::Relation { id, .. } => id,
        }
    }
    /// Return the application kind.
    pub fn kind(&self) -> &str {
        match self {
            Self::Named { kind, .. } | Self::Relation { kind, .. } => kind,
        }
    }
    /// Return the target ID for a role, if present.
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
    /// Experimental format identifier.
    pub wire: String,
    /// Application-defined contract identifier.
    pub contract: String,
    /// Input records, including relation instances.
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
    /// Set the format and contract headers. Call [Self::check] before use.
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
    /// Look up a validated record by its local ID.
    pub fn get(&self, id: &str) -> Option<&Record> {
        self.index.get(id).copied()
    }

    /// Ascending local ID order, including distinct relations with equal endpoints.
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.index.values().copied()
    }

    /// Keep matching roots and every record they refer to, including cycles.
    /// Each reachable ID is queued at most once. Output is in ascending ID order.
    /// This projection says nothing about completeness in the original domain.
    pub fn select(&self, root: impl Fn(&Record) -> bool) -> Delivery {
        let mut keep = BTreeMap::new();
        let mut pending = Vec::new();
        for row in self.records().filter(|row| root(row)) {
            keep.insert(row.id(), row);
            pending.push(row);
        }
        while let Some(row) = pending.pop() {
            if let Record::Relation { roles, .. } = row {
                for id in roles.values().map(String::as_str) {
                    if let Entry::Vacant(entry) = keep.entry(id) {
                        let target = self.index[id];
                        entry.insert(target);
                        pending.push(target);
                    }
                }
            }
        }
        Delivery {
            wire: self.delivery.wire.clone(),
            contract: self.delivery.contract.clone(),
            records: keep.into_values().cloned().collect(),
        }
    }
}
