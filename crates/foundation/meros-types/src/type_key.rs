use std::fmt;
use std::sync::Arc;

/// A stable, string-typed identifier for a registered object type.
///
/// This — not `std::any::TypeId` — is the identity that persistence and
/// cross-process protocols must use (Bootstrap 3.1). `TypeId` appears only
/// inside this crate, for in-process dispatch and error messages.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct TypeKey(Arc<str>);

impl TypeKey {
    pub fn new(key: &str) -> Self {
        Self(Arc::from(key))
    }

    /// The key as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TypeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::borrow::Borrow<str> for TypeKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl From<&str> for TypeKey {
    fn from(key: &str) -> Self {
        Self::new(key)
    }
}
