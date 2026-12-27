use super::{Dag, DagError, Plan, cycle};
use alloc::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    vec::Vec,
};

#[derive(Default)]
struct Pending<K> {
    count: usize,
    release: usize,
    successors: Vec<K>,
}

impl<K: Copy + Ord> Dag<K> {
    pub(super) fn repair(&self, plan: &mut Plan<K>) -> Result<(), DagError<K>> {
        // Adding constraints respected by the former minimum preserves it.
        // A globally sorted order is the minimum even without any constraints.
        if (plan.removed.is_empty() || self.descents == 0)
            && plan
                .added
                .iter()
                .all(|(a, b)| self.nodes[a].rank < self.nodes[b].rank)
        {
            return Ok(());
        }
        // A pure deletion of a single edge can change the first choice
        // only if its dependent wins an earlier slot. Probe the nearest
        // remaining predecessor in rank order for dense declarations.
        if let [(from, to)] = plan.removed[..]
            && plan.added.is_empty()
        {
            let node = &self.nodes[&to];
            let rank = node.rank;
            let prefix = &self.order[..rank];
            let deps = &node.incoming;
            let near = prefix.iter().rev().take(deps.len() - 1).position(|id| {
                plan.work.visited += 1;
                *id != from && deps.contains(id)
            });
            let release = near.map_or_else(
                || {
                    plan.work.traversed += deps.len();
                    deps.iter()
                        .filter(|&&id| id != from)
                        .map(|id| self.nodes[id].rank + 1)
                        .max()
                        .unwrap_or(0)
                },
                |i| rank - i,
            );
            // Deferred nodes in this interval ranked ahead of the edited
            // node in the old order. Nothing else changes until it wins.
            let wins = self.order[release..rank].iter().position(|&id| {
                plan.work.visited += 1;
                id > to
            });
            let Some(shift) = wins else {
                return Ok(());
            };
            if node.outgoing.is_empty() {
                plan.offset = release + shift;
                plan.replacement.push(to);
                plan.replacement
                    .extend_from_slice(&self.order[plan.offset..rank]);
                return Ok(());
            }
        }
        // Mark edited nodes and their old descendants. Every new edge ends at
        // a seed, so this also covers all descendants in the candidate graph.
        // The remaining nodes receive no edge from the marked set. In minimum-
        // ready order their relative order is therefore unchanged.
        let mut affected = BTreeMap::new();
        let mut stack = Vec::new();
        for &(_, to) in plan.removed.iter().chain(&plan.added) {
            stack.push(to);
        }
        let mut first = self.order.len();
        let mut end = 0;
        while let Some(id) = stack.pop() {
            if let Entry::Vacant(entry) = affected.entry(id) {
                let node = &self.nodes[&id];
                first = first.min(node.rank);
                end = end.max(node.rank + 1);
                entry.insert(Pending {
                    count: 0,
                    release: 0,
                    successors: Vec::new(),
                });
                plan.work.traversed += node.outgoing.len();
                stack.extend_from_slice(&node.outgoing);
            }
        }
        // One inserted edge closes a cycle exactly when its source is
        // already reachable from the dependent. Every descendant then
        // remains blocked. Include the proposed edge in the witness.
        if let [(from, to)] = plan.added[..]
            && plan.removed.is_empty()
            && affected.contains_key(&from)
        {
            let old = affected
                .keys()
                .flat_map(|&id| self.nodes[&id].outgoing.iter().map(move |&next| (id, next)));
            return Err(cycle(old.chain([(from, to)])));
        }
        // Run Kahn only on the affected nodes. A node needing unaffected
        // predecessors cannot enter the ready set before the last such
        // predecessor has been consumed from the old order.
        let keys = affected.keys().copied().collect::<Vec<_>>();
        let mut waiting = BTreeSet::new();
        let mut removed = plan.removed.iter().copied().peekable();
        let mut added = plan.added.iter().copied().peekable();
        for id in keys {
            let mut release = 0;
            let mut count = 0;
            let mut link = |from| {
                plan.work.traversed += 1;
                if let Some(before) = affected.get_mut(&from) {
                    before.successors.push(id);
                    count += 1;
                } else {
                    release = release.max(self.nodes[&from].rank + 1);
                }
            };
            for &from in &self.nodes[&id].incoming {
                if removed.next_if_eq(&(from, id)).is_none() {
                    link(from);
                }
            }
            while let Some((from, _)) = added.next_if(|&(_, to)| to == id) {
                link(from);
            }
            let pending = affected.get_mut(&id).unwrap();
            pending.count = count;
            pending.release = release;
            if count == 0 {
                waiting.insert((release, id));
                if self.descents != 0 {
                    first = first.min(release);
                }
            }
        }
        plan.work.traversed += plan.removed.len();
        let mut ready = BTreeSet::new();
        let mut cursor = first;
        let mut left = affected.len();
        while left != 0 || cursor < end {
            while cursor < self.order.len() && affected.contains_key(&self.order[cursor]) {
                cursor += 1;
            }
            while let Some(&(release, id)) = waiting.first() {
                if release > cursor {
                    break;
                }
                waiting.pop_first();
                ready.insert(id);
            }
            if let Some(&id) = ready.first()
                && self.order.get(cursor).is_none_or(|&old| id < old)
            {
                ready.pop_first();
                plan.replacement.push(id);
                left -= 1;
                for next in core::mem::take(&mut affected.get_mut(&id).unwrap().successors) {
                    plan.work.traversed += 1;
                    let next_node = affected.get_mut(&next).unwrap();
                    next_node.count -= 1;
                    if next_node.count == 0 {
                        waiting.insert((next_node.release, next));
                    }
                }
            } else if left != 0 && ready.is_empty() && waiting.is_empty() {
                // These successor lists already reflect the entire batch.
                let blocked = affected.iter().filter(|(_, n)| n.count != 0);
                return Err(cycle(blocked.flat_map(|(&from, n)| {
                    n.successors.iter().map(move |&to| (from, to))
                })));
            } else if left != 0 || cursor < end {
                plan.replacement.push(self.order[cursor]);
                cursor += 1;
            }
        }
        plan.work.visited += cursor - first;
        let old = &self.order[first..cursor];
        debug_assert_eq!(old.len(), plan.replacement.len());
        let leading = old
            .iter()
            .zip(&plan.replacement)
            .take_while(|(a, b)| a == b)
            .count();
        let trailing = old[leading..]
            .iter()
            .rev()
            .zip(plan.replacement.iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        plan.replacement.truncate(old.len() - trailing);
        plan.replacement.drain(..leading);
        plan.offset = first + leading;
        Ok(())
    }
}
