//! Optional interoperability check with the separately installed
//! cargo-impact-map. Both programs consume the same Cargo resolution.
use meros_proto::{Delivery, Kind, Profile, Record, read_object};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: usize = 8 * 1024 * 1024;
const ROLES: &[(&str, &str)] = &[
    ("from", "package"),
    ("to", "package"),
    ("alias", "alias"),
    ("target", "target"),
];

#[derive(Deserialize)]
struct Resolution {
    packages: Vec<Package>,
    resolve: Graph,
}
#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
}
#[derive(Deserialize)]
struct Graph {
    nodes: Vec<Node>,
}
#[derive(Deserialize)]
struct Node {
    id: String,
    dependencies: Vec<String>,
}

fn invoke(args: &[&str], bytes: &[u8]) -> Result<Vec<u8>> {
    let bin = std::env::var_os("CARGO_IMPACT_MAP_BIN").unwrap_or_else(|| "cargo-impact-map".into());
    let mut child = Command::new(&bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run {bin:?} (set CARGO_IMPACT_MAP_BIN or PATH): {e}"))?;
    let sent = child.stdin.take().unwrap().write_all(bytes);
    let output = child.wait_with_output()?;
    sent?;
    if !output.status.success() {
        return Err(format!("cargo-impact-map {args:?} failed").into());
    }
    Ok(output.stdout)
}

fn verify(
    graph: &[u8],
    contract: &'static str,
    root: &str,
    expected: &BTreeSet<String>,
) -> Result<()> {
    let profile = Profile {
        contract,
        max_records: 100_001,
        kinds: &[
            ("package", Kind::Named),
            ("alias", Kind::Named),
            ("target", Kind::Named),
            ("normal", Kind::Relation(ROLES)),
            ("dev", Kind::Relation(ROLES)),
            ("build", Kind::Relation(ROLES)),
            ("selection", Kind::Relation(&[("root", "package")])),
        ],
    };
    let data: Delivery = read_object(graph, LIMIT)?;
    let view = data.check(&profile).map_err(|e| e.to_string())?;
    let mut roots = Vec::new();
    let mut packages = BTreeSet::new();
    for r in view.records() {
        if let Record::Named { kind, name, .. } = r
            && kind == "package"
            && !packages.insert(name.clone())
        {
            return Err("this workspace requires unambiguous package names and versions".into());
        }
        if let Some(id) = r.role("root")
            && let Some(Record::Named { name, .. }) = view.get(id)
        {
            roots.push(name.as_str());
        }
    }
    if roots != [root] || packages != *expected {
        return Err(format!("unexpected {contract} root or package closure").into());
    }
    println!("{contract} root={root} packages={}", packages.len());
    Ok(())
}

#[path = "impact/diff.rs"]
mod diff;
fn main() -> Result<()> {
    match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => (),
        [flag] if flag == "--diff" => return diff::check(),
        _ => return Err("usage: impact [--diff]".into()),
    }

    let output = Command::new("cargo")
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--manifest-path",
            "tools/meros-audit/Cargo.toml",
        ])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into());
    }
    let resolution: Resolution = serde_json::from_slice(&output.stdout)?;
    let snapshot = invoke(&["export"], &output.stdout)?;
    for (mode, contract) in [
        ("deps", "cargo-impact-map/deps/1"),
        ("impact", "cargo-impact-map/impact/1"),
    ] {
        let root = resolution
            .packages
            .iter()
            .find(|p| p.name == "meros-graph")
            .ok_or("missing graph dependency")?;
        let expected = closure(&resolution, root, mode)?;
        let label = &format!("{}@{}", root.name, root.version);
        verify(
            &invoke(&[mode, label], &snapshot)?,
            contract,
            label,
            &expected,
        )?;
    }
    Ok(())
}

fn closure(resolution: &Resolution, root: &Package, mode: &str) -> Result<BTreeSet<String>> {
    let names: BTreeMap<_, _> = resolution
        .packages
        .iter()
        .map(|p| (&p.id, format!("{}@{}", p.name, p.version)))
        .collect();
    let mut reachable = BTreeSet::from([&root.id]);
    // Fixed point over Cargo's own package IDs, independent of the
    // exported local IDs and the consumer's traversal.
    loop {
        let previous = reachable.len();
        for node in &resolution.resolve.nodes {
            for dependency in &node.dependencies {
                let (from, to) = if mode == "deps" {
                    (&node.id, dependency)
                } else {
                    (dependency, &node.id)
                };
                if reachable.contains(from) {
                    reachable.insert(to);
                }
            }
        }
        if previous == reachable.len() {
            break;
        }
    }
    reachable
        .iter()
        .map(|id| {
            names
                .get(id)
                .cloned()
                .ok_or_else(|| "unresolved dependency".into())
        })
        .collect()
}
