//! Repeated application writes against the real in-memory Store.
extern crate alloc;

use super::{DefaultMerosCore, HEAP, MerosError, Provenance, QueryEngine, Serial};
use alloc::vec::Vec;
use core::fmt::Write;
use meros::{ObjectId, Store, Transaction};

const ROUNDS: usize = 512;
const SCRATCH: usize = 8192;

struct Fixture<Q> {
    source: ObjectId,
    target: ObjectId,
    edge: ObjectId,
    indexed: Q,
}

impl<Q: QueryEngine<Store>> Fixture<Q> {
    fn add(
        &self,
        tx: &mut Transaction<'_>,
        value: u64,
    ) -> Result<(ObjectId, ObjectId), MerosError> {
        tx.update_payload(self.source, value, Provenance::Observed)?;
        let new = tx.insert(value, Provenance::Declared)?;
        let link = tx
            .insert_relation(
                "path",
                &[("from", new), ("to", self.target)],
                Provenance::Declared,
            )?
            .object_id();
        Ok((new, link))
    }

    fn check(
        &self,
        store: &Store,
        rev: u64,
        value: u64,
        extra: Option<(ObjectId, ObjectId)>,
    ) -> Result<(), MerosError> {
        assert_eq!(store.revision().as_u64(), rev);
        assert_eq!(*store.get::<u64>(self.source)?, value);
        assert_eq!(*store.get::<u64>(self.target)?, 22);
        assert_eq!(
            store.provenance_of(self.source),
            Some(if value == 11 {
                Provenance::Declared
            } else {
                Provenance::Observed
            })
        );
        assert_eq!(store.provenance_of(self.edge), Some(Provenance::Observed));
        assert!(
            store
                .bindings_of(self.edge)?
                .eq([("from", self.source), ("to", self.target)])
        );
        if let Some((id, edge)) = extra {
            assert_eq!(*store.get::<u64>(id)?, value);
            assert!(
                store
                    .bindings_of(edge)?
                    .eq([("from", id), ("to", self.target)])
            );
            assert!(store.involving_role("path", "from", id)?.eq([edge]));
        }
        let objects = [self.source, self.target]
            .into_iter()
            .chain(extra.map(|p| p.0));
        assert!(store.objects_of_type("node").eq(objects));
        let expected = [self.edge].into_iter().chain(extra.map(|p| p.1));
        assert!(store.relations_of("path")?.eq(expected.clone()));
        assert!(
            store
                .involving_role("path", "to", self.target)?
                .eq(expected.clone())
        );
        assert!(
            self.indexed
                .involving_role(store, "path", "to", self.target)?
                .into_iter()
                .eq(expected)
        );
        Ok(())
    }
}

// Explicitly fallible application allocation while writes are uncommitted.
// Touch both ends on success so the requested space has an observable use.
fn scratch_denied() -> bool {
    let mut bytes = Vec::<u8>::new();
    let denied = HEAP.usage().denied;
    if bytes.try_reserve_exact(SCRATCH).is_err() {
        assert_eq!(HEAP.usage().denied, denied + 1);
        assert_eq!(HEAP.usage().last_denied, SCRATCH);
        return true;
    }
    bytes.resize(SCRATCH, 0xa5);
    let buffer = core::hint::black_box(&bytes);
    assert_eq!(buffer[0], 0xa5);
    assert_eq!(buffer[SCRATCH - 1], 0xa5);
    false
}

pub fn run(
    core: &mut DefaultMerosCore,
    source: ObjectId,
    target: ObjectId,
    edge: ObjectId,
) -> Result<(), MerosError> {
    let fixture = Fixture {
        source,
        target,
        edge,
        indexed: *core.query(),
    };
    let store = core.store_mut();
    let mut revision = store.revision().as_u64();
    let mut value = 11;
    fixture.check(store, revision, value, None)?;
    let stable = HEAP.usage();
    let _ = writeln!(
        Serial,
        "READY revision={revision} live={} occupied={}",
        stable.live, stable.occupied
    );
    let mut recovered = 0;
    for round in 0..ROUNDS {
        let mut tx = store.begin_transaction();
        if round == 0 {
            let _ = writeln!(Serial, "BEGIN revision={revision} round={round}");
        }
        let transient = fixture.add(&mut tx, u64::MAX)?;
        fixture.check(&tx, revision, u64::MAX, Some(transient))?;
        if round.is_multiple_of(2) {
            tx.rollback();
        } else if scratch_denied() {
            recovered += 1;
        }
        drop(tx);
        assert!(!store.exists(transient.0) && !store.exists(transient.1));
        fixture.check(store, revision, value, None)?;

        // A new transaction must still receive fresh identities, commit
        // exactly once, and remove the records without stale index entries.
        let mut tx = store.begin_transaction();
        value += 1;
        let written = fixture.add(&mut tx, value)?;
        assert!(written.0 > transient.1);
        tx.commit()?;
        revision += 1;
        fixture.check(store, revision, value, Some(written))?;
        let mut tx = store.begin_transaction();
        tx.remove(written.1)?;
        tx.remove(written.0)?;
        tx.commit()?;
        revision += 1;
        assert!(!store.exists(written.0) && !store.exists(written.1));
        fixture.check(store, revision, value, None)?;
        let after = HEAP.usage();
        assert_eq!(after.live, stable.live);
        assert_eq!(after.occupied, stable.occupied);
    }
    assert_eq!(recovered, HEAP.usage().denied);
    let _ = writeln!(
        Serial,
        "CHECKED rounds={ROUNDS} revision={revision} payload={value} recovered={recovered} live={} occupied={}",
        stable.live, stable.occupied
    );
    #[cfg(feature = "exhaust")]
    terminal(store, &fixture, revision)?;
    Ok(())
}

// Observe an infallible Core allocation failing. There is no rollback
// observation after abort, only a final verified commit and an active write.
#[cfg(feature = "exhaust")]
fn terminal(
    store: &mut Store,
    fixture: &Fixture<impl QueryEngine<Store>>,
    revision: u64,
) -> Result<(), MerosError> {
    let mut tx = store.begin_transaction();
    let transient = fixture.add(&mut tx, u64::MAX)?;
    fixture.check(&tx, revision, u64::MAX, Some(transient))?;
    let _ = writeln!(
        Serial,
        "OPEN revision={revision} transient_edge={} denied={}",
        transient.1,
        HEAP.usage().denied
    );
    for value in 0..4096u64 {
        let id = tx.insert(value, Provenance::Declared)?;
        assert_eq!(*tx.get::<u64>(id)?, value);
    }
    panic!("expected allocator exhaustion");
}
