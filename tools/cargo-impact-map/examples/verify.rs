//! Check a specific binary from an empty working directory without Cargo,
//! the source checkout, or any installed commands on its search path.
#[path = "verify/diff.rs"]
mod diff;
#[path = "verify/graph.rs"]
mod graph;

use diff::Plan;
use graph::{Graph, Labels, Observed};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

struct App {
    program: PathBuf,
    work: tempfile::TempDir,
}

impl App {
    fn invoke(&self, input: &[u8], args: &[&str]) -> io::Result<(Output, io::Result<()>)> {
        let mut child = Command::new(&self.program)
            .arg("--diagnostic-format=json")
            .args(args)
            .current_dir(self.work.path())
            .env_clear()
            .env("PATH", "")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let sent = child.stdin.take().unwrap().write_all(input);
        Ok((child.wait_with_output()?, sent))
    }

    fn run(&self, input: &[u8], args: &[&str]) -> io::Result<Vec<u8>> {
        let (out, sent) = self.invoke(input, args)?;
        // Only show a bounded product code. Never print the query, stdout
        // or arbitrary diagnostics emitted by a different binary.
        if !out.status.success() {
            let diagnostic = serde_json::from_slice::<Value>(&out.stderr).ok();
            let code = diagnostic
                .as_ref()
                .and_then(|d| d["code"].as_str())
                .filter(|s| {
                    s.strip_prefix("impact.").is_some_and(|reason| {
                        !reason.is_empty()
                            && reason.len() <= 48
                            && reason.bytes().all(|c| c.is_ascii_lowercase() || c == b'_')
                    })
                })
                .unwrap_or("unrecognized diagnostic");
            let mut message = format!("cargo-impact-map failed ({}) {code}", out.status);
            if let Err(e) = sent {
                message.push_str(&format!(", input pipe also failed ({:?})", e.kind()));
            }
            return Err(io::Error::other(message));
        }
        sent?;
        if !out.stderr.is_empty() {
            return Err(io::Error::other("unexpected stderr on success"));
        }
        Ok(out.stdout)
    }

    fn check_early_rejection(&self) -> io::Result<()> {
        let (out, sent) = self.invoke(&vec![b' '; 2 * 1024 * 1024], &["diff", ""])?;
        let diagnostic = serde_json::from_slice::<Value>(&out.stderr).unwrap_or_default();
        if out.status.code() != Some(1)
            || !out.stdout.is_empty()
            || diagnostic["code"] != "impact.invalid_argument"
            || diagnostic["stage"] != "arguments"
            || diagnostic["action"] != "omit_or_name_focus"
        {
            return Err(io::Error::other("unexpected empty focus result"));
        }
        if let Err(error) = sent
            && error.kind() != io::ErrorKind::BrokenPipe
        {
            return Err(error);
        }
        Ok(())
    }
}

struct Sample {
    raw: Graph,
    snapshot: Vec<u8>,
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
    out
}

fn single(app: &App, sample: &Sample) -> io::Result<Value> {
    let graph = &sample.raw;
    let observed = Observed::read(&sample.snapshot).unwrap();
    assert_eq!(observed.mode, "snapshot");
    assert_eq!(observed.packages.len(), graph.packages.len());
    assert_eq!(
        observed.packages.values().cloned().collect::<Labels>(),
        graph.packages
    );
    assert_eq!(observed.edges, graph.edges);
    let mut kinds = BTreeMap::new();
    let mut pairs = BTreeMap::new();
    for edge in &graph.edges {
        *kinds.entry(&edge.kind).or_insert(0) += 1;
        *pairs.entry((&edge.from, &edge.to)).or_insert(0) += 1;
    }
    let mut examples = BTreeMap::new();
    for direction in ["deps", "impact"] {
        for (id, label) in &observed.packages {
            let expected = graph.reach(Labels::from([label.clone()]), direction == "impact");
            let slice = Observed::read(&app.run(&sample.snapshot, &[direction, label])?).unwrap();
            assert_eq!(slice.mode, direction);
            assert_eq!(slice.root.as_ref(), Some(id));
            assert_eq!(slice.packages.len(), expected.len());
            assert_eq!(slice.packages.into_values().collect::<Labels>(), expected);
            for (key, row) in slice.rows {
                assert_eq!(row, observed.rows[&key]);
            }
            assert!(
                slice.edges.iter().eq(graph
                    .edges
                    .iter()
                    .filter(|e| expected.contains(&e.from) && expected.contains(&e.to))),
                "{direction} {label}"
            );
            if direction == "impact" && label.starts_with("getrandom@") {
                examples.insert(label, expected);
            }
        }
    }
    let n = observed.packages.len();
    Ok(
        json!({"packages":n,"dependencies":graph.edges.len(),"kinds":kinds,
        "parallel_pairs":pairs.values().filter(|&&n|n>1).count(),
        "queries":{"deps":n,"impact":n},"getrandom_impact":examples,
        "snapshot_sha256":hex(&Sha256::digest(&sample.snapshot))}),
    )
}

fn compare(app: &App, old: &Sample, new: &Sample, all: bool) -> io::Result<(Value, Vec<u8>)> {
    let input = [old.snapshot.as_slice(), &new.snapshot].concat();
    let plan = Plan::new(&old.raw, &new.raw);
    let output = app.run(&input, &["diff"])?;
    let report: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(report, plan.report(None));
    let mut stats = json!({"report_sha256":hex(&Sha256::digest(&output)),"focus_queries":0});
    for key in ["packages", "edges", "impact"] {
        let mut counts = report[key].clone();
        for v in counts.as_object_mut().unwrap().values_mut() {
            if let Some(items) = v.as_array() {
                *v = json!(items.len());
            }
        }
        stats[key] = counts;
    }
    if all {
        let mut digest = Sha256::new();
        for pair in &plan.queries {
            let query = pair.0.as_ref().or(pair.1.as_ref()).unwrap();
            let bytes = app.run(&input, &["diff", query])?;
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap(),
                plan.report(Some(pair)),
                "{query}"
            );
            digest.update(bytes);
        }
        stats["focus_sha256"] = json!(hex(&digest.finalize()));
        stats["focus_queries"] = json!(plan.queries.len());
    }
    Ok((stats, output))
}

fn replay(app: &App, samples: &Path) -> io::Result<()> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    let evidence = base.join("evidence");
    let examples = base.join("examples");
    let expected: Value = serde_json::from_slice(&fs::read(evidence.join("checks.json"))?)?;
    app.check_early_rejection()?;
    let mut snapshots = BTreeMap::new();
    let mut queries = 0;
    for (file, stats) in expected.as_object().unwrap() {
        let input = fs::read(samples.join(file))?;
        let raw = Graph::cargo(&serde_json::from_slice(&input)?);
        let snapshot = app.run(&input, &["export"])?;
        let sample = Sample { raw, snapshot };
        assert_eq!(single(app, &sample)?, *stats, "{file}");
        queries += 2 * sample.raw.packages.len();
        if file == "cargo-deny-0.22.3.metadata.json" {
            assert_eq!(
                sample.snapshot,
                fs::read(examples.join("cargo-deny.map.json"))?
            );
            assert_eq!(
                app.run(&sample.snapshot, &["impact", "getrandom@0.4.3"])?,
                fs::read(examples.join("getrandom-impact.json"))?
            );
        }
        snapshots.insert(file, sample);
    }
    assert_eq!((snapshots.len(), queries), (13, 4446));
    println!(
        "verified {} snapshots and {queries} forward/reverse queries",
        snapshots.len()
    );
    let expected: Value = serde_json::from_slice(&fs::read(evidence.join("comparisons.json"))?)?;
    let cases = expected["comparisons"].as_object().unwrap();
    let mut focused = 0;
    for (key, stats) in cases {
        let (a, b) = key.split_once("..").unwrap();
        let get = |version: &str| &snapshots[&format!("cargo-deny-{version}.metadata.json")];
        let (old, new) = (get(a), get(b));
        let all = stats["focus_queries"] != 0;
        let (actual, output) = compare(app, old, new, all)?;
        assert_eq!(actual, *stats, "{key}");
        focused += actual["focus_queries"].as_u64().unwrap();
        let file = match key.as_str() {
            "0.20.2..0.21.0" | "0.22.1..0.22.2" | "0.22.2..0.22.3" => {
                format!("cargo-deny-{a}-to-{b}.diff.json")
            }
            "0.22.2-linux..0.22.3-linux" => "cargo-deny-0.22.2-to-0.22.3.linux.diff.json".into(),
            _ => continue,
        };
        assert_eq!(output, fs::read(evidence.join(file))?);
        if key == "0.22.1..0.22.2" {
            let pair = [old.snapshot.as_slice(), &new.snapshot].concat();
            assert_eq!(
                app.run(&pair, &["diff", "tame-index"])?,
                fs::read(evidence.join("tame-index.diff.json"))?
            );
        }
    }
    assert_eq!((cases.len(), focused), (28, 1810));
    assert_eq!(expected["all_changes"], cases.len());
    assert_eq!(expected["focused"], focused);
    println!(
        "verified {} whole reports and {focused} focused reports",
        cases.len()
    );
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [flag] if flag == "--read" => {
            let mut input = Vec::new();
            io::stdin()
                .lock()
                .take(64 * 1024 * 1024 + 1)
                .read_to_end(&mut input)?;
            if input.len() > 64 * 1024 * 1024 {
                return Err(io::Error::other("input exceeds 64 MiB"));
            }
            println!(
                "{}",
                Observed::read(&input).map_err(io::Error::other)?.summary()
            );
            Ok(())
        }
        [bin] | [bin, _] if !bin.to_string_lossy().starts_with('-') => {
            let samples = args
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("examples"));
            let app = App {
                program: fs::canonicalize(bin)?,
                work: tempfile::tempdir()?,
            };
            replay(&app, &samples)
        }
        _ => Err(io::Error::other(
            "usage: verify --read | BINARY [METADATA_DIRECTORY]",
        )),
    }
}
