//! Error type carrying contract diagnostic codes (or adapter-local codes).

use std::fmt;

/// A stable diagnostic code plus a human-readable detail message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// Diagnostic code: one of the projection v1 codes for contract failures,
    /// or an adapter-local code (documented in the prototype README).
    pub code: &'static str,
    /// Human-readable detail; never contains Meros `ObjectId`s.
    pub message: String,
}

impl Error {
    /// Construct a diagnostic error.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

/// Result alias used across the prototype.
pub type Result<T> = std::result::Result<T, Error>;
