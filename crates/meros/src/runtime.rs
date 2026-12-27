//! Bounded, process-local execution for a single owner of a store or service.
//!
//! Each [`Runtime`] is one independent partition with a FIFO mailbox. State
//! need not be `Send` or `Sync`: its constructor runs on the owner. Send owned
//! inputs and return owned results. Separate runtimes can run in parallel.
//!
//! Jobs run to completion without awaiting. A dropped ticket discards only
//! the response. A panic terminates this partition and closes outstanding
//! replies. No job is retried. Use [`crate::commit`] for atomic mutations;
//! arbitrary jobs have no automatic rollback or durability.
//!
//! ```
//! use meros::{Store, Provenance, runtime::Runtime};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let partition = Runtime::new("notes", 32, Store::new)?;
//! partition.execute(|s| s.register_type::<u64>("note.number"))??;
//! let pending = partition.submit_commit(|tx| {
//!     tx.insert(7u64, Provenance::Declared)
//! })?;
//! // Other work can run here. Async callers can use pending.await.
//! let receipt = pending.wait()??;
//! assert!(receipt.changed());
//! let id = receipt.value;
//! assert_eq!(partition.execute(move |s| s.get::<u64>(id).copied())??, 7);
//! partition.shutdown()?;
//! # Ok(())
//! # }
//! ```

use crate::{Commit, MerosError, TransactionalStore, commit};
use alloc::boxed::Box;
use std::{
    fmt, io,
    sync::{
        Arc,
        mpsc::{self, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
};

mod ticket;
pub use ticket::Ticket;

/// Submission failures and a missing reply are deliberately distinct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeError {
    /// The job was not admitted. Try again after making progress.
    Full,
    /// The partition stopped before admission.
    Closed,
    /// A nested call from this owner would risk a deadlock.
    Reentrant,
    /// An admitted job lost its owner. Its effects may have happened.
    ResponseLost,
    /// Joining the owner at shutdown failed. Earlier receipts remain valid.
    OwnerPanicked,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Full => "Meros runtime queue full",
            Self::Closed => "Meros runtime closed",
            Self::Reentrant => "recursive call to the same Meros owner",
            Self::ResponseLost => "Meros owner stopped before replying, operation outcome unknown",
            Self::OwnerPanicked => "Meros owner panicked during execution",
        })
    }
}

impl std::error::Error for RuntimeError {}

type Job<S> = Box<dyn FnOnce(&mut S) + Send>;

/// Share a handle with `Arc<Runtime<S>>`. Dropping the last handle closes
/// admission without waiting for accepted work. Use [`Self::shutdown`] to join.
pub struct Runtime<S> {
    sender: SyncSender<Job<S>>,
    owner: JoinHandle<()>,
}

impl<S: 'static> Runtime<S> {
    /// Start one worker. Capacity counts queued jobs, excluding the active job.
    pub fn new(
        name: &str,
        capacity: usize,
        init: impl FnOnce() -> S + Send + 'static,
    ) -> io::Result<Self> {
        if capacity == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "zero mailbox capacity",
            ));
        }
        let (sender, receiver) = mpsc::sync_channel::<Job<S>>(capacity);
        let owner = thread::Builder::new().name(name.into()).spawn(move || {
            let mut state = init();
            for job in receiver {
                job(&mut state);
            }
        })?;
        Ok(Self { sender, owner })
    }

    fn check_owner(&self) -> Result<(), RuntimeError> {
        if self.owner.thread().id() == thread::current().id() {
            return Err(RuntimeError::Reentrant);
        }
        Ok(())
    }

    /// Wait for admission and the owned result. Use from a blocking thread.
    pub fn execute<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut S) -> T + Send + 'static,
    ) -> Result<T, RuntimeError> {
        self.check_owner()?;
        let (reply, ticket) = ticket::pair();
        self.sender
            .send(Box::new(move |state| reply.finish(job(state))))
            .map_err(|_| RuntimeError::Closed)?;
        ticket.wait()
    }

    /// Immediate bounded admission. Await the returned ticket or call its
    /// blocking [`Ticket::wait`]. A full mailbox never runs the rejected job.
    pub fn submit<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut S) -> T + Send + 'static,
    ) -> Result<Ticket<T>, RuntimeError> {
        self.check_owner()?;
        let (reply, ticket) = ticket::pair();
        self.sender
            .try_send(Box::new(move |state| reply.finish(job(state))))
            .map_err(|e| match e {
                TrySendError::Full(_) => RuntimeError::Full,
                TrySendError::Disconnected(_) => RuntimeError::Closed,
            })?;
        Ok(ticket)
    }

    /// Drain all admitted jobs. Returns an error if the owner panicked.
    pub fn shutdown(self) -> Result<(), RuntimeError> {
        self.check_owner()?;
        drop(self.sender);
        self.owner.join().map_err(|_| RuntimeError::OwnerPanicked)
    }
}

/// Share one immutable transaction result among downstream readers.
pub type SharedCommit<T, E = MerosError> = Result<Arc<Commit<T>>, E>;

impl<S: TransactionalStore + 'static> Runtime<S> {
    /// Run one atomic, synchronous closure on the owner. A failed transaction
    /// returns its domain error without publishing a receipt. Dropping the
    /// ticket never cancels a write. Use a single consumer for the ticket,
    /// then clone the returned Arc to fan out the committed data.
    pub fn submit_commit<T, E>(
        &self,
        body: impl FnOnce(&mut S::Tx<'_>) -> Result<T, E> + Send + 'static,
    ) -> Result<Ticket<SharedCommit<T, E>>, RuntimeError>
    where
        T: Send + Sync + 'static,
        E: From<MerosError> + Send + 'static,
    {
        self.submit(move |store| commit(store, body).map(Arc::new))
    }
}
