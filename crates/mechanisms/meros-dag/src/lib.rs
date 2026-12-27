//! Deterministic directed acyclic graphs over ordered application keys.
//!
//! Rows are (node, prerequisites). Edges point from prerequisite to dependent.
//! The smallest ready key is chosen at every step, even after a deletion.
//! Planning borrows a graph without mutating it. Install a successful plan
//! only on that same graph state, for example after a durable write succeeds.
//!
//! Uses `no_std` with `alloc`. Each plan shares its graph's state token
//! through `Arc`, which requires pointer-width atomics on the target.
#![no_std]

extern crate alloc;

use alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    vec::Vec,
};
use core::{fmt, ops::Range};

/// Graph keys are available for local diagnosis. Display and Debug omit them.
#[derive(Clone, PartialEq, Eq)]
pub enum DagError<K> {
    DuplicateNode(K),
    UnknownNode(K),
    Missing {
        node: K,
        prerequisite: K,
    },
    DuplicateEdge {
        node: K,
        prerequisite: K,
    },
    MissingEdge {
        node: K,
        prerequisite: K,
    },
    Cycle {
        /// Smallest unresolved key, possibly downstream of the cycle.
        unresolved: K,
        /// One deterministic simple cycle in the proposed graph. Consecutive
        /// keys run from prerequisite to dependent. The least key on this
        /// cycle occurs at both ends, including for a self-loop `[k, k]`.
        witness: Box<[K]>,
    },
    StalePlan,
}

impl<K> fmt::Display for DagError<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::DuplicateNode(_) => "duplicate node",
            Self::UnknownNode(_) => "unknown node",
            Self::Missing { .. } => "missing prerequisite",
            Self::DuplicateEdge { .. } => "duplicate dependency",
            Self::MissingEdge { .. } => "dependency to remove does not exist",
            Self::Cycle { .. } => "dependency cycle",
            Self::StalePlan => "plan belongs to a different graph state",
        })
    }
}

impl<K> fmt::Debug for DagError<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DagError({self})")
    }
}

impl<K> core::error::Error for DagError<K> {}

// Only after rejection, use the edges leaving unresolved nodes. Their targets
// are also unresolved, and each has at least one unresolved prerequisite.
#[cold]
fn cycle<K: Copy + Ord>(edges: impl Iterator<Item = (K, K)>) -> DagError<K> {
    let mut predecessor = BTreeMap::new();
    for (from, to) in edges {
        let prior = predecessor.entry(to).or_insert(from);
        *prior = (*prior).min(from);
    }
    let unresolved = *predecessor.first_key_value().unwrap().0;

    // Following the least blocked prerequisite must revisit a key. Remove
    // entries as we go so no recursion or second visited index is needed.
    let mut walk = Vec::new();
    let mut key = unresolved;
    while let Some(previous) = predecessor.remove(&key) {
        walk.push(key);
        key = previous;
    }
    let start = walk.iter().position(|&k| k == key).unwrap();
    walk.drain(..start);
    walk.reverse();
    let (pivot, _) = walk.iter().enumerate().min_by_key(|&(_, k)| k).unwrap();
    walk.rotate_left(pivot);
    walk.push(walk[0]);
    DagError::Cycle {
        unresolved,
        witness: walk.into_boxed_slice(),
    }
}

/// Algorithmic work excluding map lookups, sorting, and vector shifts.
#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub struct Work {
    /// Number of final declarations, zero for explicit edits.
    pub declarations: usize,
    /// Supplied final prerequisites or individual explicit edits.
    pub inputs: usize,
    /// Old prerequisites in rows compared against complete declarations.
    pub compared: usize,
    /// Order slots examined while locating or repairing the affected interval.
    pub visited: usize,
    /// Adjacency entries inspected during order repair.
    pub traversed: usize,
}

#[derive(Debug, PartialEq, Eq)]
struct Node<K> {
    incoming: BTreeSet<K>,
    outgoing: Vec<K>,
    rank: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Dag<K> {
    nodes: BTreeMap<K, Node<K>>,
    order: Vec<K>,
    descents: usize,
    // Pointer identity is private and local. A live plan pins its base.
    base: Arc<()>,
}

/// A validated proposal. Edge lists are sorted by dependent, then prerequisite.
#[derive(Debug, Clone)]
pub struct Plan<K> {
    base: Arc<()>,
    removed: Vec<(K, K)>,
    added: Vec<(K, K)>,
    offset: usize,
    replacement: Vec<K>,
    work: Work,
}

impl<K> Plan<K> {
    pub fn added(&self) -> &[(K, K)] {
        &self.added
    }
    pub fn removed(&self) -> &[(K, K)] {
        &self.removed
    }
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }
    /// Smallest contiguous range covering all changed positions.
    pub fn reordered(&self) -> Option<Range<usize>> {
        (!self.replacement.is_empty()).then_some(self.offset..self.offset + self.replacement.len())
    }
    pub fn work(&self) -> Work {
        self.work
    }
}

fn descents<K: Ord>(keys: &[K]) -> usize {
    keys.windows(2).filter(|p| p[0] > p[1]).count()
}

impl<K: Copy + Ord> Dag<K> {
    /// Build and validate the whole graph, including isolates.
    pub fn build<I: IntoIterator<Item = K>>(
        rows: impl IntoIterator<Item = (K, I)>,
    ) -> Result<Self, DagError<K>> {
        // Sort once to emit sorted successor lists and construct the map in
        // key order. Its initial ranks also suffice whenever all edges agree
        // with the key order.
        let mut rows: Vec<_> = rows.into_iter().collect();
        rows.sort_unstable_by_key(|(k, _)| *k);
        if let Some(pair) = rows.windows(2).find(|w| w[0].0 == w[1].0) {
            return Err(DagError::DuplicateNode(pair[0].0));
        }
        let mut nodes: BTreeMap<_, _> = rows
            .iter()
            .enumerate()
            .map(|(rank, &(key, _))| {
                (
                    key,
                    Node {
                        rank,
                        incoming: BTreeSet::new(),
                        outgoing: Vec::new(),
                    },
                )
            })
            .collect();
        let mut sorted = true;
        for (node, deps) in rows {
            let mut incoming = BTreeSet::new();
            for prerequisite in deps {
                if !incoming.insert(prerequisite) {
                    return Err(DagError::DuplicateEdge { node, prerequisite });
                }
                sorted &= prerequisite < node;
                nodes
                    .get_mut(&prerequisite)
                    .ok_or(DagError::Missing { node, prerequisite })?
                    .outgoing
                    .push(node);
            }
            if !incoming.is_empty() {
                nodes.get_mut(&node).unwrap().incoming = incoming;
            }
        }
        let order = if sorted {
            nodes.keys().copied().collect()
        } else {
            let mut ready = BTreeSet::new();
            let mut counts = Vec::with_capacity(nodes.len());
            for (&id, n) in &nodes {
                counts.push(n.incoming.len());
                if n.incoming.is_empty() {
                    ready.insert(id);
                }
            }
            let mut order = Vec::with_capacity(nodes.len());
            while let Some(id) = ready.pop_first() {
                order.push(id);
                for next in &nodes[&id].outgoing {
                    let count = &mut counts[nodes[next].rank];
                    *count -= 1;
                    if *count == 0 {
                        ready.insert(*next);
                    }
                }
            }
            if order.len() != nodes.len() {
                let blocked = nodes.iter().filter(|(_, n)| counts[n.rank] > 0);
                return Err(cycle(blocked.flat_map(|(&from, n)| {
                    n.outgoing.iter().map(move |&to| (from, to))
                })));
            }
            for (rank, key) in order.iter().enumerate() {
                nodes.get_mut(key).unwrap().rank = rank;
            }
            order
        };
        Ok(Self {
            nodes,
            descents: descents(&order),
            order,
            base: Arc::new(()),
        })
    }

    /// Minimum-ready-key order over every node, including isolates.
    /// Filtering this slice can give a different order from rebuilding
    /// just the selected nodes with their internal edges.
    pub fn order(&self) -> &[K] {
        &self.order
    }
    pub fn position(&self, node: K) -> Option<usize> {
        self.nodes.get(&node).map(|n| n.rank)
    }
    pub fn prerequisites(&self, node: K) -> Option<&BTreeSet<K>> {
        self.nodes.get(&node).map(|n| &n.incoming)
    }
    pub fn dependents(&self, node: K) -> &[K] {
        self.nodes.get(&node).map_or(&[], |n| n.outgoing.as_slice())
    }
    pub fn edges(&self) -> impl Iterator<Item = (K, K)> + '_ {
        self.nodes
            .iter()
            .flat_map(|(&node, n)| n.incoming.iter().map(move |&from| (from, node)))
    }

    fn proposal(&self) -> Plan<K> {
        Plan {
            base: self.base.clone(),
            removed: Vec::new(),
            added: Vec::new(),
            offset: 0,
            replacement: Vec::new(),
            work: Work::default(),
        }
    }

    /// For each existing node inspect only its last complete declaration.
    /// Omitted nodes keep their prerequisites, an empty declaration clears them.
    pub fn plan<I: IntoIterator<Item = K>>(
        &self,
        rows: impl IntoIterator<Item = (K, I)>,
    ) -> Result<Plan<K>, DagError<K>> {
        let mut plan = self.proposal();
        // Preserve declaration order when coalescing repeated nodes.
        let mut rows: Vec<_> = rows.into_iter().collect();
        rows.sort_by_key(|(k, _)| *k);
        let mut previous = None;
        for (node, deps) in rows.into_iter().rev() {
            if previous.replace(node) == Some(node) {
                continue;
            }
            let old = self
                .prerequisites(node)
                .ok_or(DagError::UnknownNode(node))?;
            let mut next: Vec<_> = deps.into_iter().collect();
            next.sort_unstable();
            plan.work.declarations += 1;
            plan.work.inputs += next.len();
            plan.work.compared += old.len();
            let mut prior = old.iter().copied().rev().peekable();
            let mut last = None;
            for prerequisite in next.into_iter().rev() {
                if last.replace(prerequisite) == Some(prerequisite) {
                    return Err(DagError::DuplicateEdge { node, prerequisite });
                }
                while let Some(from) = prior.next_if(|&x| x > prerequisite) {
                    plan.removed.push((from, node));
                }
                if prior.next_if_eq(&prerequisite).is_none() {
                    if !self.nodes.contains_key(&prerequisite) {
                        return Err(DagError::Missing { node, prerequisite });
                    }
                    plan.added.push((prerequisite, node));
                }
            }
            plan.removed.extend(prior.map(|p| (p, node)));
        }
        plan.removed.reverse();
        plan.added.reverse();
        self.repair(&mut plan)?;
        Ok(plan)
    }

    /// Propose exact edits, removing existing edges before adding missing
    /// edges. A removed edge added again in the same batch cancels out.
    pub fn plan_changes(
        &self,
        removed: impl IntoIterator<Item = (K, K)>,
        added: impl IntoIterator<Item = (K, K)>,
    ) -> Result<Plan<K>, DagError<K>> {
        let mut plan = self.proposal();
        plan.removed = removed.into_iter().collect();
        let key = |&(a, b): &(K, K)| (b, a);
        plan.removed.sort_unstable_by_key(key);
        plan.work.inputs = plan.removed.len();
        let mut prev = None;
        for &(prerequisite, node) in &plan.removed {
            let old = self
                .prerequisites(node)
                .ok_or(DagError::UnknownNode(node))?;
            if prev == Some((prerequisite, node)) || !old.contains(&prerequisite) {
                return Err(DagError::MissingEdge { node, prerequisite });
            }
            prev = Some((prerequisite, node));
        }
        let mut additions: Vec<_> = added.into_iter().collect();
        additions.sort_unstable_by_key(key);
        plan.work.inputs += additions.len();
        let mut retired = core::mem::take(&mut plan.removed).into_iter().peekable();
        let mut prev = None;
        for (prerequisite, node) in additions {
            let old = self
                .prerequisites(node)
                .ok_or(DagError::UnknownNode(node))?;
            if !self.nodes.contains_key(&prerequisite) {
                return Err(DagError::Missing { node, prerequisite });
            }
            if prev == Some((prerequisite, node)) {
                return Err(DagError::DuplicateEdge { node, prerequisite });
            }
            prev = Some((prerequisite, node));
            while let Some(edge) = retired.next_if(|e| key(e) < (node, prerequisite)) {
                plan.removed.push(edge);
            }
            if retired.next_if_eq(&(prerequisite, node)).is_none() {
                if old.contains(&prerequisite) {
                    return Err(DagError::DuplicateEdge { node, prerequisite });
                }
                plan.added.push((prerequisite, node));
            }
        }
        plan.removed.extend(retired);
        self.repair(&mut plan)?;
        Ok(plan)
    }

    /// Install a plan only on its original graph state, even for an empty edit.
    /// A rejection or successful empty edit preserves all current plans.
    /// Any effective change invalidates them, even if the order stays the same.
    pub fn apply(&mut self, plan: &Plan<K>) -> Result<(), DagError<K>> {
        if !Arc::ptr_eq(&self.base, &plan.base) {
            return Err(DagError::StalePlan);
        }
        if plan.is_empty() {
            return Ok(());
        }
        // Remove high targets first to avoid shifting an entire star for each deletion.
        for &(from, to) in plan.removed.iter().rev() {
            self.nodes.get_mut(&to).unwrap().incoming.remove(&from);
            let out = &mut self.nodes.get_mut(&from).unwrap().outgoing;
            out.remove(out.binary_search(&to).unwrap());
        }
        for &(from, to) in &plan.added {
            self.nodes.get_mut(&to).unwrap().incoming.insert(from);
            self.add_successor(from, to);
        }
        if let Some(range) = plan.reordered() {
            self.descents -= self.local_descents(range.clone());
            self.order[range.clone()].copy_from_slice(&plan.replacement);
            self.descents += self.local_descents(range.clone());
            self.reindex(range);
        }
        self.invalidate_plans();
        Ok(())
    }

    fn invalidate_plans(&mut self) {
        // Detach from all live plans. With no plans pinning the token,
        // a leaf edit can reuse its allocation.
        Arc::make_mut(&mut self.base);
    }

    // Count adjacent pairs touching the edit, including both boundaries.
    // An empty range covers just the pair split by insertion or joined by removal.
    fn local_descents(&self, range: Range<usize>) -> usize {
        descents(&self.order[range.start.saturating_sub(1)..(range.end + 1).min(self.order.len())])
    }

    fn add_successor(&mut self, from: K, to: K) {
        let out = &mut self.nodes.get_mut(&from).unwrap().outgoing;
        out.insert(out.partition_point(|x| *x < to), to);
    }

    fn reindex(&mut self, range: Range<usize>) {
        if self.descents == 0 && !range.is_empty() {
            // Map order and rank order coincide. Seek once, then visit only
            // the changed ranks, even when a leaf shifted a long suffix.
            let nodes = self.nodes.range_mut(self.order[range.start]..);
            for (rank, (_, node)) in range.zip(nodes) {
                node.rank = rank;
            }
        } else {
            for i in range {
                self.nodes.get_mut(&self.order[i]).unwrap().rank = i;
            }
        }
    }

    /// A new leaf cannot be referenced by existing nodes. Insert it at the
    /// first position where it is ready and smaller than the former choice.
    #[must_use]
    pub fn try_insert_leaf(&mut self, id: K, prerequisites: impl IntoIterator<Item = K>) -> bool {
        if self.nodes.contains_key(&id) {
            return false;
        }
        let mut incoming = BTreeSet::new();
        let mut ready = 0;
        for dep in prerequisites {
            let Some(pos) = self.position(dep) else {
                return false;
            };
            if !incoming.insert(dep) {
                return false;
            }
            ready = ready.max(pos + 1);
        }
        for &dep in &incoming {
            self.add_successor(dep, id);
        }
        let suffix = &self.order[ready..];
        let rank = if self.descents == 0 {
            ready + suffix.partition_point(|&x| x < id)
        } else if self
            .nodes
            .last_key_value()
            .is_some_and(|(&max, _)| max < id)
        {
            self.order.len()
        } else {
            // A non-monotone suffix can have a larger key before a smaller one.
            suffix
                .iter()
                .position(|&x| x > id)
                .map_or(self.order.len(), |i| ready + i)
        };
        self.nodes.insert(
            id,
            Node {
                incoming,
                outgoing: Vec::new(),
                rank,
            },
        );
        self.descents -= self.local_descents(rank..rank);
        self.order.insert(rank, id);
        self.descents += self.local_descents(rank..rank + 1);
        self.reindex(rank + 1..self.order.len());
        self.invalidate_plans();
        true
    }

    #[must_use]
    pub fn try_remove_leaf(&mut self, id: K) -> bool {
        if !self.nodes.get(&id).is_some_and(|n| n.outgoing.is_empty()) {
            return false;
        }
        let node = self.nodes.remove(&id).unwrap();
        for dep in node.incoming {
            let out = &mut self.nodes.get_mut(&dep).unwrap().outgoing;
            out.remove(out.binary_search(&id).unwrap());
        }
        self.descents -= self.local_descents(node.rank..node.rank + 1);
        self.order.remove(node.rank);
        self.descents += self.local_descents(node.rank..node.rank);
        self.reindex(node.rank..self.order.len());
        self.invalidate_plans();
        true
    }
}

mod repair;
