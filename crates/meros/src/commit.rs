use libmeros::composition::{
    MerosError, Revision, TransactionControl, TransactionWrite, TransactionalStore,
};

/// One successful transaction on one store. The caller chooses the payload:
/// e.g. changed IDs, a projection, or just `()`. A receipt contains no history.
#[derive(Debug, PartialEq, Eq)]
pub struct Commit<T> {
    pub base_revision: Revision,
    pub revision: Revision,
    pub value: T,
}

impl<T> Commit<T> {
    /// Whether the backend advanced its revision, including effective writes
    /// that cancel each other. Revisions are local to a store's lifetime.
    pub fn changed(&self) -> bool {
        self.revision != self.base_revision
    }
}

/// Run a synchronous transaction and expose its result only after commit.
/// Preserves application errors and the backend's first failed write. Use
/// `|tx| -> Result<_, MerosError>` if the error type is otherwise ambiguous.
pub fn commit<S, T, E>(
    store: &mut S,
    body: impl FnOnce(&mut S::Tx<'_>) -> Result<T, E>,
) -> Result<Commit<T>, E>
where
    S: TransactionalStore,
    E: From<MerosError>,
{
    let base_revision = store.revision();
    let mut tx = store.begin();
    let value = match body(&mut tx) {
        Ok(value) => value,
        Err(error) => {
            let failure = tx.check_write().err().map(E::from).unwrap_or(error);
            tx.rollback();
            return Err(failure);
        }
    };
    tx.commit()?;
    Ok(Commit {
        base_revision,
        revision: store.revision(),
        value,
    })
}
