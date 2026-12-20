//! Trusted diagnostic producer. Run each named test in a fresh process so
//! coverage cannot leak between cases. Compare each instrumented result with
//! the ordinary test receipt before using the observed dependencies.
use meros_audit::{Result, SESSION, registry};
use meros_proto::{read_object, write_json};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

const WATCH: [(&str, &str); 2] = [
    ("meros-query-indexed", registry::INDEXED),
    (SESSION, registry::SESSION),
];
const LIMIT: usize = 64 * 1024;
type Catalogue = BTreeMap<String, [String; 4]>;

#[derive(Serialize)]
struct Observation {
    hit: BTreeSet<&'static str>,
    status: &'static str,
}

fn selection(csv: &str) -> Result<Catalogue> {
    let mut cases = Catalogue::new();
    for (name, bytes) in [
        (
            "cases.json",
            &include_bytes!("../../../meros-evidence/cases.json")[..],
        ),
        (
            "cases-extra.json",
            &include_bytes!("../../../meros-evidence/cases-extra.json")[..],
        ),
    ] {
        if fs::read(Path::new("tools/meros-evidence").join(name))? != bytes {
            return Err(format!("rebuild meros-trace after changing {name}").into());
        }
        cases.extend(read_object::<Catalogue>(bytes, LIMIT)?);
    }
    csv.split(',')
        .map(|id| {
            let case = cases
                .remove(id)
                .ok_or_else(|| format!("unknown or duplicate test ID {id:?}"))?;
            Ok((id.to_owned(), case))
        })
        .collect()
}

fn llvm_tools() -> Result<PathBuf> {
    let output = Command::new("rustc")
        .args(["--print", "target-libdir"])
        .output()?;
    if !output.status.success() {
        return Err("rustc --print target-libdir failed".into());
    }
    let lib = Path::new(std::str::from_utf8(&output.stdout)?.trim());
    let bin = lib.parent().ok_or("missing rustlib directory")?.join("bin");
    for tool in ["llvm-profdata", "llvm-cov"] {
        if !bin
            .join(format!("{tool}{}", env::consts::EXE_SUFFIX))
            .is_file()
        {
            return Err("active toolchain needs rustup component add llvm-tools".into());
        }
    }
    Ok(bin)
}

fn build(package: &str, target: &str, source: &Path, dir: &Path) -> Result<PathBuf> {
    let output = Command::new("cargo")
        .args([
            "test",
            "--locked",
            "--quiet",
            "--no-run",
            "--message-format=json",
            "-p",
            package,
            "--test",
            target,
        ])
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env("RUSTFLAGS", "-C instrument-coverage")
        .env("LLVM_PROFILE_FILE", dir.join("build-%m.profraw"))
        .env(
            "CARGO_TARGET_DIR",
            env::var_os("CARGO_TARGET_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("target"))
                // LLVM reports embed absolute source paths. Shared target
                // directories must not reuse binaries from another checkout.
                .join("trace")
                .join(meros_audit::digest(
                    env::current_dir()?.as_os_str().as_encoded_bytes(),
                )),
        )
        .output()?;
    let mut binary = None;
    for line in std::str::from_utf8(&output.stdout)?.lines() {
        let row: Value = serde_json::from_str(line)?;
        if !output.status.success()
            && let Some(message) = row["message"]["rendered"].as_str()
        {
            eprint!("{message}");
        }
        let t = &row["target"];
        if row["reason"] == "compiler-artifact"
            && row["profile"]["test"] == true
            && t["name"] == target
            && t["kind"] == serde_json::json!(["test"])
            && t["src_path"].as_str().map(Path::new) == Some(source)
        {
            let path = row["executable"].as_str().ok_or("missing executable")?;
            if binary.replace(PathBuf::from(path)).is_some() {
                return Err("ambiguous test executable".into());
            }
        }
    }
    if !output.status.success() {
        return Err(format!(
            "building {package}/{target}: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    binary.ok_or_else(|| {
        format!(
            "missing integration target {package}/{target} at {}",
            source.display()
        )
        .into()
    })
}

fn verdict(text: &str, code: Option<i32>, test: &str) -> Result<&'static str> {
    let mut lines = text.lines().filter(|s| !s.is_empty());
    if lines.next() != Some("running 1 test") {
        return Err("expected exactly one named test".into());
    }
    let row = lines.next().ok_or("missing test observation")?;
    let summary = lines.next_back().ok_or("missing test summary")?;
    let (status, value, counts) = match code {
        Some(0) => ("pass", "ok", "1 passed; 0 failed"),
        Some(101) => ("fail", "FAILED", "0 passed; 1 failed"),
        _ => return Err("unexpected test process exit".into()),
    };
    let prefix = format!("test result: {value}. {counts}; 0 ignored; 0 measured; ");
    if row != format!("test {test} ... {value}") || !summary.starts_with(&prefix) {
        return Err("missing, ignored or inconsistent named test observation".into());
    }
    Ok(status)
}

// Some binaries have no instantiation of a watched generic method. Absence
// from that binary supplies no positive dependency and cannot erase a rule.
fn hits(
    report: &Value,
    root: &Path,
    source: &Path,
    library: &Path,
) -> Result<BTreeSet<&'static str>> {
    let data = report["data"].as_array().ok_or("missing LLVM data")?;
    if report["type"] != "llvm.coverage.json.export" || data.len() != 1 {
        return Err("expected coverage for one instrumented binary".into());
    }
    let mut result = BTreeSet::new();
    let mut ran = false;
    for file in data[0]["files"].as_array().ok_or("missing LLVM files")? {
        let path = root.join(
            file["filename"]
                .as_str()
                .ok_or("missing coverage filename")?,
        );
        let lines = &file["summary"]["lines"];
        let covered = lines["covered"].as_u64().ok_or("missing line coverage")?;
        if covered > lines["count"].as_u64().ok_or("missing line count")? {
            return Err("impossible coverage count".into());
        }
        if covered != 0 {
            ran |= path == source;
            for (label, watch) in WATCH {
                if path == library.join(watch) {
                    result.insert(label);
                }
            }
        }
    }
    if !ran {
        return Err("coverage did not include this test source".into());
    }
    Ok(result)
}

fn llvm(cmd: &mut Command) -> Result<Vec<u8>> {
    let out = cmd.output()?;
    // Even a successful export can warn about a mismatched profile.
    if !out.status.success() || !out.stderr.is_empty() {
        return Err(format!("{cmd:?}: {}", String::from_utf8_lossy(&out.stderr)).into());
    }
    Ok(out.stdout)
}

fn observe(
    tools: &Path,
    binary: &Path,
    source: &Path,
    test: &str,
    library: &Path,
) -> Result<Observation> {
    let dir = tempfile::tempdir()?;
    let raw = dir.path().join("one.profraw");
    let profile = dir.path().join("one.profdata");
    // Match Cargo's working directory for integration tests under tests/.
    let package = source
        .parent()
        .and_then(Path::parent)
        .ok_or("missing test package")?;
    let out = Command::new(binary)
        .current_dir(package)
        .env_remove("RUST_TEST_NOCAPTURE")
        .env("LLVM_PROFILE_FILE", &raw)
        .args([
            "--format",
            "pretty",
            "--color",
            "never",
            "--test-threads",
            "1",
            "--exact",
            test,
        ])
        .output()?;
    let status = verdict(std::str::from_utf8(&out.stdout)?, out.status.code(), test)
        .map_err(|e| format!("{e}: {}", String::from_utf8_lossy(&out.stderr)))?;
    if !out.stderr.is_empty() {
        return Err(format!(
            "unexpected test diagnostics: {}",
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    llvm(
        Command::new(tools.join("llvm-profdata"))
            .args(["merge", "-sparse", "-o"])
            .arg(&profile)
            .arg(&raw),
    )?;
    let bytes = llvm(
        Command::new(tools.join("llvm-cov"))
            .args(["export", "--summary-only", "--instr-profile"])
            .arg(profile)
            .arg(binary),
    )?;
    let hit = hits(
        &serde_json::from_slice(&bytes)?,
        &env::current_dir()?,
        source,
        library,
    )?;
    Ok(Observation { hit, status })
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [csv] = args.as_slice() else {
        return Err("usage: meros-trace ID[,ID...]".into());
    };
    let cases = selection(csv.to_str().ok_or("expected UTF-8 test IDs")?)?;
    let root = env::current_dir()?;
    let library = registry::resolve(&root.join("Cargo.toml"))?.directory;
    if WATCH.iter().any(|(_, path)| !library.join(path).is_file()) {
        return Err("missing watched component source".into());
    }
    let tools = llvm_tools()?;
    let dir = tempfile::tempdir()?;
    let mut binaries = BTreeMap::new();
    let mut results = BTreeMap::new();
    for (id, [package, target, source, test]) in cases {
        let source = root.join(source);
        let binary = match binaries.entry(source.clone()) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                e.insert(build(&package, &target, &source, dir.path())?)
            }
        };
        let observation = observe(&tools, binary, &source, &test, &library)
            .map_err(|e| format!("{id} {test}: {e}"))?;
        results.insert(id, observation);
    }
    write_json(io::stdout().lock(), &results, LIMIT)?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("meros-trace: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_reported_failure_is_an_observation_but_skips_and_mismatches_are_not() {
        let fail = "running 1 test\ntest a ... FAILED\nfailures:\ntest b ... ok\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.01s";
        assert_eq!(verdict(fail, Some(101), "a").unwrap(), "fail");
        assert!(verdict(fail, Some(101), "b").is_err());
        assert!(verdict(fail, Some(0), "a").is_err());
        assert!(verdict(&fail.replace("... FAILED", "... ignored"), Some(101), "a").is_err());
        assert!(verdict("running 0 tests", Some(0), "a").is_err());
    }

    #[test]
    fn bind_coverage_to_the_test_source_and_match_exact_component_paths() {
        let root = Path::new("checkout");
        let source = root.join("tests/use.rs");
        let library = root.join("registry/libmeros");
        let row =
            |path: &str, n| json!({"filename":path, "summary":{"lines":{"covered":n,"count":1}}});
        let mut report = json!({"type":"llvm.coverage.json.export","data":[{"files":[
            row("tests/use.rs",1), row("registry/libmeros/src/transitive/session.rs",1),
            row("registry/libmeros/src/indexed.rs",0), row("other/src/indexed.rs",1)
        ]}]});
        assert_eq!(
            hits(&report, root, &source, &library).unwrap(),
            BTreeSet::from([SESSION])
        );
        report["data"][0]["files"][0] = row("tests/use.rs", 0);
        assert!(hits(&report, root, &source, &library).is_err());
        report["data"][0]["files"][0] = row("tests/use.rs", 2);
        assert!(hits(&report, root, &source, &library).is_err());
        assert!(hits(&json!({}), root, &source, &library).is_err());
    }
}
