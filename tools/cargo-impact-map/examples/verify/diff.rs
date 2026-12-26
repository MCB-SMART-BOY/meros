//! A small reference algorithm for the archived samples. Erase occurrences
//! from two lists, then compare the remaining rows by endpoint.
use super::graph::{Edge, Graph, Labels};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Matches = BTreeMap<String, String>;
type Focus = (Option<String>, Option<String>);

pub struct Plan<'a> {
    old: &'a Graph,
    new: &'a Graph,
    links: Matches,
    base: Value,
    pub queries: Vec<Focus>,
}

fn endpoints(e: &Edge, links: &Matches) -> Option<(String, String)> {
    Some((links.get(&e.from)?.clone(), links.get(&e.to)?.clone()))
}

fn differences(old: &Graph, new: &Graph, links: &Matches, seeds: &mut [Labels; 2]) -> Value {
    let mut added = new.edges.clone();
    let mut left = vec![];
    for row in &old.edges {
        if let Some((from, to)) = endpoints(row, links)
            && let Ok(index) = added.binary_search(&Edge {
                from,
                to,
                ..row.clone()
            })
        {
            added.remove(index);
        } else {
            left.push(row);
        }
    }
    let unchanged = old.edges.len() - left.len();
    seeds[0].extend(left.iter().map(|r| r.from.clone()));
    seeds[1].extend(added.iter().map(|r| r.from.clone()));
    let mut changed = vec![];
    let mut removed = vec![];
    for row in &left {
        if let Some(pair) = endpoints(row, links)
            && left
                .iter()
                .filter(|r| r.from == row.from && r.to == row.to)
                .count()
                == 1
        {
            let candidates: Vec<_> = added
                .iter()
                .enumerate()
                .filter(|(_, r)| r.from == pair.0 && r.to == pair.1)
                .map(|(i, _)| i)
                .collect();
            if let [i] = candidates.as_slice() {
                changed.push(json!({"old":row,"new":added.remove(*i)}));
                continue;
            }
        }
        removed.push(row);
    }
    json!({"unchanged":unchanged,"changed":changed,"removed":removed,"added":added})
}

impl<'a> Plan<'a> {
    pub fn new(old: &'a Graph, new: &'a Graph) -> Self {
        let mut links: Matches = old
            .packages
            .intersection(&new.packages)
            .map(|p| (p.clone(), p.clone()))
            .collect();
        let unchanged = links.len();
        let mut removed: Labels = old.packages.difference(&new.packages).cloned().collect();
        let mut added: Labels = new.packages.difference(&old.packages).cloned().collect();
        let mut seeds = [removed.clone(), added.clone()];
        let names: BTreeSet<_> = removed
            .iter()
            .chain(&added)
            .map(|p| p.split_once('@').unwrap().0.to_owned())
            .collect();
        let mut ambiguous = vec![];
        for name in names {
            let prefix = format!("{name}@");
            let candidates = |set: &Labels| {
                set.iter()
                    .filter(|s| s.starts_with(&prefix))
                    .cloned()
                    .collect::<Vec<_>>()
            };
            match (
                candidates(&removed).as_slice(),
                candidates(&added).as_slice(),
            ) {
                ([], _) | (_, []) => (),
                ([a], [b]) => {
                    removed.remove(a);
                    added.remove(b);
                    links.insert(a.clone(), b.clone());
                }
                _ => ambiguous.push(name),
            }
        }
        let versions: Vec<_> = links
            .iter()
            .filter(|(a, b)| a != b)
            .map(|(a, b)| json!({"old":a,"new":b}))
            .collect();
        let packages = json!({"unchanged":unchanged,"versions":versions,
            "removed":removed,"added":added,"ambiguous":ambiguous});
        let queries = links
            .iter()
            .map(|(a, b)| (Some(a.clone()), Some(b.clone())))
            .chain(removed.into_iter().map(|a| (Some(a), None)))
            .chain(added.into_iter().map(|b| (None, Some(b))))
            .collect();
        let edges = differences(old, new, &links, &mut seeds);
        let base = json!({"contract":"cargo-impact-map/diff/1","packages":packages,"edges":edges,
            "focus":null,"impact":impact(old,new,&links,seeds)});
        Self {
            old,
            new,
            links,
            base,
            queries,
        }
    }

    pub fn report(&self, focus: Option<&Focus>) -> Value {
        let mut report = self.base.clone();
        if let Some((a, b)) = focus {
            report["focus"] = json!({"old":a,"new":b});
            report["impact"] = impact(
                self.old,
                self.new,
                &self.links,
                [a.iter().cloned().collect(), b.iter().cloned().collect()],
            );
        }
        report
    }
}

fn impact(old: &Graph, new: &Graph, links: &Matches, [a, b]: [Labels; 2]) -> Value {
    let before = old.reach(a, true);
    let after = new.reach(b, true);
    let retained: Vec<_> = links
        .iter()
        .filter(|(a, b)| before.contains(*a) && after.contains(*b))
        .map(|(a, b)| json!({"old":a,"new":b}))
        .collect();
    json!({"old":before,"new":after,"retained":retained})
}
