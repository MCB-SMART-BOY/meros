//! Four policies over identical, already validated direct graphs.
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use projection_prototype::WorkUnitGraph;

type Rows = BTreeMap<String, Vec<String>>;

#[derive(Clone, Copy, Debug)]
pub enum Policy {
    Demand,
    Hot,
    Full,
    Incremental,
}

pub struct View {
    policy: Policy,
    rows: Rows,
    recent: VecDeque<String>,
    pub hits: usize,
}

fn row(graph: &WorkUnitGraph, rows: &Rows, source: &str) -> Vec<String> {
    let mut targets = BTreeSet::new();
    for parent in &graph.dependencies[source] {
        targets.insert(parent);
        targets.extend(&rows[parent]);
    }
    targets.into_iter().cloned().collect()
}

impl View {
    pub fn new(policy: Policy, graph: &WorkUnitGraph) -> Self {
        let mut rows = Rows::new();
        if matches!(policy, Policy::Full | Policy::Incremental) {
            for source in &graph.order {
                rows.insert(source.clone(), row(graph, &rows, source));
            }
        }
        Self {
            policy,
            rows,
            recent: VecDeque::new(),
            hits: 0,
        }
    }

    pub fn update(&mut self, graph: &WorkUnitGraph, changed: &[String]) -> usize {
        if changed.is_empty() {
            return 0;
        }
        match self.policy {
            Policy::Demand => 0,
            Policy::Hot => {
                // A changed direct row can affect only itself and sources that
                // reached it before the edit, including via a deleted edge.
                self.rows.retain(|id, row| {
                    !changed
                        .iter()
                        .any(|s| id == s || row.binary_search(s).is_ok())
                });
                self.recent.retain(|id| self.rows.contains_key(id));
                0
            }
            Policy::Full => {
                let hits = self.hits;
                *self = Self::new(self.policy, graph);
                self.hits = hits;
                graph.order.len()
            }
            Policy::Incremental => {
                // All surviving sources losing an edge to a deleted node
                // are themselves changed. Process parents before dependents.
                let mut dirty = BTreeSet::new();
                for id in changed {
                    if graph.dependencies.contains_key(id) {
                        dirty.insert(id);
                    } else {
                        self.rows.remove(id);
                    }
                }
                let mut rebuilt = 0;
                for source in &graph.order {
                    if dirty.contains(source) {
                        rebuilt += 1;
                        let next = row(graph, &self.rows, source);
                        if self.rows.get(source) != Some(&next) {
                            self.rows.insert(source.clone(), next);
                            dirty.extend(&graph.dependents[source]);
                        }
                    }
                }
                rebuilt
            }
        }
    }

    pub fn query(&mut self, graph: &WorkUnitGraph, source: &str) -> Vec<String> {
        match self.policy {
            Policy::Demand => graph.transitive_dependencies(source).unwrap(),
            Policy::Hot => {
                if let Some(pos) = self.recent.iter().position(|s| s == source) {
                    self.hits += 1;
                    let key = self.recent.remove(pos).unwrap();
                    self.recent.push_back(key);
                    self.rows[source].clone()
                } else {
                    if self.recent.len() == 16 {
                        self.rows.remove(&self.recent.pop_front().unwrap());
                    }
                    let result = graph.transitive_dependencies(source).unwrap();
                    self.recent.push_back(source.to_owned());
                    self.rows.insert(source.to_owned(), result.clone());
                    result
                }
            }
            Policy::Full | Policy::Incremental => {
                self.hits += 1;
                self.rows[source].clone()
            }
        }
    }

    pub fn verify(&self, graph: &WorkUnitGraph) {
        if matches!(self.policy, Policy::Full | Policy::Incremental) {
            assert_eq!(self.rows.len(), graph.order.len());
        }
        for (source, row) in &self.rows {
            assert_eq!(*row, graph.transitive_dependencies(source).unwrap());
        }
    }

    pub fn storage(&self) -> [usize; 3] {
        let pairs = self.rows.values().map(Vec::len).sum();
        // A comparable compact encoding of retained rows and LRU keys.
        let bytes = if self.rows.is_empty() {
            0
        } else {
            serde_json::to_vec(&(&self.rows, &self.recent))
                .unwrap()
                .len()
        };
        [self.rows.len(), pairs, bytes]
    }
}
