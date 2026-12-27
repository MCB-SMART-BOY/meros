#![cfg(feature = "runtime")]

use meros::runtime::{Runtime, RuntimeError, Ticket};
use meros::{MerosError, ObjectId, ObjectRead, Provenance, Store, commit};
use std::{
    cell::Cell,
    panic,
    pin::Pin,
    rc::Rc,
    sync::{Arc, mpsc},
    task::{Context, Poll, Wake, Waker},
    thread,
    time::Duration,
};

#[derive(Debug, PartialEq, Eq)]
enum ReviewError {
    Store(MerosError),
    Changed,
    Rejected,
}

impl From<MerosError> for ReviewError {
    fn from(error: MerosError) -> Self {
        Self::Store(error)
    }
}

const TIMEOUT: Duration = Duration::from_secs(5);

// Bound even blocking operations such as execute, wait and shutdown.
fn bounded(test: fn()) {
    let (done, result) = mpsc::channel();
    thread::spawn(move || {
        let _ = done.send(panic::catch_unwind(test));
    });
    if let Err(panic) = result.recv_timeout(2 * TIMEOUT).unwrap() {
        panic::resume_unwind(panic);
    }
}

// Return only after the job is running, with the mailbox free for another job.
fn gated<S: 'static, T: Send + 'static>(
    rt: &Runtime<S>,
    job: impl FnOnce(&mut S) -> T + Send + 'static,
) -> (mpsc::Sender<()>, Ticket<T>) {
    let (started, ready) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let ticket = rt
        .submit(move |state| {
            started.send(()).unwrap();
            gate.recv_timeout(TIMEOUT).unwrap();
            job(state)
        })
        .unwrap();
    ready.recv_timeout(TIMEOUT).unwrap();
    (release, ticket)
}

#[test]
fn one_fifo_for_execute_and_submit_even_when_a_ticket_is_dropped() {
    bounded(|| {
        let rt = Runtime::new("fifo", 1, Vec::new).unwrap();
        let (release, first) = gated(&rt, |log| log.push(1));
        drop(rt.submit(|log| log.push(2)).unwrap());
        assert_eq!(rt.submit(|log| log.push(3)).err(), Some(RuntimeError::Full));
        release.send(()).unwrap();
        assert_eq!(rt.execute(std::mem::take).unwrap(), [1, 2]);
        first.wait().unwrap();
        rt.shutdown().unwrap();
    });
}

#[test]
fn queued_publication_rechecks_the_reviewed_draft_on_the_owner() {
    bounded(|| {
        let rt = Runtime::new("review", 1, Store::new).unwrap();
        let (draft, published) = rt
            .execute(|store| {
                store.register_type::<u32>("draft.version").unwrap();
                let draft = store.insert(1u32, Provenance::Declared).unwrap();
                let published = store.create_scope([], Provenance::Declared).unwrap();
                (draft, published.object_id())
            })
            .unwrap();
        let publish = |reviewed: u32| {
            rt.submit_commit(move |tx| -> Result<(), ReviewError> {
                if *tx.get::<u32>(draft)? != reviewed {
                    return Err(ReviewError::Changed);
                }
                tx.add_member(published, draft)?;
                Ok(())
            })
            .unwrap()
        };

        // The edit cannot run until the review of version 1 is already queued.
        let (release, edit) = gated(&rt, move |store| {
            store
                .update_payload(draft, 2u32, Provenance::Declared)
                .unwrap();
            store.revision()
        });
        let stale = publish(1);
        release.send(()).unwrap();
        let edited = edit.wait().unwrap();
        assert_eq!(stale.wait().unwrap().unwrap_err(), ReviewError::Changed);
        rt.execute(move |store| {
            assert_eq!(store.revision(), edited);
            assert!(!store.contains_member(published, draft).unwrap());
        })
        .unwrap();
        let accepted = publish(2).wait().unwrap().unwrap();
        assert_eq!(accepted.revision, edited.after_one_advance());
        rt.execute(move |store| assert!(store.contains_member(published, draft).unwrap()))
            .unwrap();
        rt.shutdown().unwrap();
    });
}

struct Signal(mpsc::Sender<u8>, u8);
impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.0.send(self.1).unwrap();
    }
}

#[test]
fn pending_ticket_wakes_only_the_latest_waker() {
    bounded(|| {
        let rt = Runtime::new("future", 1, || ()).unwrap();
        let (release, mut ticket) = gated(&rt, |_| 42);
        let (signal, wakes) = mpsc::channel();
        let mut poll = |id| {
            let waker = Waker::from(Arc::new(Signal(signal.clone(), id)));
            Pin::new(&mut ticket).poll(&mut Context::from_waker(&waker))
        };
        assert_eq!(poll(1), Poll::Pending);
        assert_eq!(poll(2), Poll::Pending);
        release.send(()).unwrap();
        assert_eq!(wakes.recv_timeout(TIMEOUT), Ok(2));
        assert_eq!(poll(3), Poll::Ready(Ok(42)));
        rt.shutdown().unwrap();
        assert!(wakes.try_recv().is_err());
    });
}

#[test]
fn a_dropped_receiver_does_not_cancel_a_commit_or_a_draining_owner() {
    bounded(|| {
        let rt = Runtime::new("drain", 2, Store::new).unwrap();
        let (release, first) = gated(&rt, |_| ());
        let commit = rt
            .submit_commit(|tx| tx.create_scope([], Provenance::Declared))
            .unwrap();
        drop(commit);
        let check = rt.submit(|store| store.revision().as_u64()).unwrap();
        drop(rt);
        release.send(()).unwrap();
        first.wait().unwrap();
        assert_eq!(check.wait(), Ok(1));
    });
}

#[test]
fn failed_wake_during_owner_unwind_still_leaves_a_terminal_result() {
    bounded(|| {
        let rt = Runtime::new("wake", 1, || ()).unwrap();
        let (release, mut ticket) = gated(&rt, |_| -> () { panic!("owner panic") });
        let (send, closed) = mpsc::channel();
        drop(closed);
        let waker = Waker::from(Arc::new(Signal(send, 1)));
        let mut context = Context::from_waker(&waker);
        assert_eq!(Pin::new(&mut ticket).poll(&mut context), Poll::Pending);
        release.send(()).unwrap();
        assert_eq!(rt.shutdown(), Err(RuntimeError::OwnerPanicked));
        assert_eq!(
            Pin::new(&mut ticket).poll(&mut context),
            Poll::Ready(Err(RuntimeError::ResponseLost))
        );
    });
}

#[test]
fn panic_loses_active_and_queued_replies_and_closes_admission() {
    bounded(|| {
        let rt = Runtime::new("panic", 1, || ()).unwrap();
        let receipt = rt.execute(|_| 7).unwrap();
        let (effects, observed) = mpsc::channel();
        let pending = effects.clone();
        let (release, active) = gated(&rt, move |_| -> () {
            effects.send("executed").unwrap();
            panic!("owner panic")
        });
        let queued = rt.submit(move |_| pending.send("queued").unwrap()).unwrap();
        release.send(()).unwrap();
        assert_eq!(active.wait(), Err(RuntimeError::ResponseLost));
        assert_eq!(queued.wait(), Err(RuntimeError::ResponseLost));
        assert_eq!(receipt, 7);
        assert_eq!(observed.try_iter().collect::<Vec<_>>(), ["executed"]);
        assert_eq!(rt.submit(|_| ()).err(), Some(RuntimeError::Closed));
        assert_eq!(rt.execute(|_| ()), Err(RuntimeError::Closed));
        assert_eq!(rt.shutdown(), Err(RuntimeError::OwnerPanicked));
    });
}

#[test]
fn independent_owners_make_progress_with_thread_local_state_and_reject_reentry() {
    bounded(|| {
        let a = Runtime::new("blocked", 1, || ()).unwrap();
        let (release, active) = gated(&a, |_| thread::current().id());
        let caller = thread::current().id();
        let b = Arc::new(
            Runtime::new("local", 1, || Rc::new(Cell::new(thread::current().id()))).unwrap(),
        );
        let nested = b.clone();
        let owner = b
            .execute(move |state| {
                assert_eq!(state.get(), thread::current().id());
                assert_eq!(nested.execute(|_| ()), Err(RuntimeError::Reentrant));
                assert_eq!(nested.submit(|_| ()).err(), Some(RuntimeError::Reentrant));
                state.get()
            })
            .unwrap();
        assert_ne!(owner, caller);
        release.send(()).unwrap();
        assert_ne!(active.wait().unwrap(), owner);
        a.shutdown().unwrap();
    });
}

#[test]
fn commit_rolls_back_domain_errors_and_reports_the_first_failed_write() {
    let mut store = Store::new();
    let rejected = commit(&mut store, |tx| {
        tx.create_scope([], Provenance::Declared)?;
        Err::<(), _>(ReviewError::Rejected)
    });
    assert_eq!(rejected.unwrap_err(), ReviewError::Rejected);
    let missing = ObjectId::from_raw(99).unwrap();
    let failed = commit(&mut store, |tx| {
        tx.create_scope([], Provenance::Declared)?;
        assert_eq!(tx.remove(missing), Err(MerosError::NotFound(missing)));
        Err::<(), _>(MerosError::SchemaNotFound("later".into()))
    });
    assert_eq!(failed, Err(MerosError::NotFound(missing)));
    assert!(store.object_ids().is_empty());
    assert_eq!(store.revision().as_u64(), 0);
}

#[test]
fn shared_commits_distinguish_empty_transactions_from_net_zero_writes() {
    bounded(|| {
        let rt = Runtime::new("store", 2, Store::new).unwrap();
        let missing = ObjectId::from_raw(99).unwrap();
        let aborted = rt
            .submit_commit(move |tx| {
                tx.create_scope([], Provenance::Declared)?;
                let _ = tx.remove(missing);
                Ok::<_, MerosError>(())
            })
            .unwrap();
        assert_eq!(aborted.wait().unwrap(), Err(MerosError::NotFound(missing)));
        let empty = rt.submit_commit(|_| Ok::<_, MerosError>(())).unwrap();
        let written = rt
            .submit_commit(|tx| {
                let id = tx.create_scope([], Provenance::Declared)?.object_id();
                tx.remove(id)?;
                Ok::<_, MerosError>(id)
            })
            .unwrap();
        let empty = empty.wait().unwrap().unwrap();
        let receipt = written.wait().unwrap().unwrap();
        assert_eq!(empty.revision.as_u64(), 0);
        assert!(!empty.changed());
        assert!(receipt.changed());
        assert_eq!(receipt.base_revision, empty.revision);
        assert_eq!(receipt.revision, empty.revision.after_one_advance());
        let reader = receipt.clone();
        let seen = rt
            .execute(move |store| {
                assert_eq!(store.revision(), reader.revision);
                assert!(!store.exists(reader.value));
                assert!(store.object_ids().is_empty());
                reader
            })
            .unwrap();
        assert!(Arc::ptr_eq(&receipt, &seen));
        rt.shutdown().unwrap();
    });
}
