use super::{Edge, RelationChanges};
use alloc::vec::Vec;

/// Net change in the number of independent direct supports. Only one side
/// is nonzero. A count of zero after applying a deletion withdraws the fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupportDelta<K> {
    pub key: K,
    pub removed: usize,
    pub added: usize,
}

impl<K> SupportDelta<K> {
    /// The caller owns the counts at the matching base version.
    /// Underflow or overflow signals that the view must be rebuilt.
    pub fn after(&self, before: usize) -> Option<usize> {
        before.checked_sub(self.removed)?.checked_add(self.added)
    }
}

impl RelationChanges {
    /// Group supports by an application-selected key (for example, target).
    /// Returning `None` excludes an edge. Emit one net change per affected
    /// key in sorted order, omitting transfers with zero net count. The
    /// original identities remain available for consumers of the edge set.
    /// This is one-hop propagation, not recursive proof maintenance.
    pub fn support_deltas<K: Ord, F: FnMut(&Edge) -> Option<K>>(
        &self,
        mut key: F,
    ) -> impl Iterator<Item = SupportDelta<K>> + use<K, F> {
        let mut effects = Vec::new();
        let mut single = None;
        let len = self.removed.len() + self.added.len();
        if len == 1 {
            let added = self.added.len();
            single =
                key(self.removed.first().or(self.added.first()).unwrap()).map(|key| SupportDelta {
                    key,
                    removed: 1 - added,
                    added,
                });
        } else {
            effects.reserve(len);
            for (edges, added) in [(&self.removed, false), (&self.added, true)] {
                effects.extend(edges.iter().filter_map(|e| key(e).map(|k| (k, added))));
            }
            effects.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        }
        let mut effects = effects.into_iter().peekable();
        single.into_iter().chain(core::iter::from_fn(move || {
            while let Some((key, first)) = effects.next() {
                let (mut added, mut removed) = (usize::from(first), usize::from(!first));
                while let Some((_, next)) = effects.next_if(|(k, _)| *k == key) {
                    added += usize::from(next);
                    removed += usize::from(!next);
                }
                if added != removed {
                    return Some(SupportDelta {
                        key,
                        removed: removed.saturating_sub(added),
                        added: added.saturating_sub(removed),
                    });
                }
            }
            None
        }))
    }
}
