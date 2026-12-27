//! Compare the *observed* packages and relation instances in two snapshots.
//! The sender must establish common package sources and comparable scopes.
//! Local record IDs never leave the view in which they were resolved.
use crate::{Error, MAX_BYTES, Result, SNAPSHOT, error::Side, named, validate};
use meros_graph::{Delivery, View};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
};

type Names<'a> = BTreeSet<&'a str>;
type Matches<'a> = BTreeMap<&'a str, &'a str>;

#[derive(Clone, Copy, Serialize, Ord, PartialOrd, Eq, PartialEq)]
struct Pair<T> {
    old: T,
    new: T,
}

#[derive(Clone, Copy, Serialize, Ord, PartialOrd, Eq, PartialEq)]
struct Edge<'a> {
    from: &'a str,
    to: &'a str,
    kind: &'a str,
    alias: &'a str,
    target: &'a str,
}

struct Graph<'a> {
    packages: Names<'a>,
    edges: Vec<Edge<'a>>,
}

impl<'a> Graph<'a> {
    fn read(view: &'a View<'a>) -> Result<Self> {
        let mut packages = Names::new();
        let mut edges = vec![];
        for row in view.records() {
            if row.kind() == "package" && !packages.insert(named(row)) {
                return Err(Error::DuplicateLabel(row.id().into()));
            }
            if row.role("from").is_some() {
                let field = |role| named(view.get(row.role(role).unwrap()).unwrap());
                edges.push(Edge {
                    from: field("from"),
                    to: field("to"),
                    kind: row.kind(),
                    alias: field("alias"),
                    target: field("target"),
                });
            }
        }
        Ok(Self { packages, edges })
    }

    fn callers(&self, mut seeds: Vec<&'a str>) -> Names<'a> {
        let mut reverse = BTreeMap::<_, Vec<_>>::new();
        for edge in &self.edges {
            reverse.entry(edge.to).or_default().push(edge.from);
        }
        let mut found = Names::new();
        while let Some(label) = seeds.pop() {
            if found.insert(label)
                && let Some(next) = reverse.get(label)
            {
                seeds.extend(next);
            }
        }
        found
    }
}

#[derive(Default, Serialize)]
struct Packages<'a> {
    added: Vec<&'a str>,
    removed: Vec<&'a str>,
    versions: Vec<Pair<&'a str>>,
    ambiguous: Names<'a>,
    unchanged: usize,
}

fn package(label: &str) -> &str {
    label.split_once('@').unwrap().0
}

fn align<'a>(old: &Names<'a>, new: &Names<'a>) -> (Packages<'a>, Matches<'a>) {
    let mut matched: Matches = old.intersection(new).map(|&p| (p, p)).collect();
    let mut result = Packages {
        unchanged: matched.len(),
        ..Packages::default()
    };
    let mut groups = BTreeMap::<_, (Vec<_>, Vec<_>)>::new();
    for &p in old.difference(new) {
        groups.entry(package(p)).or_default().0.push(p);
    }
    for &p in new.difference(old) {
        groups.entry(package(p)).or_default().1.push(p);
    }
    for (name, (left, right)) in groups {
        if let ([before], [after]) = (left.as_slice(), right.as_slice()) {
            matched.insert(before, after);
            result.versions.push(Pair {
                old: before,
                new: after,
            });
        } else {
            if !left.is_empty() && !right.is_empty() {
                result.ambiguous.insert(name);
            }
            result.removed.extend(left);
            result.added.extend(right);
        }
    }
    result.versions.sort_unstable();
    result.removed.sort_unstable();
    result.added.sort_unstable();
    (result, matched)
}

#[derive(Default, Serialize)]
struct Edges<'a> {
    added: Vec<Edge<'a>>,
    removed: Vec<Edge<'a>>,
    changed: Vec<Pair<Edge<'a>>>,
    unchanged: usize,
}

/// Subtract occurrences, not just endpoint pairs. On aligned endpoints a
/// single unmatched occurrence per side admits one attribute comparison.
/// Other residuals stay explicit additions/removals, never a positional zip.
fn instances<'a>(old: &Graph<'a>, new: &Graph<'a>, matched: &Matches<'a>) -> Edges<'a> {
    let mut result = Edges::default();
    let mut left = BTreeMap::<_, Vec<_>>::new();
    let mut right = BTreeMap::<_, Vec<_>>::new();
    let mut counts = BTreeMap::<Edge, usize>::new();
    for &edge in &new.edges {
        *counts.entry(edge).or_default() += 1;
    }
    for &edge in &old.edges {
        let (Some(&from), Some(&to)) = (matched.get(edge.from), matched.get(edge.to)) else {
            result.removed.push(edge);
            continue;
        };
        if let Some(n) = counts.get_mut(&Edge { from, to, ..edge })
            && *n > 0
        {
            *n -= 1;
            result.unchanged += 1;
        } else {
            left.entry((from, to)).or_default().push(edge);
        }
    }
    for (edge, n) in counts {
        if n != 0 {
            right
                .entry((edge.from, edge.to))
                .or_default()
                .extend(std::iter::repeat_n(edge, n));
        }
    }
    for (endpoints, residual) in left {
        if residual.len() == 1
            && let Some([other]) = right.get(&endpoints).map(Vec::as_slice)
        {
            result.changed.push(Pair {
                old: residual[0],
                new: *other,
            });
            right.remove(&endpoints);
        } else {
            result.removed.extend(residual);
        }
    }
    result.added.extend(right.into_values().flatten());
    result.added.sort_unstable();
    result.removed.sort_unstable();
    result.changed.sort_unstable();
    result
}

type Focus<'a> = Pair<Option<&'a str>>;

fn resolve<'a>(
    query: &str,
    matched: &Matches<'a>,
    packages: &Packages<'a>,
) -> Result<Option<Focus<'a>>> {
    if query.is_empty() {
        return Ok(None);
    }
    let mut candidates = matched
        .iter()
        .map(|(&a, &b)| (Some(a), Some(b)))
        .chain(packages.removed.iter().map(|&a| (Some(a), None)))
        .chain(packages.added.iter().map(|&b| (None, Some(b))))
        .filter(|&(old, new)| {
            [old, new]
                .into_iter()
                .flatten()
                .any(|p| p == query || package(p) == query)
        });
    let (old, new) = candidates.next().ok_or(Error::PackageNotFound)?;
    if candidates.next().is_some() {
        return Err(Error::AmbiguousFocus);
    }
    Ok(Some(Pair { old, new }))
}

#[derive(Serialize)]
struct Impact<'a> {
    old: Names<'a>,
    new: Names<'a>,
    retained: Vec<Pair<&'a str>>,
}

#[derive(Serialize)]
struct Report<'a> {
    contract: &'static str,
    focus: Option<Focus<'a>>,
    packages: Packages<'a>,
    edges: Edges<'a>,
    impact: Impact<'a>,
}

// Avoid expanding frequently referenced labels without bound in JSON.
// Preserve the all-or-nothing stdout contract on excessive output.
struct Buffer(Vec<u8>);
impl Write for Buffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len() + bytes.len() >= MAX_BYTES as usize {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// Preserve the two header checks before traversing either full snapshot.
// Only a valid projection warrants advice to obtain the original snapshot.
fn check_snapshot_contract(data: &Delivery) -> Result<()> {
    if data.contract != SNAPSHOT.contract {
        validate(data)?;
        return Err(Error::SnapshotRequired);
    }
    Ok(())
}

pub fn compare(bytes: &[u8], query: &str) -> Result<Vec<u8>> {
    // Preserve raw keys for the graph decoder on both sides.
    let mut values =
        serde_json::Deserializer::from_slice(bytes).into_iter::<serde::de::IgnoredAny>();
    let old_input = |error| Error::Snapshot(Side::Old, Box::new(error));
    let new_input = |error| Error::Snapshot(Side::New, Box::new(error));
    if let Some(value) = values.next() {
        value.map_err(|e| old_input(Error::Decode(e)))?;
    }
    let (a, b) = bytes.split_at(values.byte_offset());
    if a.len() > MAX_BYTES as usize {
        return Err(old_input(Error::InputLimit));
    }
    if b.trim_ascii_start().len() > MAX_BYTES as usize {
        return Err(new_input(Error::InputLimit));
    }
    let a: Delivery = serde_json::from_slice(a).map_err(|e| old_input(Error::Decode(e)))?;
    let b: Delivery = serde_json::from_slice(b).map_err(|e| new_input(Error::Decode(e)))?;
    check_snapshot_contract(&a).map_err(old_input)?;
    check_snapshot_contract(&b).map_err(new_input)?;
    let old_view = validate(&a).map_err(old_input)?;
    let old = Graph::read(&old_view).map_err(old_input)?;
    let new_view = validate(&b).map_err(new_input)?;
    let new = Graph::read(&new_view).map_err(new_input)?;
    let (packages, matched) = align(&old.packages, &new.packages);
    let edges = instances(&old, &new, &matched);
    let focus = resolve(query, &matched, &packages)?;
    let (before, after) = if let Some(focus) = focus {
        (
            focus.old.into_iter().collect(),
            focus.new.into_iter().collect(),
        )
    } else {
        let mut before = packages.removed.clone();
        let mut after = packages.added.clone();
        for pair in &packages.versions {
            before.push(pair.old);
            after.push(pair.new);
        }
        for pair in &edges.changed {
            before.push(pair.old.from);
            after.push(pair.new.from);
        }
        before.extend(edges.removed.iter().map(|e| e.from));
        after.extend(edges.added.iter().map(|e| e.from));
        (before, after)
    };
    let old = old.callers(before);
    let new = new.callers(after);
    let retained = matched
        .iter()
        .filter_map(|(&a, &b)| {
            (old.contains(a) && new.contains(b)).then_some(Pair { old: a, new: b })
        })
        .collect();
    let mut output = Buffer(vec![]);
    serde_json::to_writer(
        &mut output,
        &Report {
            contract: "cargo-impact-map/diff/1",
            focus,
            packages,
            edges,
            impact: Impact { old, new, retained },
        },
    )
    .map_err(Error::Encode)?;
    Ok(output.0)
}
