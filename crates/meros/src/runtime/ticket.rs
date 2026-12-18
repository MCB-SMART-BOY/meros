use super::RuntimeError;
use std::{
    pin::Pin,
    sync::{Arc, Condvar, Mutex},
    task::{Context, Poll, Waker},
};

/// Exactly one receiver. Losing interest in a reply does not cancel a job.
#[must_use = "the job is admitted even if this ticket is dropped"]
pub struct Ticket<T>(Arc<Slot<T>>);

pub(super) struct Reply<T>(Option<Arc<Slot<T>>>);

struct Slot<T> {
    state: Mutex<State<T>>,
    ready: Condvar,
}

enum State<T> {
    Pending(Option<Waker>),
    Blocking,
    Done(Result<T, RuntimeError>),
    Taken,
}

pub(super) fn pair<T>() -> (Reply<T>, Ticket<T>) {
    let slot = Arc::new(Slot {
        state: Mutex::new(State::Pending(None)),
        ready: Condvar::new(),
    });
    (Reply(Some(slot.clone())), Ticket(slot))
}

impl<T> Slot<T> {
    fn complete(&self, result: Result<T, RuntimeError>) {
        let old = std::mem::replace(&mut *self.state.lock().unwrap(), State::Done(result));
        // A pipelined reply often arrives before the receiver parks.
        match old {
            State::Blocking => self.ready.notify_one(),
            State::Pending(Some(waker)) => {
                // An executor callback must not unwind through a panicking
                // owner's Reply destructor. The result is already available.
                let _ = std::panic::catch_unwind(|| waker.wake());
            }
            _ => {}
        }
    }
}

impl<T> Reply<T> {
    pub(super) fn finish(mut self, result: T) {
        self.0.take().unwrap().complete(Ok(result));
    }
}

impl<T> Drop for Reply<T> {
    fn drop(&mut self) {
        if let Some(slot) = self.0.take() {
            slot.complete(Err(RuntimeError::ResponseLost));
        }
    }
}

impl<T> Ticket<T> {
    /// Block the current thread for this reply. Do not wait on an owner
    /// thread for work that depends on that same owner.
    pub fn wait(self) -> Result<T, RuntimeError> {
        let mut state = self.0.state.lock().unwrap();
        loop {
            match std::mem::replace(&mut *state, State::Blocking) {
                State::Done(value) => return value,
                State::Taken => panic!("ticket already consumed"),
                State::Pending(Some(waker)) => {
                    // Transitioning from a polled future to a blocking wait.
                    drop(state);
                    drop(waker);
                    state = self.0.state.lock().unwrap();
                }
                _ => state = self.0.ready.wait(state).unwrap(),
            }
        }
    }
}

impl<T> Future for Ticket<T> {
    type Output = Result<T, RuntimeError>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // Waker vtable calls, including clone and drop, run outside the lock.
        let waker = cx.waker().clone();
        let mut state = self.0.state.lock().unwrap();
        match std::mem::replace(&mut *state, State::Taken) {
            State::Pending(previous) => {
                *state = State::Pending(Some(waker));
                drop(state);
                drop(previous);
                Poll::Pending
            }
            State::Done(value) => Poll::Ready(value),
            _ => panic!("ticket already consumed"),
        }
    }
}
