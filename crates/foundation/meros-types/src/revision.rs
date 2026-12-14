/// The store-wide version counter: how many effective state changes have
/// happened since the store was created.
///
/// Monotonic and orthogonal to object identity — identity is independent of
/// content, while a revision only answers "when did the state last change".
/// Observation is read-only and never advances it; every successful effective
/// change advances it by exactly one (`checked_add`, overflow panics rather
/// than wrapping): a data write, or a *first* registry registration —
/// [`register_type`](Self::register_type), [`register_schema`](Self::register_schema)
/// or [`declare_algebra`](Self::declare_algebra) (Stage A adjudication
/// R01–R04; idempotent repeats and failures advance nothing). See
/// `specs/object-model.md` (版本).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revision(u64);

impl Revision {
    /// The raw count of effective changes so far. Read-only: observing never
    /// advances the revision.
    pub fn as_u64(self) -> u64 {
        self.0
    }

    /// The value this revision takes after exactly one advance — the boundary
    /// a write in progress will land at if its batch commits. Used by the
    /// derivation engine to stamp `produced_at` with the *actual commit
    /// boundary* before application (M-007 point 5.1): mid-transaction the
    /// products' lineages already name this value, and once the commit's
    /// whole-batch +1 lands it equals the live revision. Mirrors
    /// [`Store::advance_revision`]'s `checked_add` panic semantics rather
    /// than wrapping; does not touch the store or its caches (the caller owns
    /// the advance itself).
    pub fn after_one_advance(self) -> Self {
        Revision(
            self.as_u64()
                .checked_add(1)
                .expect("revision space exhausted"),
        )
    }

    /// Rebuild a revision from persisted/diagnostic raw bytes (Codec restore
    /// only; never advances or rewrites live revisions through public API).
    pub fn from_raw(raw: u64) -> Self {
        Revision(raw)
    }
}
