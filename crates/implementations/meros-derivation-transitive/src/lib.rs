//! Default transitive derivation engine.
#![forbid(unsafe_code)]

use meros_derivation::Deriver;
use meros_store::StoreWrite;
use meros_types::MerosError;

/// Official transitive derivation implementation.
#[derive(Clone, Copy, Debug, Default)]
pub struct TransitiveDeriver;

impl<S: StoreWrite> Deriver<S> for TransitiveDeriver {
    fn derive(&self, store: &mut S) -> Result<usize, MerosError> {
        store.derive()
    }
}

impl meros_types::CapabilityProvider for TransitiveDeriver {
    fn capability() -> meros_types::Capability {
        meros_types::Capability {
            standard: "Meros Derivation Standard",
            version: "1.0",
            profiles: &["derivation.base", "derivation.transitive"],
        }
    }
}

impl TransitiveDeriver {
    /// Run the default derivation contract inside an explicit transaction handle.
    pub fn derive_in_transaction<T: meros_transaction::TransactionWrite>(
        &self,
        transaction: &mut T,
    ) -> Result<usize, MerosError> {
        transaction.derive()
    }
}
