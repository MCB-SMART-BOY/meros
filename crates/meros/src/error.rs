//! Contextual error wrapping for facade and application boundaries.
//!
//! The Core error types remain unchanged: [`ContextualError`] pairs any error
//! value with an owning context string while preserving the original error as
//! its [`source`](ContextualError::source). Callers attach location or
//! operation context without changing `MerosError` or `CodecError`.

use alloc::string::String;
use core::fmt;

use libmeros::composition::{CodecError, MerosError};

/// An error paired with caller-supplied context.
///
/// Displays as `"{context}: {source}"`. When the wrapped error implements
/// [`core::error::Error`] and is `'static`, the standard error source chain
/// points at it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextualError<E> {
    /// Human-readable context such as an operation name or `path:line`.
    pub context: String,
    /// The underlying error, preserved unchanged.
    pub source: E,
}

impl<E> ContextualError<E> {
    /// Wrap `source` with `context`.
    pub fn new(context: impl Into<String>, source: E) -> Self {
        Self {
            context: context.into(),
            source,
        }
    }

    /// The context string attached to this error.
    pub fn context(&self) -> &str {
        &self.context
    }

    /// Borrow the underlying error.
    pub fn source(&self) -> &E {
        &self.source
    }

    /// Consume the wrapper and return the underlying error.
    pub fn into_source(self) -> E {
        self.source
    }
}

impl<E: fmt::Display> fmt::Display for ContextualError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.context, self.source)
    }
}

impl<E: core::error::Error + 'static> core::error::Error for ContextualError<E> {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// Attach context to a `Result` error value.
///
/// Typical usage attaches a file path and line. This snippet is illustrative;
/// a runnable version lives in `examples/facade_helpers.rs`:
///
/// ```text
/// let value = Query::new(store)
///     .get::<Note>(id)
///     .with_context(|| format!("{}:{}", path, line))?;
/// ```
pub trait ResultContext<T, E> {
    /// Attach an already-built context string to a failing result.
    fn context(self, context: impl Into<String>) -> Result<T, ContextualError<E>>;

    /// Attach context computed lazily only if the result is an error.
    fn with_context<F: FnOnce() -> String>(self, f: F) -> Result<T, ContextualError<E>>;
}

impl<T, E> ResultContext<T, E> for Result<T, E> {
    fn context(self, context: impl Into<String>) -> Result<T, ContextualError<E>> {
        self.map_err(|source| ContextualError::new(context, source))
    }

    fn with_context<F: FnOnce() -> String>(self, f: F) -> Result<T, ContextualError<E>> {
        self.map_err(|source| ContextualError::new(f(), source))
    }
}

/// [`ContextualError`] specialized for [`MerosError`].
pub type MerosContextError = ContextualError<MerosError>;

/// [`ContextualError`] specialized for [`CodecError`].
pub type CodecContextError = ContextualError<CodecError>;
