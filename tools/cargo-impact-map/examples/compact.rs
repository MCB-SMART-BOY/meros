//! Reproduce the public fixtures from Cargo metadata. Only the fields below
//! can leave the collector. The application itself accepts other sources too.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::{self, Read, Write},
    path::Path,
    process::{Command, Stdio},
};

const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";
const LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Deserialize, Serialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Resolve,
    version: u32,
}

#[derive(Deserialize, Serialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    #[serde(skip_serializing, deserialize_with = "Deserialize::deserialize")]
    source: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct Resolve {
    nodes: Vec<Node>,
    #[serde(skip_serializing)]
    root: String,
}

#[derive(Deserialize, Serialize)]
struct Node {
    dependencies: Vec<String>,
    deps: Vec<Dep>,
    id: String,
}

#[derive(Deserialize, Serialize)]
struct Dep {
    dep_kinds: Vec<Usage>,
    name: String,
    pkg: String,
}

#[derive(Deserialize, Serialize)]
struct Usage {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    kind: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    target: Option<String>,
}

fn compact(input: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if input.len() as u64 > LIMIT {
        return Err("input exceeds 64 MiB".into());
    }
    let mut data: Metadata = serde_json::from_slice(input).map_err(|error| {
        format!(
            "invalid Cargo metadata at line {} column {}",
            error.line(),
            error.column()
        )
    })?;
    let root = &data.resolve.root;
    if data.version != 1 || !data.packages.iter().any(|p| &p.id == root) {
        return Err("expected Cargo metadata v1 with a root package".into());
    }
    data.packages
        .sort_by(|a, b| (&a.name, &a.version, &a.id).cmp(&(&b.name, &b.version, &b.id)));
    let mut ids = BTreeMap::new();
    for (i, p) in data.packages.iter_mut().enumerate() {
        if p.source.as_deref() != (&p.id != root).then_some(REGISTRY) {
            return Err("expected one local root with only crates.io dependencies".into());
        }
        let old = std::mem::replace(&mut p.id, i.to_string());
        if old.is_empty() || ids.insert(old, i).is_some() {
            return Err("empty or duplicate package ID".into());
        }
    }
    let local = |id: &str| ids.get(id).copied().ok_or("unresolved package ID");
    let mut nodes = BTreeMap::new();
    for mut n in data.resolve.nodes {
        let id = local(&n.id)?;
        n.id = id.to_string();
        for dep in &mut n.dependencies {
            *dep = local(dep)?.to_string();
        }
        n.dependencies.sort();
        for dep in &mut n.deps {
            dep.pkg = local(&dep.pkg)?.to_string();
            if dep.dep_kinds.is_empty() {
                return Err("missing dependency kind".into());
            }
            dep.dep_kinds
                .sort_by_cached_key(|u| serde_json::to_string(u).unwrap());
        }
        // Wave10/11 sort dependency rows by their JSON-encoded local ID
        // (lexical), alias and usages, but sort nodes by integer ID.
        n.deps.sort_by_cached_key(|d| {
            serde_json::to_string(&(&d.pkg, &d.name, &d.dep_kinds)).unwrap()
        });
        if n.deps.iter().map(|d| &d.pkg).collect::<BTreeSet<_>>()
            != n.dependencies.iter().collect::<BTreeSet<_>>()
            || nodes.insert(id, n).is_some()
        {
            return Err("inconsistent dependencies or duplicate node".into());
        }
    }
    if nodes.len() != ids.len() {
        return Err("missing resolve node".into());
    }
    data.resolve.nodes = nodes.into_values().collect();
    let mut bytes = serde_json::to_vec(&data)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn check(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    let files: BTreeMap<String, serde::de::IgnoredAny> =
        serde_json::from_slice(&fs::read(base.join("evidence/checks.json"))?)?;
    if files.len() != 13 {
        return Err("expected 13 archived resolutions".into());
    }
    for file in files.keys() {
        let scope = file
            .strip_suffix(".metadata.json")
            .ok_or("invalid sample name")?;
        let mut cmd = Command::new("cargo");
        cmd.args(["metadata", "--locked", "--format-version", "1"]);
        let project = if let Some(project) = scope.strip_suffix("-linux") {
            cmd.args(["--filter-platform", "aarch64-unknown-linux-gnu"]);
            project
        } else {
            scope
        };
        let out = cmd
            .arg("--manifest-path")
            .arg(dir.join(project).join("Cargo.toml"))
            .stderr(Stdio::null())
            .output()?;
        if !out.status.success() {
            return Err(format!("cargo metadata failed for {file} ({})", out.status).into());
        }
        if compact(&out.stdout)? != fs::read(base.join("examples").join(file))? {
            return Err(format!("failed to reproduce {file}").into());
        }
        println!("verified {file}");
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    match env::args_os().skip(1).collect::<Vec<_>>().as_slice() {
        [] => (),
        [op, dir] if op == "--check" => return check(Path::new(dir)),
        _ => return Err("usage: compact [--check EXTRACTED_CRATES_DIR]".into()),
    }
    let mut input = Vec::new();
    io::stdin().lock().take(LIMIT + 1).read_to_end(&mut input)?;
    io::stdout().lock().write_all(&compact(&input)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn malformed_metadata_does_not_echo_the_source_id() {
        let error = compact(br#"{"version":"path+file:///private/project"}"#).unwrap_err();
        assert!(!error.to_string().contains("private"));
    }

    #[test]
    fn only_one_local_root_and_known_sources_may_be_redacted() {
        let data = json!({
            "version":1,
            "packages":[
                {"id":"local","name":"z","version":"1","source":null,"authors":["omit"]},
                {"id":"external","name":"a","version":"2","source":REGISTRY}
            ],
            "resolve":{"root":"local","nodes":[
                {"id":"local","dependencies":["external"],"deps":[
                    {"pkg":"external","name":"a","dep_kinds":[{"kind":null,"target":null}]}
                ]},
                {"id":"external","dependencies":[],"deps":[]}
            ]}
        });
        let run = |v: &Value| compact(&serde_json::to_vec(v).unwrap());
        let compacted = String::from_utf8(run(&data).unwrap()).unwrap();
        for private in ["omit", "local", "external", REGISTRY] {
            assert!(!compacted.contains(private));
        }
        let parsed: Value = serde_json::from_str(&compacted).unwrap();
        assert_eq!(parsed["resolve"]["nodes"][1]["deps"][0]["pkg"], "0");
        for (field, bad) in [
            ("/resolve/root", json!("missing")),
            ("/packages/0/source", json!(REGISTRY)),
            ("/packages/1/source", Value::Null),
            ("/packages/1/source", json!("git+other")),
            ("/resolve/nodes/0/deps/0/pkg", json!("unknown")),
            ("/resolve/nodes/0/dependencies", json!([])),
        ] {
            let mut invalid = data.clone();
            *invalid.pointer_mut(field).unwrap() = bad;
            assert!(run(&invalid).is_err(), "{field}");
        }
        let mut missing = data;
        missing["packages"][0]
            .as_object_mut()
            .unwrap()
            .remove("source");
        assert!(run(&missing).is_err());
    }
}
