//! Optional interoperability check with the separately installed
//! cargo-impact-map. Both programs consume the same Cargo resolution.
use meros_proto::{Delivery, Kind, Profile, Record, read_object};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    io::{self, Write},
    process::{Command, ExitStatus, Output, Stdio},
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

/// Never echo arguments, working paths or arbitrary child stderr.
#[derive(Deserialize)]
struct Diagnostic {
    code: String,
    stage: String,
    record_index: Option<usize>,
    side: Option<String>,
}

struct Rejected {
    status: ExitStatus,
    diagnostic: Option<Diagnostic>,
    write_warning: Option<io::Error>,
}

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cargo-impact-map failed ({})", self.status)?;
        if let Some(d) = &self.diagnostic {
            write!(f, " {} at {}", d.code, d.stage)?;
            if let Some(side @ ("old" | "new")) = d.side.as_deref() {
                write!(f, " side={side}")?;
            }
            if let Some(index) = d.record_index {
                write!(f, " record_index={index}")?;
            }
        }
        if let Some(warning) = &self.write_warning {
            write!(f, ", input pipe also failed ({:?})", warning.kind())?;
        }
        Ok(())
    }
}

impl fmt::Debug for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for Rejected {}

fn response(output: Output, sent: io::Result<()>) -> Result<Vec<u8>> {
    if !output.status.success() {
        let token = |s: &str| {
            !s.is_empty() && s.len() <= 48 && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        };
        let diagnostic = read_object::<Diagnostic>(&output.stderr[..], 4096)
            .ok()
            .filter(|d| d.code.strip_prefix("impact.").is_some_and(token) && token(&d.stage));
        return Err(Box::new(Rejected {
            status: output.status,
            diagnostic,
            write_warning: sent.err(),
        }));
    }
    sent?;
    Ok(output.stdout)
}

fn invoke(args: &[&str], bytes: &[u8]) -> Result<Vec<u8>> {
    let bin = std::env::var_os("CARGO_IMPACT_MAP_BIN").unwrap_or_else(|| "cargo-impact-map".into());
    let mut child = Command::new(bin)
        .arg("--diagnostic-format=json")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let sent = child.stdin.take().unwrap().write_all(bytes);
    response(child.wait_with_output()?, sent)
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
    let view = data.check(&profile)?;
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
fn main() -> std::process::ExitCode {
    if let Err(error) = run() {
        eprintln!("impact: {error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

fn run() -> Result<()> {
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
        return Err(format!("Cargo metadata failed ({})", output.status).into());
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn rejection_precedes_broken_pipe_and_success_requires_complete_input() {
        let output = |code, text: &[u8]| Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: vec![42],
            stderr: text.to_vec(),
        };
        let broken = || Err(io::ErrorKind::BrokenPipe.into());
        let err = response(
            output(
                2,
                br#"{"code":"impact.invalid_argument","stage":"arguments","side":"old","extra":"private/path"}"#,
            ),
            broken(),
        )
        .unwrap_err();
        let failure = err.downcast_ref::<Rejected>().unwrap();
        assert_eq!(failure.status.code(), Some(2));
        assert_eq!(
            failure.diagnostic.as_ref().unwrap().side.as_deref(),
            Some("old")
        );
        assert_eq!(
            failure.diagnostic.as_ref().unwrap().code,
            "impact.invalid_argument"
        );
        assert_eq!(
            failure.write_warning.as_ref().unwrap().kind(),
            io::ErrorKind::BrokenPipe
        );
        for rejection in [
            err,
            response(output(1, b"private/path"), Ok(())).unwrap_err(),
        ] {
            assert!(!format!("{rejection:?}").contains("private/path"));
        }
        assert_eq!(
            response(output(0, b""), broken())
                .unwrap_err()
                .downcast_ref::<io::Error>()
                .unwrap()
                .kind(),
            io::ErrorKind::BrokenPipe
        );
    }
}
