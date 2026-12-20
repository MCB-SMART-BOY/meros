//! Explicit provenance tags; source cannot be inferred and is always supplied by callers.
#![forbid(unsafe_code)]
#![no_std]

use core::fmt;

use meros_types::MerosError;

/// How a stored object entered the store. Every write path states it explicitly.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provenance {
    /// Explicitly declared by a user or program.
    Declared,
    /// Observed from the external environment.
    Observed,
    /// Computed from existing information by explicit rules.
    Derived,
    /// Marks a state after actual decision and operation. The core never produces it.
    Realized,
}

impl fmt::Display for Provenance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Declared => f.write_str("declared"),
            Self::Observed => f.write_str("observed"),
            Self::Derived => f.write_str("derived"),
            Self::Realized => f.write_str("realized"),
        }
    }
}

impl Provenance {
    /// Parse the standard numeric provenance tag used by wire formats.
    pub fn from_tag(tag: u8) -> Result<Self, MerosError> {
        match tag {
            1 => Ok(Self::Declared),
            2 => Ok(Self::Observed),
            3 => Ok(Self::Derived),
            4 => Ok(Self::Realized),
            _ => Err(MerosError::EmptyKey("unknown provenance tag")),
        }
    }
}
