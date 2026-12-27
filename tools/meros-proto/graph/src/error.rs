use alloc::boxed::Box;
use core::{error::Error, fmt};

/// The first failure from [`Delivery::check`](crate::Delivery::check).
/// Record positions refer to the original input, before sorting or selection.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(tag = "code", rename_all = "snake_case")
)]
pub enum GraphError {
    /// The wire identifier does not match the supported format.
    UnknownWire,
    /// The delivery belongs to another application contract.
    UnknownContract,
    /// The delivery exceeds the application's record budget.
    RecordLimit {
        /// Maximum number of records for this profile.
        limit: usize,
        /// Number of records supplied.
        actual: usize,
    },
    /// The ID is malformed. Its contents are deliberately omitted.
    InvalidId {
        /// Zero-based index in the input.
        record_index: usize,
    },
    /// A record with a well-formed local ID failed validation.
    Record {
        /// Zero-based index in the input, pointing to the later occurrence for duplicates.
        record_index: usize,
        /// Local ID of this record, not of the referenced target.
        id: Box<str>,
        /// Failure detected while indexing or validating this record.
        reason: RecordError,
    },
}

/// Why a record was rejected. Known role names and expected kinds come from
/// the trusted profile. Optional input tokens obey the same bounds as IDs.
/// Inspect them by matching the variant. Formatting omits unverified input.
#[derive(Clone, Eq, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize),
    serde(tag = "code", rename_all = "snake_case")
)]
pub enum RecordError {
    /// An earlier record already has this ID.
    DuplicateId,
    /// The required role list exceeds the map size despite every role being present.
    DuplicateProfileRole,
    /// The record kind is absent from the profile.
    UnknownKind,
    /// The kind requires a name but the record contains roles.
    ExpectedName,
    /// The kind requires roles but the record contains a name.
    ExpectedRoles,
    /// The supplied name is empty.
    EmptyName,
    /// A binding is absent.
    MissingRole {
        /// Required role.
        role: &'static str,
    },
    /// A binding is not declared for this kind.
    UnknownRole {
        /// Zero-based position in sorted role-key order.
        role_index: usize,
        /// Local inspection only. Omitted from serialized diagnostics.
        #[cfg_attr(feature = "serde", serde(skip))]
        role: Option<Box<str>>,
    },
    /// The role points outside the delivery.
    MissingTarget {
        /// Referring role.
        role: &'static str,
        /// Referenced ID, if well formed.
        #[cfg_attr(feature = "serde", serde(skip_serializing_if = "Option::is_none"))]
        target: Option<Box<str>>,
        /// Required target kind.
        expected: &'static str,
    },
    /// The reference resolves, but the target has a different kind.
    WrongTargetKind {
        /// Referring role.
        role: &'static str,
        /// Referenced local ID.
        target: Box<str>,
        /// Required target kind.
        expected: &'static str,
        /// Unverified kind token for local inspection only.
        #[cfg_attr(feature = "serde", serde(skip))]
        actual: Option<Box<str>>,
    },
}

impl Error for GraphError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Record { reason, .. } => Some(reason),
            _ => None,
        }
    }
}

impl Error for RecordError {}

// Even a trusted profile may use control characters or long Unicode labels.
fn label(text: &str) -> impl fmt::Display + '_ {
    text[..text.floor_char_boundary(32)].escape_debug()
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownWire => f.write_str("unknown wire format"),
            Self::UnknownContract => f.write_str("unknown contract"),
            Self::RecordLimit { limit, actual } => {
                write!(f, "{actual} records exceed limit {limit}")
            }
            Self::InvalidId { record_index } => write!(
                f,
                "record {}: invalid local ID",
                record_index.saturating_add(1)
            ),
            Self::Record {
                record_index,
                id,
                reason,
            } => write!(
                f,
                "record {} ({}): {reason}",
                record_index.saturating_add(1),
                label(id)
            ),
        }
    }
}

// Rust prints Debug when main returns a Result. Use the same disclosure
// rules there as when a host prints the error explicitly.
impl fmt::Debug for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateId => f.write_str("duplicate local ID"),
            Self::DuplicateProfileRole => f.write_str("repeated role in profile"),
            Self::UnknownKind => f.write_str("unknown kind"),
            Self::ExpectedName => f.write_str("expected name instead of roles"),
            Self::ExpectedRoles => f.write_str("expected roles instead of name"),
            Self::EmptyName => f.write_str("empty name"),
            Self::MissingRole { role } => write!(f, "missing role {}", label(role)),
            Self::UnknownRole { role_index, .. } => write!(
                f,
                "unknown role at sorted position {}",
                role_index.saturating_add(1)
            ),
            Self::MissingTarget { role, expected, .. } => write!(
                f,
                "role {}: missing target of kind {}",
                label(role),
                label(expected)
            ),
            Self::WrongTargetKind { role, expected, .. } => write!(
                f,
                "role {}: wrong target kind, expected {}",
                label(role),
                label(expected)
            ),
        }
    }
}
