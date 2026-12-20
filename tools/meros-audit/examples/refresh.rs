//! Rebuild evidence in a private checkout. Compare the offline reader's
//! requested subset with an independent full execution for each change.
use meros_audit::Result;
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use walkdir::WalkDir;

const SNAPSHOT: &str = "specs/snapshot-semantics.md";
const CSR: &str = "crates/implementations/meros-codec-csr/src/lib.rs";
const TRANSITIVE: &str = "crates/implementations/meros-derivation-transitive/src/lib.rs";

fn checkout(repo: &Path, dest: &Path) -> Result<()> {
    let target = env::var_os("CARGO_TARGET_DIR").and_then(|d| repo.join(d).canonicalize().ok());
    let state = repo.join(".agents/state");
    for entry in WalkDir::new(repo).into_iter().filter_entry(|e| {
        e.path() != state
            && Some(e.path()) != target.as_deref()
            && !matches!(e.file_name().to_str(), Some(".git" | "target"))
    }) {
        let entry = entry?;
        let path = entry.path();
        let dst = dest.join(path.strip_prefix(repo)?);
        if entry.file_type().is_dir() {
            fs::create_dir(&dst)?;
        } else if entry.file_type().is_file() {
            fs::copy(path, dst)?;
        } else {
            return Err(format!("unsupported source entry {}", path.display()).into());
        }
    }
    Ok(())
}

fn execute(cmd: &mut Command) -> Result<Vec<u8>> {
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(format!(
            "{cmd:?} failed ({})\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    Ok(out.stdout)
}

struct Lab {
    source: PathBuf,
    target: PathBuf,
    offline: PathBuf,
    out: PathBuf,
}

impl Lab {
    fn tool(&self, name: &str) -> Command {
        Command::new(
            self.target
                .join("debug")
                .join(format!("{name}{}", env::consts::EXE_SUFFIX)),
        )
    }

    fn collect(&self, args: &[&str]) -> Result<Vec<u8>> {
        execute(
            self.tool("meros-materials")
                .current_dir(&self.source)
                .env("CARGO_TARGET_DIR", &self.target)
                .args(args),
        )
    }

    fn combine(&self, dir: &Path, report: &str, runs: &[&str]) -> Result<Value> {
        let mut cmd = self.tool("meros-audit");
        cmd.current_dir(&self.offline)
            .env("PATH", "")
            .arg("combine")
            .arg(dir.join("current.json"));
        for run in runs {
            cmd.arg(run).arg(dir.join(format!("{run}.json")));
        }
        let bytes = execute(&mut cmd)?;
        fs::write(dir.join(format!("{report}.json")), &bytes)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    fn scenario(&self, name: &str, base: &[u8], expected: Vec<String>) -> Result<()> {
        let dir = self.out.join(name);
        fs::create_dir(&dir)?;
        fs::write(dir.join("base.json"), base)?;
        fs::write(dir.join("current.json"), self.collect(&["current76"])?)?;
        let initial = self.combine(&dir, "initial", &["base"])?;
        let refresh: Vec<String> = serde_json::from_value(initial["refresh"].clone())?;
        if refresh != expected {
            return Err(format!("{name} expected {expected:?}, requested {refresh:?}").into());
        }
        let merged = if refresh.is_empty() {
            fs::copy(dir.join("initial.json"), dir.join("merged.json"))?;
            initial
        } else {
            let partial = self.collect(&["capture76", "partial", &refresh.join(",")])?;
            fs::write(dir.join("partial.json"), partial)?;
            self.combine(&dir, "merged", &["base", "partial"])?
        };
        let full = self.collect(&["capture76", "full"])?;
        fs::write(dir.join("full.json"), full)?;
        let reference = self.combine(&dir, "reference", &["full"])?;
        for key in ["observed", "summary", "refresh", "review"] {
            if merged.get(key).is_none() || merged[key] != reference[key] {
                return Err(format!("{name} disagrees with a full run on {key}").into());
            }
        }
        for (id, rule) in reference["obligations"]
            .as_object()
            .ok_or("no reference rules")?
        {
            let actual = &merged["obligations"][id];
            if actual["state"] != rule["state"] || actual["valid_passes"] != rule["valid_passes"] {
                return Err(format!("{name} disagrees with a full run on {id}").into());
            }
        }
        if name == "spec" {
            // Both runs must withhold credit even though the test still passes.
            for report in [&merged, &reference] {
                let rule = &report["obligations"]["dynamic-export"];
                if rule["state"] != "review" || rule["valid_passes"] != serde_json::json!([]) {
                    return Err("unreviewed C05 credited as evidence".into());
                }
            }
        } else {
            if merged["obligations"] != reference["obligations"] {
                return Err(
                    format!("{name} disagrees with a full run on obligation details").into(),
                );
            }
            if matches!(name, "failure" | "derive" | "cache") {
                let failures: Vec<_> = merged["observed"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter_map(|(id, state)| (state == "fail").then_some(id.as_str()))
                    .collect();
                if failures.is_empty()
                    || (name == "failure" && failures != ["c074"])
                    || (name == "cache" && !failures.contains(&"c075"))
                {
                    return Err(format!("{name} expected a new failure, found {failures:?}").into());
                }
                println!("{name} failed cases {failures:?}");
            } else if merged["summary"]["supported"] != 45
                || merged["summary"]["valid_passes"] != 76
            {
                return Err(format!("{name} did not close all obligations").into());
            }
        }
        if name == "query" {
            // This plan exercises the Store directly. A separate real consumer
            // must detect loss of the first indexed edge.
            let output = Command::new("cargo")
                .current_dir(&self.source)
                .env("CARGO_TARGET_DIR", &self.target)
                .args([
                    "run",
                    "-q",
                    "--locked",
                    "--manifest-path",
                    "benchmarks/meros-equivalent-control/Cargo.toml",
                    "--example",
                    "store_workload",
                    "--",
                    "--check",
                ])
                .output()?;
            let err = String::from_utf8_lossy(&output.stderr);
            if output.status.success()
                || !err
                    .replace('\\', "/")
                    .contains("store_workload/workload.rs")
                || !err.contains("assertion")
            {
                return Err(
                    format!("independent workload did not detect missing edges: {err}").into(),
                );
            }
            let mismatch = err
                .lines()
                .filter(|s| {
                    s.contains("assertion")
                        || s.trim_start().starts_with("left:")
                        || s.trim_start().starts_with("right:")
                })
                .collect::<Vec<_>>()
                .join("\n");
            fs::write(dir.join("control.txt"), format!("{mismatch}\n"))?;
        }
        println!("{name}: refreshed {} {}", refresh.len(), merged["summary"]);
        Ok(())
    }

    fn run(&self, historical: Option<PathBuf>) -> Result<()> {
        let base73 = self.collect(&["capture73", "base"])?;
        self.scenario("upgrade", &base73, ids(74..=76))?;
        let base = self.collect(&["capture76", "base"])?;
        for (name, relative, expected) in [
            ("layout", SNAPSHOT, vec![]),
            ("csr", CSR, ids([74])),
            ("transitive", TRANSITIVE, ids(24..=58)),
            (
                "query",
                "crates/implementations/meros-query-indexed/src/lib.rs",
                vec![],
            ),
            (
                "memory",
                "crates/implementations/meros-store-memory/src/lib.rs",
                ids((1..=76).filter(|&i| i != 73)),
            ),
            ("failure", CSR, ids([74])),
            ("derive", TRANSITIVE, ids(24..=58)),
            (
                "cache",
                "crates/implementations/meros-store-memory/src/dynamic.rs",
                ids((1..=76).filter(|&i| i != 73)),
            ),
            ("spec", "specs/codec-and-identity.md", vec![]),
        ] {
            let file = self.source.join(relative);
            let original = fs::read_to_string(&file)?;
            let changed = match name {
                "query" => original.replacen(
                    "role, object)?.collect()",
                    "role, object)?.skip(1).collect()",
                    1,
                ),
                "cache" => original.replacen("if !self.transaction_active {", "{", 1),
                "derive" => original.replacen(
                    "if plan.is_empty() {\n            return Ok(0);",
                    "if plan.is_empty() {\n            return Ok(1);",
                    1,
                ),
                "failure" => original.replacen(
                    "DynamicScopeNotPersistable(*id)",
                    "UnknownReferencedObject(*id)",
                    1,
                ),
                "spec" => original.replacen(
                    "导出含任何 Dynamic Scope 的 Store 显式拒绝整笔失败",
                    "导出含任何 Dynamic Scope 的 Store 必须成功",
                    1,
                ),
                _ => format!("{original}\n"),
            };
            if changed == original {
                return Err(format!("{name} fixture no longer matches {relative}").into());
            }
            fs::write(&file, changed)?;
            let result = self.scenario(name, &base, expected);
            fs::write(&file, original)?;
            result?;
        }
        if let Some(old) = historical {
            let file = self.source.join(SNAPSHOT);
            let current = fs::read(&file)?;
            fs::copy(old, &file)?;
            let history = self.collect(&["capture76", "base"])?;
            fs::write(file, current)?;
            self.scenario("history", &history, ids([68, 69, 72]))?;
        }
        Ok(())
    }
}

fn ids(numbers: impl IntoIterator<Item = u8>) -> Vec<String> {
    numbers.into_iter().map(|n| format!("c{n:03}")).collect()
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let (mut out, mut historical) = (None, None);
    while let Some(flag) = args.next() {
        match (flag.to_str(), args.next()) {
            (Some("--out"), Some(path)) if out.is_none() => out = Some(PathBuf::from(path)),
            (Some("--historical"), Some(path)) if historical.is_none() => {
                historical = Some(PathBuf::from(path))
            }
            _ => return Err("usage: refresh [--out NEW] [--historical FILE]".into()),
        }
    }
    let repo = env::current_dir()?;
    if !repo.join("xtask/tasks.toml").is_file() {
        return Err("start at the Meros repository root".into());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    if root.starts_with(&repo) {
        return Err("use a temporary directory outside the repository".into());
    }
    let lab = Lab {
        source: root.join("source"),
        target: root.join("target"),
        offline: root.join("offline"),
        out: out.map_or_else(|| root.join("results"), |path| repo.join(path)),
    };
    fs::create_dir(&lab.out)?;
    fs::create_dir(&lab.offline)?;
    checkout(&repo, &lab.source)?;
    execute(
        Command::new("cargo")
            .current_dir(&lab.source)
            .args([
                "build",
                "--locked",
                "--quiet",
                "--bins",
                "--manifest-path",
                "tools/meros-audit/Cargo.toml",
                "--target-dir",
            ])
            .arg(&lab.target),
    )?;
    lab.run(historical)
}
