#![doc = include_str!("../README.md")]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod error;
#[cfg(feature = "serde")]
mod roles;

pub use error::{GraphError, RecordError};

use alloc::collections::{BTreeMap, btree_map::Entry};
use alloc::string::String;
use alloc::vec::Vec;
#[cfg(feature = "serde")]
use core::fmt;

fn valid_id(id: &str) -> bool {
    (1..=32).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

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

    fn error(&self, record_index: usize, reason: RecordError) -> GraphError {
        GraphError::Record {
            record_index,
            id: self.id().into(),
            reason,
        }
    }

    fn check(&self, profile: &Profile, index: &BTreeMap<&str, &Record>) -> Result<(), RecordError> {
        let (_, kind) = profile
            .kinds
            .iter()
            .find(|(key, _)| *key == self.kind())
            .ok_or(RecordError::UnknownKind)?;
        let (roles, required) = match (self, kind) {
            (Self::Named { name, .. }, Kind::Named) if name.is_empty() => {
                return Err(RecordError::EmptyName);
            }
            (Self::Named { .. }, Kind::Named) => return Ok(()),
            (Self::Named { .. }, Kind::Relation(_)) => return Err(RecordError::ExpectedRoles),
            (Self::Relation { .. }, Kind::Named) => return Err(RecordError::ExpectedName),
            (Self::Relation { roles, .. }, Kind::Relation(required)) => (roles, required),
        };

        // Preserve the cardinality check before looking up any targets.
        if roles.len() < required.len() {
            return Err(
                match required.iter().find(|(role, _)| !roles.contains_key(*role)) {
                    Some(&(role, _)) => RecordError::MissingRole { role },
                    None => RecordError::DuplicateProfileRole,
                },
            );
        }
        for (role_index, (key, id)) in roles.iter().enumerate() {
            let Some(&(role, expected)) = required.iter().find(|(name, _)| key == name) else {
                return Err(RecordError::UnknownRole {
                    role_index,
                    role: valid_id(key).then(|| key.as_str().into()),
                });
            };
            // A larger map must contain an undeclared role. Locate it first.
            if roles.len() > required.len() {
                continue;
            }
            let Some(target) = index.get(id.as_str()) else {
                return Err(RecordError::MissingTarget {
                    role,
                    target: valid_id(id).then(|| id.as_str().into()),
                    expected,
                });
            };
            let actual = target.kind();
            if actual != expected {
                return Err(RecordError::WrongTargetKind {
                    role,
                    target: id.as_str().into(),
                    expected,
                    actual: valid_id(actual).then(|| actual.into()),
                });
            }
        }
        Ok(())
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

    /// Check once and keep the owned [GraphError] inside an `InvalidData` error.
    /// Use `error.get_ref()?.downcast_ref::<GraphError>()` to inspect it.
    #[cfg(feature = "std")]
    pub fn validate(&self, profile: &Profile) -> std::io::Result<View<'_>> {
        use std::io::{Error, ErrorKind};
        self.check(profile)
            .map_err(|error| Error::new(ErrorKind::InvalidData, error))
    }

    /// Check headers and the record limit, index all IDs, then validate each
    /// record in input order. A broken unselected record also blocks the view.
    pub fn check(&self, profile: &Profile) -> Result<View<'_>, GraphError> {
        if self.wire != "meros-trial/1" {
            return Err(GraphError::UnknownWire);
        }
        if self.contract != profile.contract {
            return Err(GraphError::UnknownContract);
        }
        if self.records.len() > profile.max_records {
            return Err(GraphError::RecordLimit {
                limit: profile.max_records,
                actual: self.records.len(),
            });
        }
        let mut index = BTreeMap::new();
        for (record_index, row) in self.records.iter().enumerate() {
            let id = row.id();
            if !valid_id(id) {
                return Err(GraphError::InvalidId { record_index });
            }
            if index.insert(id, row).is_some() {
                return Err(row.error(record_index, RecordError::DuplicateId));
            }
        }
        for (record_index, row) in self.records.iter().enumerate() {
            row.check(profile, &index)
                .map_err(|reason| row.error(record_index, reason))?;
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
