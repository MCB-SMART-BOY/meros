//! The host profile does not depend on sibling checkouts. The opt-in workflow
//! delegates to each project's own replay, preserving its workspace and lockfile.
use crate::{manifest::Manifest, runner};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

const HELP: &str = "cargo xtask replay [--dry-run]
cargo xtask replay --projects DIR --before REF --after REF --baseline FILE [--candidate FILE] [--dry-run]
  Local mode checks the current Meros facade.
  Extended mode also executes trusted sibling checkouts under DIR:
  libmeros, meros-repo-index, meros-collections and mcbtodo.
  Use two Meros Git revisions with a conflicting package version and an old
  mcbtodo executable. Omit --candidate to build mcbtodo from its checkout.";

pub(super) fn commit(root: &Path, revision: &str) -> Result<String, String> {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("{revision}^{{commit}}"),
        ])
        .output()
        .map_err(|e| format!("git rev-parse: {e}"))?;
    if !output.status.success() {
        return Err(format!("cannot resolve Meros revision {revision:?}"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn binary(value: &str) -> Result<PathBuf, String> {
    let path = Path::new(value)
        .canonicalize()
        .map_err(|e| format!("{value}: {e}"))?;
    if !path.is_file() {
        return Err(format!("expected an executable file: {value}"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if path
            .metadata()
            .map_err(|e| e.to_string())?
            .permissions()
            .mode()
            & 0o111
            == 0
        {
            return Err(format!("not executable: {value}"));
        }
    }
    Ok(path)
}

fn peers(
    root: &Path,
    options: BTreeMap<&str, &str>,
) -> Result<Vec<(&'static str, Command)>, String> {
    if options.is_empty() {
        return Ok(Vec::new());
    }
    let get = |key| {
        options
            .get(key)
            .copied()
            .ok_or_else(|| format!("missing {key}\n{HELP}"))
    };
    let projects = Path::new(get("--projects")?);
    let before = commit(root, get("--before")?)?;
    let after = commit(root, get("--after")?)?;
    if before == after {
        return Err("expected two different Meros commits".into());
    }
    let baseline = binary(get("--baseline")?)?;
    let candidate = options
        .get("--candidate")
        .map(|path| binary(path))
        .transpose()?;
    if candidate.as_ref() == Some(&baseline) {
        return Err("baseline and candidate must be distinct programs".into());
    }
    let mut plan = Vec::new();
    for name in [
        "libmeros",
        "meros-repo-index",
        "meros-collections",
        "mcbtodo",
    ] {
        let dir = projects.join(name);
        for file in ["Cargo.toml", ".cargo/config.toml", "xtask/Cargo.toml"] {
            if !dir.join(file).is_file() {
                return Err(format!("missing {}", dir.join(file).display()));
            }
        }
        let mut command = Command::new("cargo");
        command.current_dir(dir).args(["xtask", "replay"]);
        // Keep identically named xtask binaries in sibling checkouts apart,
        // including when the caller shares an absolute or relative target.
        if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
            command.env(
                "CARGO_TARGET_DIR",
                root.join(target).join("meros-replay").join(name),
            );
        }
        match name {
            "libmeros" => {}
            "mcbtodo" => {
                command.arg("--baseline").arg(&baseline);
                if let Some(path) = &candidate {
                    command.arg("--candidate").arg(path);
                }
            }
            _ => {
                command
                    .arg("--repo")
                    .arg(root)
                    .args(["--before", &before, "--after", &after]);
            }
        }
        plan.push((name, command));
    }
    Ok(plan)
}

pub fn run(root: &Path, manifest: &Manifest, args: &[String]) -> Result<(), String> {
    if matches!(args, [arg] if arg == "--help" || arg == "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let (options, dry_run) = options(args, HELP)?;
    let plan = peers(root, options)?;
    runner::execute(root, &manifest.resolve_profile("replay")?, dry_run)?;
    for (name, mut cmd) in plan {
        if dry_run {
            println!("[external] {name}: {cmd:?} (dry-run)");
            continue;
        }
        eprintln!("[external] {name}: {cmd:?}");
        let status = cmd.status().map_err(|e| format!("{name}: {e}"))?;
        if !status.success() {
            return Err(format!("{name} replay failed ({status})"));
        }
        eprintln!("{name}: exit=0");
    }
    Ok(())
}

pub(super) fn options<'a>(
    args: &'a [String],
    help: &str,
) -> Result<(BTreeMap<&'a str, &'a str>, bool), String> {
    let mut dry_run = false;
    let mut options = BTreeMap::new();
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        match flag {
            "--dry-run" if !dry_run => dry_run = true,
            "--projects" | "--before" | "--after" | "--baseline" | "--candidate" => {
                let value = args
                    .next()
                    .filter(|s| !s.is_empty() && !s.starts_with("--"))
                    .ok_or_else(|| format!("missing value for {flag}\n{help}"))?;
                if options.insert(flag, value).is_some() {
                    return Err(format!("duplicate option {flag}"));
                }
            }
            _ => return Err(format!("invalid option {flag}\n{help}")),
        }
    }
    Ok((options, dry_run))
}
