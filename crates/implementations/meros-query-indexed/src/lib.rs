//! Default indexed query engine implementing the public QueryEngine contract.
#![forbid(unsafe_code)]

use meros_query::QueryEngine;
use meros_store::StoreRead;

/// Default query engine. It preserves the standard query results independently
/// of the concrete store implementation.
#[derive(Clone, Copy, Debug, Default)]
pub struct IndexedQuery;

impl<S: StoreRead + ?Sized> QueryEngine<S> for IndexedQuery {}

impl meros_types::CapabilityProvider for IndexedQuery {
    fn capability() -> meros_types::Capability {
        meros_types::Capability {
            standard: "Meros Query Standard",
            version: "1.0",
            profiles: &["query.base", "query.indexed"],
        }
    }
}
