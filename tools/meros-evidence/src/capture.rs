//! Trusted local Cargo/libtest adapter. Keep this separate from offline readers.
use crate::{Result, gaps::Case, receipt::Receipt};
use std::{collections::BTreeMap, path::Path, process::Command};

#[derive(Clone, Copy, PartialEq)]
pub enum Scope {
    WholeTargets,
    Exact,
}

fn parse(text: &str, exit: Option<i32>, scope: Scope) -> Result<Vec<(String, String)>> {
    let mut lines = text.lines().filter(|l| !l.is_empty());
    let header = lines.next().ok_or("missing libtest header")?;
    let count: usize = header
        .strip_prefix("running ")
        .and_then(|s| s.split_once(' '))
        .ok_or("invalid libtest header")?
        .0
        .parse()?;
    if header != format!("running {count} test{}", if count == 1 { "" } else { "s" }) {
        return Err("invalid libtest header".into());
    }
    let mut rows = Vec::new();
    let (mut pass, mut fail, mut ignored) = (0, 0, 0);
    for _ in 0..count {
        let (name, raw) = lines
            .next()
            .and_then(|l| l.strip_prefix("test "))
            .and_then(|l| l.split_once(" ... "))
            .ok_or("missing named test row")?;
        let status = match raw {
            "ok" => {
                pass += 1;
                "pass"
            }
            "FAILED" => {
                fail += 1;
                "fail"
            }
            s if s == "ignored" || s.starts_with("ignored, ") => {
                ignored += 1;
                "ignored"
            }
            _ => return Err(format!("unsupported libtest result for {name}").into()),
        };
        rows.push((name.to_owned(), status.into()));
    }
    // The failure diagnostic may itself contain test-like strings. Only the
    // initial N named rows and final summary constitute observations.
    let verdict = if fail == 0 { "ok" } else { "FAILED" };
    let summary = if fail == 0 {
        let only = lines.next();
        if lines.next().is_some() {
            return Err("extra libtest output".into());
        }
        only
    } else {
        if lines.next() != Some("failures:") {
            return Err("missing failure report".into());
        }
        lines.next_back()
    }
    .ok_or("missing libtest summary")?;
    let prefix = format!(
        "test result: {verdict}. {pass} passed; {fail} failed; {ignored} ignored; 0 measured; "
    );
    let (filtered, duration) = summary
        .strip_prefix(&prefix)
        .and_then(|s| s.split_once(" filtered out; finished in "))
        .ok_or("invalid libtest counts")?;
    let duration = duration.strip_suffix('s').and_then(|s| s.split_once('.'));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if filtered.parse::<usize>()?.to_string() != filtered
        || (scope == Scope::WholeTargets && filtered != "0")
        || !duration.is_some_and(|(a, b)| digits(a) && digits(b))
        || exit != Some(if fail == 0 { 0 } else { 101 })
    {
        return Err("libtest summary, named rows or Cargo exit status disagree".into());
    }
    Ok(rows)
}

pub fn capture(run: &str, plan: &[Case], scope: Scope) -> Result<Receipt> {
    let root = std::env::current_dir()?;
    let metadata = Command::new("cargo")
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()?;
    if !metadata.status.success() {
        return Err(format!(
            "cargo metadata: {}",
            String::from_utf8_lossy(&metadata.stderr)
        )
        .into());
    }
    let meta: serde_json::Value = serde_json::from_slice(&metadata.stdout)?;
    if meta["workspace_root"].as_str().map(Path::new) != Some(root.as_path()) {
        return Err("start at the Meros workspace root".into());
    }
    let evidence_target = Path::new(
        meta["target_directory"]
            .as_str()
            .ok_or("missing Cargo target directory")?,
    )
    .join("meros-evidence");
    let mut targets = BTreeMap::new();
    for [p, t, path, test] in plan {
        targets
            .entry((p, t, path))
            .or_insert_with(Vec::new)
            .push(test);
    }
    let mut rows = Vec::new();
    for ((package, target, path), tests) in targets {
        let declared = meta["packages"]
            .as_array()
            .ok_or("missing Cargo packages")?
            .iter()
            .filter(|p| p["name"] == *package)
            .filter_map(|p| p["targets"].as_array())
            .flatten()
            .any(|t| {
                t["name"] == *target
                    && t["kind"] == serde_json::json!(["test"])
                    && t["src_path"]
                        .as_str()
                        .is_some_and(|src| Path::new(src) == root.join(path))
            });
        if !declared {
            return Err(format!(
                "planned integration target not found: {package}/{target} ({path})"
            )
            .into());
        }
        // Respect Cargo's configured artifact root. Keep this suite separate
        // from regular tests and preserve libtest's named output.
        let mut command = Command::new("cargo");
        command
            .env_remove("RUST_TEST_NOCAPTURE")
            .args(["test", "--locked", "--quiet", "--target-dir"])
            .arg(&evidence_target)
            .args([
                "-p",
                package,
                "--test",
                target,
                "--",
                "--format",
                "pretty",
                "--color",
                "never",
                "--test-threads",
                "1",
            ]);
        if scope == Scope::Exact {
            command.arg("--exact").args(tests);
        }
        let output = command.output()?;
        let text = std::str::from_utf8(&output.stdout)?;
        if !output.status.success() {
            eprintln!(
                "{package}/{target}:\n{text}{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let results = parse(text, output.status.code(), scope)
            .map_err(|e| format!("{package}/{target}: {e}"))?;
        for (name, status) in results {
            rows.push((
                [package.clone(), target.clone(), path.clone(), name],
                status,
            ));
        }
    }
    Receipt::new(run, rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_the_whole_output_and_successful_exit() {
        let good = "running 1 test\ntest a ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n";
        assert_eq!(
            parse(good, Some(0), Scope::WholeTargets).unwrap()[0].1,
            "pass"
        );
        for bad in [
            good.replace("test a ... ok\n", ""),
            good.replace("1 passed", "2 passed"),
            good.replace("0 filtered", "1 filtered"),
            good.replace("0.01s", ""),
            good.repeat(2),
        ] {
            assert!(parse(&bad, Some(0), Scope::WholeTargets).is_err());
        }
        for exit in [None, Some(1), Some(101)] {
            assert!(parse(good, exit, Scope::WholeTargets).is_err());
        }
    }

    #[test]
    fn named_failure_does_not_promote_output_inside_panic_to_rows() {
        let text = "running 2 tests\ntest a ... FAILED\ntest b ... ignored, reason\nfailures:\ntest fake ... ok\ntest result: FAILED. 0 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s";
        let rows = parse(text, Some(101), Scope::WholeTargets).unwrap();
        assert_eq!(
            rows,
            [("a".into(), "fail".into()), ("b".into(), "ignored".into())]
        );
        assert!(parse(text, Some(0), Scope::WholeTargets).is_err());
    }

    #[test]
    fn exact_filter_may_find_no_matching_test_but_never_invents_one() {
        let none = "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 25 filtered out; finished in 0.00s";
        assert!(parse(none, Some(0), Scope::WholeTargets).is_err());
        assert!(parse(none, Some(0), Scope::Exact).unwrap().is_empty());
        for invalid in ["-1", "1.2", "", "025", "+25"] {
            assert!(parse(&none.replace("25", invalid), Some(0), Scope::Exact).is_err());
        }
        let failed = "running 1 test\ntest a ... FAILED\nfailures:\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s";
        assert_eq!(parse(failed, Some(101), Scope::Exact).unwrap()[0].1, "fail");
        assert!(parse(failed, Some(0), Scope::Exact).is_err());
    }
}
