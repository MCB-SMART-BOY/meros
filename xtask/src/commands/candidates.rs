//! Compare two dependency selections for one snapshot of each consumer.
//! Only disposable copies receive a patch or a lockfile update.
use super::replay;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const HELP: &str = "cargo xtask candidates --projects DIR --before REF --after REF [--dry-run]
  Compare three trusted consumer checkouts using their locked registry dependencies
  and local libmeros + meros. Use two Meros revisions with conflicting version facts.
  Linux only. Source checkouts and their lockfiles are never patched.";
const APPS: [&str; 3] = ["meros-repo-index", "meros-collections", "mcbtodo"];
const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";
type Sources = BTreeMap<&'static str, PathBuf>;

fn output(cmd: &mut Command) -> Result<Vec<u8>> {
    let out = cmd
        .stderr(Stdio::inherit())
        .output()
        .with_context(|| format!("{cmd:?}"))?;
    if !out.status.success() {
        eprint!("{}", String::from_utf8_lossy(&out.stdout));
        bail!("{cmd:?} failed ({})", out.status);
    }
    Ok(out.stdout)
}

fn run_checked(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().with_context(|| format!("{cmd:?}"))?;
    ensure!(status.success(), "{cmd:?} failed ({status})");
    Ok(())
}

fn snapshot(repo: &Path, to: &Path) -> Result<()> {
    let files = output(Command::new("git").current_dir(repo).args([
        "ls-files",
        "--cached",
        "--others",
        "--exclude-standard",
        "-z",
    ]))?;
    for name in files.split(|&c| c == 0).filter(|n| !n.is_empty()) {
        let name = std::str::from_utf8(name)?;
        let src = repo.join(name);
        ensure!(
            fs::symlink_metadata(&src)?.is_file(),
            "unsupported input: {src:?}"
        );
        let dst = to.join(name);
        fs::create_dir_all(dst.parent().context("missing parent")?)?;
        fs::copy(&src, &dst).with_context(|| format!("snapshot {src:?}"))?;
    }
    Ok(())
}

fn cargo(dir: &Path) -> Command {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(dir)
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .env("CARGO_INCREMENTAL", "0");
    cmd
}

// Allow only the two proposed version changes and the necessary DAG source change.
fn invariant_lock(text: &str, local: bool) -> Result<toml::Value> {
    let mut lock: toml::Value = toml::from_str(text)?;
    let packages = lock
        .get_mut("package")
        .and_then(toml::Value::as_array_mut)
        .context("invalid Cargo.lock")?;
    for name in ["libmeros", "meros", "meros-dag"] {
        let mut matches = packages
            .iter_mut()
            .filter(|p| p.get("name").and_then(toml::Value::as_str) == Some(name));
        let entry = matches.next().with_context(|| format!("missing {name}"))?;
        ensure!(matches.next().is_none(), "more than one {name}");
        let entry = entry.as_table_mut().context("invalid locked package")?;
        let source = entry.remove("source");
        if local {
            ensure!(source.is_none(), "{name} did not resolve locally");
        } else {
            ensure!(
                source.as_ref().and_then(toml::Value::as_str) == Some(REGISTRY)
                    && entry.remove("checksum").is_some(),
                "{name} not locked to crates.io"
            );
        }
        if name != "meros-dag" {
            entry.remove("version");
        }
    }
    Ok(lock)
}

fn patch(dir: &Path, sources: &Sources) -> Result<()> {
    let lock = dir.join("Cargo.lock");
    let original = invariant_lock(&fs::read_to_string(&lock)?, false)?;
    let manifest = dir.join("Cargo.toml");
    let mut text = fs::read_to_string(&manifest)?;
    text.push_str("\n[patch.crates-io]\n");
    let mut update = cargo(dir);
    update.args(["update", "--offline"]);
    for (name, path) in sources {
        let value = toml::Value::String(path.to_str().context("non-UTF8 path")?.to_owned());
        text.push_str(&format!("{name}.path = {value}\n"));
        update.args(["-p", name]);
    }
    fs::write(manifest, text)?;
    run_checked(&mut update)?;
    ensure!(
        invariant_lock(&fs::read_to_string(lock)?, true)? == original,
        "dependencies changed outside the two candidates and the DAG source"
    );
    Ok(())
}

#[derive(Deserialize)]
struct Artifact {
    package_id: String,
    manifest_path: PathBuf,
    features: Vec<String>,
    target: Target,
    executable: Option<PathBuf>,
}
#[derive(Deserialize)]
struct Target {
    name: String,
    edition: String,
}

struct Build {
    bin: PathBuf,
    settings: BTreeMap<String, (String, Vec<String>)>,
    dag: PathBuf,
}

fn build(app: &str, dir: &Path, target: &Path, local: Option<&Sources>) -> Result<Build> {
    // Build the replay executable last so test-only features cannot replace it.
    let package = if app == "mcbtodo" {
        "mcbtodo-meros-adapter"
    } else {
        app
    };
    run_checked(
        cargo(dir)
            .args(["test", "--locked", "--quiet", "-p", package, "--target-dir"])
            .arg(target),
    )?;
    let stream = output(
        cargo(dir)
            .args([
                "build",
                "--locked",
                "--bin",
                app,
                "--message-format=json-render-diagnostics",
                "--target-dir",
            ])
            .arg(target),
    )?;
    let mut settings = BTreeMap::new();
    let mut executable = None;
    let mut dag = None;
    for line in stream.split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
        let message: serde_json::Value = serde_json::from_slice(line)?;
        if message["reason"] != "compiler-artifact" {
            continue;
        }
        let item: Artifact = serde_json::from_value(message)?;
        if item.target.name == app {
            executable = item.executable;
            continue;
        }
        let name = item.target.name.replace('_', "-");
        if !matches!(name.as_str(), "meros" | "libmeros" | "meros-dag") {
            continue;
        }
        let path = item
            .manifest_path
            .parent()
            .context("missing library directory")?
            .canonicalize()?;
        if let Some(sources) = local {
            ensure!(
                path == sources[name.as_str()] && item.package_id.starts_with("path+"),
                "unexpected local {name} artifact: {}",
                item.package_id
            );
        } else {
            ensure!(
                item.package_id.starts_with(&format!("{REGISTRY}#{name}@")),
                "unexpected baseline {name} artifact: {}",
                item.package_id
            );
        }
        if name == "meros-dag" {
            dag = Some(path);
        }
        println!("{app}: {} features={:?}", item.package_id, item.features);
        ensure!(
            settings
                .insert(name.clone(), (item.target.edition, item.features))
                .is_none(),
            "duplicate {name} artifact"
        );
    }
    ensure!(settings.len() == 3, "missing library artifact in {app}");
    Ok(Build {
        bin: executable.context("missing executable")?,
        settings,
        dag: dag.context("missing DAG")?,
    })
}

fn compare(
    app: &str,
    projects: &Path,
    sources: &Sources,
    root: &Path,
    refs: &[String; 2],
) -> Result<()> {
    let scratch = tempfile::Builder::new().prefix("meros-ab-").tempdir()?;
    let work = scratch.path();
    let repo = projects.join(app);
    let dir = work.join("consumer");
    snapshot(&repo, &dir)?;
    let registry = build(app, &dir, &work.join("registry"), None)?;
    let dag = &sources["meros-dag"];
    ensure!(
        !dag.join("build.rs").try_exists()? && !registry.dag.join("build.rs").try_exists()?,
        "unexpected DAG build script"
    );
    // The local facade depends on meros-dag by path. Keep this control fixed.
    ensure!(
        fs::read(dag.join("Cargo.toml"))? == fs::read(registry.dag.join("Cargo.toml.orig"))?,
        "DAG manifest differs from registry"
    );
    run_checked(
        Command::new("git")
            .args(["diff", "--no-index", "--exit-code", "--"])
            .arg(registry.dag.join("src"))
            .arg(dag.join("src")),
    )?;
    patch(&dir, sources)?;
    let candidate = build(app, &dir, &work.join("candidate"), Some(sources))?;
    ensure!(
        candidate.settings == registry.settings,
        "edition or feature drift in {app}"
    );
    let mut check = cargo(&repo);
    check.args(["xtask", "replay"]);
    if app == "mcbtodo" {
        run_checked(
            check
                .arg("--baseline")
                .arg(&registry.bin)
                .arg("--candidate")
                .arg(&candidate.bin),
        )?;
    } else {
        let replay = |bin: &Path, dest: &Path| {
            let mut cmd = cargo(&repo);
            cmd.args(["xtask", "replay", "--repo"])
                .arg(root)
                .args(["--before", &refs[0], "--after", &refs[1], "--bin"])
                .arg(bin);
            if app == "meros-repo-index" {
                cmd.arg("--out").arg(dest);
            }
            output(&mut cmd)
        };
        let left = work.join("index-a");
        let right = work.join("index-b");
        let baseline = replay(&registry.bin, &left)?;
        let proposed = replay(&candidate.bin, &right)?;
        if app == "meros-repo-index" {
            for file in [
                "before.csr",
                "after.csr",
                "updated.csr",
                "merged.csr",
                "merged.json",
            ] {
                ensure!(
                    fs::read(left.join(file))? == fs::read(right.join(file))?,
                    "{file} differs"
                );
            }
        } else {
            ensure!(baseline == proposed, "collection replay output differs");
        }
        print!("{}", String::from_utf8_lossy(&baseline));
    }
    println!("{app}: registry and local candidates agree");
    Ok(())
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    if matches!(args, [flag] if matches!(flag.as_str(), "--help" | "-h")) {
        println!("{HELP}");
        return Ok(());
    }
    let (options, dry) = replay::options(args, HELP).map_err(anyhow::Error::msg)?;
    ensure!(
        options.len() == 3
            && ["--projects", "--before", "--after"]
                .iter()
                .all(|k| options.contains_key(k)),
        "{HELP}"
    );
    let projects = Path::new(options["--projects"]).canonicalize()?;
    let refs = ["--before", "--after"]
        .map(|k| replay::commit(root, options[k]).map_err(anyhow::Error::msg));
    let [before, after] = refs;
    let refs = [before?, after?];
    ensure!(refs[0] != refs[1], "choose two distinct Meros commits");
    let sources = BTreeMap::from([
        ("meros", root.join("crates/meros").canonicalize()?),
        ("libmeros", projects.join("libmeros").canonicalize()?),
        (
            "meros-dag",
            root.join("crates/mechanisms/meros-dag").canonicalize()?,
        ),
    ]);
    for path in sources.values() {
        ensure!(
            path.join("Cargo.toml").is_file(),
            "missing manifest in {path:?}"
        );
    }
    for app in APPS {
        for file in [
            "Cargo.toml",
            "Cargo.lock",
            "xtask/Cargo.toml",
            ".cargo/config.toml",
        ] {
            ensure!(
                projects.join(app).join(file).is_file(),
                "missing {app}/{file}"
            );
        }
    }
    println!("locked registry vs {sources:?}, inputs: {refs:?}, consumers: {APPS:?}");
    if dry {
        println!("dry-run: no builds or replays");
        return Ok(());
    }
    for app in APPS {
        compare(app, &projects, &sources, root, &refs)
            .with_context(|| format!("checking {app}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(local: bool) -> String {
        let mut text = "version = 4\n".to_owned();
        for name in ["meros", "libmeros", "meros-dag", "unrelated"] {
            let version = if local && matches!(name, "meros" | "libmeros") {
                "1.0.1"
            } else {
                "1.0.0"
            };
            text += &format!("[[package]]\nname = '{name}'\nversion = '{version}'\n");
            if !local || name == "unrelated" {
                text += &format!("source = '{REGISTRY}'\nchecksum = 'example'\n");
            }
        }
        text
    }

    #[test]
    fn only_candidate_versions_and_three_sources_may_change() {
        let expected = invariant_lock(&lock(false), false).unwrap();
        let proposed = lock(true);
        assert_eq!(invariant_lock(&proposed, true).unwrap(), expected);
        for name in ["unrelated", "meros-dag"] {
            let drift = proposed.replace(
                &format!("'{name}'\nversion = '1.0.0'"),
                &format!("'{name}'\nversion = '1.0.2'"),
            );
            assert_ne!(invariant_lock(&drift, true).unwrap(), expected);
        }
    }

    #[test]
    fn fail_closed_for_unused_patches_mixed_sources_or_incomplete_locks() {
        assert!(invariant_lock(&lock(false), true).is_err());
        assert!(invariant_lock(&lock(true), false).is_err());
        let duplicate = lock(true) + "[[package]]\nname = 'meros-dag'\nversion = '1.0.0'\n";
        assert!(invariant_lock(&duplicate, true).is_err());
        assert!(invariant_lock(&lock(true).replace("libmeros", "other"), true).is_err());
        assert!(invariant_lock("version = 4", true).is_err());
    }
}
