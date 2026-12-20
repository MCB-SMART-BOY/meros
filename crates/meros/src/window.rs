use alloc::collections::VecDeque;
use core::fmt;

/// One committed transition, shared by all readers of a [`ChangeWindow`].
#[derive(Debug, PartialEq, Eq)]
pub struct Transition<V, T> {
    pub base: V,
    pub version: V,
    pub value: T,
}

/// Publication did not start at the current version or reused a live token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VersionMismatch;

impl fmt::Display for VersionMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected a transition from the current version to a fresh version")
    }
}

impl core::error::Error for VersionMismatch {}

/// Bounded, process-local replay of published results. Each reader retains
/// only its cursor. Reads borrow the same payload and never consume it.
///
/// Use a distinct version for each published state, including after reset.
/// If a store revision can recur (reload, fork, or another partition), pair
/// it with an epoch owned by the publisher. The window cannot detect reuse
/// of an evicted token. Publish *after* commit, skip unchanged versions, and
/// rotate the window on a gap. This does not observe raw Store mutations.
///
/// ```
/// use meros::ChangeWindow;
/// let mut window = ChangeWindow::new(7, 1);
/// window.publish(7, 9, "patch")?;
/// assert_eq!(window.since(7).unwrap().next().unwrap().value, "patch");
/// assert_eq!(window.since(9).unwrap().len(), 0);
/// assert!(window.since(8).is_none()); // no matching base, request a snapshot
/// # Ok::<_, meros::VersionMismatch>(())
/// ```
#[derive(Debug)]
pub struct ChangeWindow<V, T> {
    version: V,
    capacity: usize,
    transitions: VecDeque<Transition<V, T>>,
}

impl<V: Copy + Eq, T> ChangeWindow<V, T> {
    /// Retain at most `capacity` transitions. Zero stores only the cursor.
    pub fn new(version: V, capacity: usize) -> Self {
        Self {
            version,
            capacity,
            transitions: VecDeque::with_capacity(capacity),
        }
    }

    pub fn version(&self) -> V {
        self.version
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.transitions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.transitions.is_empty()
    }

    /// Append exactly one contiguous transition. Errors leave the window
    /// unchanged. Versions need not be consecutive integers or ordered.
    pub fn publish(&mut self, base: V, version: V, value: T) -> Result<(), VersionMismatch> {
        if base != self.version
            || base == version
            || self.transitions.iter().any(|t| t.base == version)
        {
            return Err(VersionMismatch);
        }
        if self.capacity > 0 {
            if self.transitions.len() == self.capacity {
                self.transitions.pop_front();
            }
            self.transitions.push_back(Transition {
                base,
                version,
                value,
            });
        }
        self.version = version;
        Ok(())
    }

    /// Contiguous patches in publication order, empty if already current.
    /// An unknown, future or expired base requires a fresh snapshot (`None`).
    pub fn since(&self, base: V) -> Option<impl ExactSizeIterator<Item = &Transition<V, T>>> {
        let start = if base == self.version {
            self.transitions.len()
        } else {
            self.transitions.iter().position(|t| t.base == base)?
        };
        Some(self.transitions.range(start..))
    }
}
