//! Build and verify the independent release from its source archive, then
//! run both external Meros checks against the unpacked binary attachment.
use crate::manifest::{Kind, Manifest, ResolvedTask};
use anyhow::{Context, Result, bail, ensure};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tar::{Archive, Builder, Header};

const APP: &str = "cargo-impact-map";
const LICENSE: &str = "MIT OR Apache-2.0";
const HELP: &str = "cargo xtask impact-app [--out DIR]
  Verify the standalone source and host binary archives. With --out, save both
  verified files without replacing existing attachments. Never installs or publishes.";

// Do not ship arbitrary files left by a previous build, raw metadata captures
// or experimental output. Archive order and modes are checkout-independent.
const FILES: &[&str] = &[
    ".cargo/config.toml",
    "Cargo.lock",
    "Cargo.toml",
    "LICENSE-APACHE",
    "LICENSE-MIT",
    "README.md",
    "rust-toolchain.toml",
    "xtask/Cargo.toml",
    "xtask/src/main.rs",
    "src/main.rs",
    "src/error.rs",
    "src/metadata.rs",
    "src/delta.rs",
    "tests/cli.rs",
    "examples/compact.rs",
    "examples/verify.rs",
    "examples/verify/diff.rs",
    "examples/verify/graph.rs",
    "examples/SOURCES.md",
    "examples/cargo-binutils-0.4.0.metadata.json",
    "examples/cargo-deny.map.json",
    "examples/getrandom-impact.json",
    "evidence/checks.json",
    "evidence/comparisons.json",
    "evidence/tame-index.diff.json",
    "evidence/cargo-deny-0.20.2-to-0.21.0.diff.json",
    "evidence/cargo-deny-0.22.1-to-0.22.2.diff.json",
    "evidence/cargo-deny-0.22.2-to-0.22.3.diff.json",
    "evidence/cargo-deny-0.22.2-to-0.22.3.linux.diff.json",
];

const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";

// Strip the development path only in the standalone attachment. Keep the
// locked dependency graph and let Cargo verify it again after extraction.
fn standalone_input(file: &Path, bytes: Vec<u8>, version: &str, checksum: &str) -> Result<Vec<u8>> {
    let mut table: toml::Table = match file.to_str() {
        Some("Cargo.toml" | "Cargo.lock") => std::str::from_utf8(&bytes)?.parse()?,
        _ => return Ok(bytes),
    };
    if file == Path::new("Cargo.toml") {
        let graph = table
            .get_mut("dependencies")
            .and_then(|v| v.get_mut("meros-graph"))
            .and_then(toml::Value::as_table_mut)
            .context("missing graph dependency")?;
        ensure!(
            graph.remove("path").as_ref().and_then(toml::Value::as_str)
                == Some("../meros-proto/graph")
                && graph.get("version").and_then(toml::Value::as_str)
                    == Some(format!("={version}").as_str()),
            "expected an exact in-tree graph dependency"
        );
    } else {
        let mut graphs = table
            .get_mut("package")
            .and_then(toml::Value::as_array_mut)
            .context("missing locked packages")?
            .iter_mut()
            .filter(|p| p.get("name").and_then(toml::Value::as_str) == Some("meros-graph"));
        let graph = graphs
            .next()
            .and_then(toml::Value::as_table_mut)
            .context("missing locked graph")?;
        ensure!(
            graphs.next().is_none()
                && graph.get("version").and_then(toml::Value::as_str) == Some(version)
                && !graph.contains_key("source")
                && !graph.contains_key("checksum"),
            "expected one local graph in development lock"
        );
        graph.insert("source".into(), REGISTRY.into());
        graph.insert("checksum".into(), checksum.into());
    }
    Ok(toml::to_string(&table)?.into_bytes())
}

fn pack(
    dir: &Path,
    name: &str,
    binary: Option<&Path>,
    graph: Option<(&str, &str)>,
) -> Result<Vec<u8>> {
    let mut files = Vec::new();
    if let Some(bin) = binary {
        for file in ["LICENSE-APACHE", "LICENSE-MIT", "README.md"] {
            files.push((dir.join(file), false));
        }
        files.push((bin.to_owned(), true));
    } else {
        files.extend(FILES.iter().map(|file| (dir.join(file), false)));
        for version in ["0.20.2", "0.21.0", "0.22.0", "0.22.1", "0.22.2", "0.22.3"] {
            for platform in ["", "-linux"] {
                files.push((
                    dir.join(format!(
                        "examples/cargo-deny-{version}{platform}.metadata.json"
                    )),
                    false,
                ));
            }
        }
    }
    let mut tar = Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    for (path, executable) in files {
        ensure!(
            path.canonicalize()
                .with_context(|| format!("missing {path:?}"))?
                == path
                && path.is_file(),
            "expected regular archive input: {path:?}"
        );
        let relative = if executable {
            Path::new(path.file_name().unwrap())
        } else {
            path.strip_prefix(dir)?
        };
        let mut bytes = fs::read(&path)?;
        if let Some((version, checksum)) = graph {
            bytes = standalone_input(relative, bytes, version, checksum)?;
        }
        let mut header = Header::new_gnu();
        header.set_mode(if executable { 0o755 } else { 0o644 });
        header.set_size(bytes.len() as u64);
        header.set_mtime(0);
        header.set_cksum();
        tar.append_data(&mut header, Path::new(name).join(relative), &bytes[..])?;
    }
    Ok(tar.into_inner()?.finish()?)
}

fn check(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().with_context(|| format!("{cmd:?}"))?;
    ensure!(status.success(), "{cmd:?} failed ({status})");
    Ok(())
}

fn output(cmd: &mut Command) -> Result<Vec<u8>> {
    let out = cmd
        .stderr(Stdio::inherit())
        .output()
        .with_context(|| format!("{cmd:?}"))?;
    ensure!(out.status.success(), "{cmd:?} failed ({})", out.status);
    Ok(out.stdout)
}

fn package_version(app: &Path) -> Result<String> {
    let manifest: toml::Value = toml::from_str(&fs::read_to_string(app.join("Cargo.toml"))?)?;
    let package = manifest.get("package").context("missing [package]")?;
    ensure!(
        package.get("name").and_then(toml::Value::as_str) == Some(APP)
            && package.get("publish").and_then(toml::Value::as_bool) == Some(false)
            && package
                .get("license")
                .and_then(|v| v.get("workspace"))
                .and_then(toml::Value::as_bool)
                == Some(true)
            && manifest
                .get("workspace")
                .and_then(|v| v.get("package"))
                .and_then(|v| v.get("license"))
                .and_then(toml::Value::as_str)
                == Some(LICENSE),
        "expected standalone, dual-licensed {APP}"
    );
    let version = package
        .get("version")
        .and_then(toml::Value::as_str)
        .context("missing version")?;
    ensure!(
        !version.is_empty()
            && version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+')),
        "invalid version"
    );
    Ok(version.into())
}

fn check_workspace(app: &Path, metadata: &serde_json::Value) -> Result<()> {
    let members = metadata["workspace_members"]
        .as_array()
        .context("missing workspace members")?;
    let packages = metadata["packages"]
        .as_array()
        .context("missing packages")?;
    ensure!(
        members.len() == 2 && metadata["workspace_root"].as_str().map(Path::new) == Some(app),
        "expected a standalone workspace with the app and its xtask"
    );
    for (name, manifest) in [
        (APP, "Cargo.toml"),
        ("cargo-impact-map-xtask", "xtask/Cargo.toml"),
    ] {
        let pkg = packages
            .iter()
            .find(|p| p["name"] == name && members.contains(&p["id"]))
            .with_context(|| format!("missing workspace member {name}"))?;
        ensure!(
            pkg["manifest_path"].as_str().map(Path::new) == Some(app.join(manifest).as_path())
                && pkg["source"].is_null()
                && pkg["publish"] == serde_json::json!([])
                && pkg["license"] == LICENSE,
            "expected local, unpublished, dual-licensed {name}"
        );
        if name == APP {
            ensure!(
                metadata["workspace_default_members"] == serde_json::json!([pkg["id"]]),
                "the app must be the only default member"
            );
        }
    }
    ensure!(
        packages
            .iter()
            .all(|p| members.contains(&p["id"]) || p["source"] == REGISTRY),
        "expected only crates.io dependencies outside the two workspace members"
    );
    let mut graphs = packages.iter().filter(|p| p["name"] == "meros-graph");
    let graph = graphs.next().context("missing registry meros-graph")?;
    ensure!(
        graphs.next().is_none(),
        "expected a single registry meros-graph"
    );
    println!(
        "standalone {APP} uses meros-graph {} from crates.io",
        graph["version"]
    );
    Ok(())
}

fn build(app: &Path, target: &Path, host: &str) -> Result<PathBuf> {
    // Paths can appear in panic locations even with debug symbols disabled.
    let mut paths = vec![(app.to_owned(), "/src"), (target.to_owned(), "/target")];
    for (key, prefix) in [
        ("HOME", "/build/user"),
        ("USERPROFILE", "/build/user"),
        ("CARGO_HOME", "/cargo"),
        ("RUSTUP_HOME", "/rustup"),
    ] {
        if let Some(dir) = env::var_os(key).map(PathBuf::from)
            && dir.is_absolute()
            && dir.parent().is_some()
        {
            paths.push((dir, prefix));
        }
    }
    let mut flags = env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_else(|_| {
        env::var("RUSTFLAGS")
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("\x1f")
    });
    for (path, prefix) in &paths {
        if !flags.is_empty() {
            flags.push('\x1f');
        }
        flags.push_str(&format!("--remap-path-prefix={}={prefix}", path.display()));
    }
    let cargo = |op: &str| {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(app)
            .env("CARGO_TARGET_DIR", target)
            .env("CARGO_ENCODED_RUSTFLAGS", &flags)
            .arg(op);
        cmd
    };
    let metadata: serde_json::Value = serde_json::from_slice(&output(cargo("metadata").args([
        "--locked",
        "--format-version",
        "1",
    ]))?)?;
    check_workspace(app, &metadata)?;
    check(cargo("xtask").arg("check"))?;
    check(cargo("build").args([
        "--locked",
        "--release",
        "--package",
        APP,
        "--bins",
        "--examples",
        "--target",
        host,
    ]))?;
    let tools = target.join(host).join("release");
    let bytes = fs::read(tools.join(format!("{APP}{}", env::consts::EXE_SUFFIX)))?;
    for (path, _) in paths {
        let path = path.as_os_str().as_encoded_bytes();
        ensure!(
            !bytes.windows(path.len()).any(|s| s == path),
            "binary contains a local source or build path"
        );
    }
    Ok(tools)
}

fn verify(
    root: &Path,
    app: &Path,
    bin: &Path,
    tools: &Path,
    work: &Path,
    version: &str,
) -> Result<()> {
    let bin_dir = bin.parent().context("missing bin directory")?;
    let expected = format!("{APP} {version}\n").into_bytes();
    // Cargo searches CARGO_HOME/bin before PATH. Isolate both, including
    // any aliases, so an installed copy cannot accidentally pass the test.
    let source = app.join("examples/cargo-deny-0.22.3.metadata.json");
    let snapshot = fs::read(app.join("examples/cargo-deny.map.json"))?;
    for via_cargo in [false, true] {
        let command = || {
            let mut cmd = if via_cargo {
                let mut cargo = Command::new(env!("CARGO"));
                cargo
                    .env("CARGO_HOME", work.join("empty-cargo-home"))
                    .env_remove("CARGO_ALIAS_IMPACT_MAP")
                    .arg("impact-map");
                cargo
            } else {
                Command::new(bin)
            };
            cmd.current_dir(work).env("PATH", bin_dir);
            cmd
        };
        ensure!(
            output(command().arg("--version"))? == expected
                && output(command().arg("export").stdin(fs::File::open(&source)?))? == snapshot,
            "wrong version or export from {:?}",
            command()
        );
    }
    let verifier = tools
        .join("examples")
        .join(format!("verify{}", env::consts::EXE_SUFFIX));
    check(Command::new(verifier).current_dir(work).arg(bin))?;
    // Another Cargo invocation can replace the running xtask on disk.
    // Resolve both checks here, without relaunching the executable by path.
    let steps =
        graph_checks(&Manifest::load(&root.join("xtask/tasks.toml")).map_err(anyhow::Error::msg)?)?;
    crate::runner::execute_with_env(
        root,
        &steps,
        false,
        &[
            ("CARGO_IMPACT_MAP_BIN", bin.as_os_str()),
            ("CARGO_IMPACT_MAP_DIR", app.as_os_str()),
        ],
    )
    .map_err(anyhow::Error::msg)
}

fn graph_checks(manifest: &Manifest) -> Result<Vec<ResolvedTask>> {
    let steps = manifest
        .resolve_tasks(&["graph-impact".into(), "graph-diff".into()])
        .map_err(anyhow::Error::msg)?;
    ensure!(
        steps.iter().all(|step| step.task.kind == Kind::Smoke),
        "expected graph smoke checks"
    );
    Ok(steps)
}

pub fn run(root: &Path, args: &[String]) -> Result<()> {
    let out = match args {
        [] => None,
        [flag] if matches!(flag.as_str(), "--help" | "-h") => {
            println!("{HELP}");
            return Ok(());
        }
        [flag, path] if flag == "--out" && !path.is_empty() && !path.starts_with('-') => {
            Some(root.join(path))
        }
        _ => bail!("usage: {HELP}"),
    };
    let host_info = String::from_utf8(output(Command::new("rustc").arg("-vV"))?)?;
    let host = host_info
        .lines()
        .find_map(|s| s.strip_prefix("host: "))
        .context("missing rustc host")?;
    let source = root.join("tools").join(APP).canonicalize()?;
    let version = package_version(&source)?;
    let name = format!("{APP}-{version}");
    let release = format!("{name}-{host}");
    if let Some(out) = &out {
        for stem in [&name, &release] {
            ensure!(
                !out.join(format!("{stem}.tar.gz")).try_exists()?,
                "refusing to overwrite {stem}.tar.gz"
            );
        }
    }
    let scratch = tempfile::tempdir()?;
    let work = scratch.path().canonicalize()?;
    let target = match env::var_os("CARGO_TARGET_DIR") {
        Some(dir) => tempfile::tempdir_in(root.join(dir))?,
        None => tempfile::tempdir_in(&work)?,
    };
    let graph = super::publishable_members(root)
        .map_err(anyhow::Error::msg)?
        .into_iter()
        .find(|pkg| pkg.name == "meros-graph")
        .context("missing graph crate")?;
    let checksum = super::published_audit::verified_graph_checksum(&graph).with_context(|| {
        format!(
            "standalone release requires published meros-graph {} and matching cached sources",
            graph.version
        )
    })?;
    let archive = pack(&source, &name, None, Some((&graph.version, &checksum)))?;
    Archive::new(GzDecoder::new(&archive[..])).unpack(&work)?;
    let app = work.join(&name);
    let tools = build(&app, &target.path().canonicalize()?, host)?;
    let exe = format!("{APP}{}", env::consts::EXE_SUFFIX);
    let binary = pack(&app, &release, Some(&tools.join(&exe)), None)?;
    Archive::new(GzDecoder::new(&binary[..])).unpack(&work)?;
    verify(
        root,
        &app,
        &work.join(&release).join(exe),
        &tools,
        &work,
        &version,
    )?;
    if let Some(out) = out {
        fs::create_dir_all(&out)?;
        for (name, bytes) in [(name, archive), (release, binary)] {
            let path = out.join(format!("{name}.tar.gz"));
            let mut file = tempfile::NamedTempFile::new_in(&out)?;
            file.write_all(&bytes)?;
            file.persist_noclobber(&path)?;
            println!("verified {}", path.display());
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_conversion_requires_the_exact_local_source() -> Result<()> {
        let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/cargo-impact-map");
        let version: toml::Table =
            fs::read_to_string(app.join("../meros-proto/graph/Cargo.toml"))?.parse()?;
        let version = version["package"]["version"].as_str().unwrap();
        let checksum = "a".repeat(64);
        for file in ["Cargo.toml", "Cargo.lock"] {
            let data = fs::read(app.join(file))?;
            let convert = |input, v| standalone_input(Path::new(file), input, v, &checksum);
            assert!(convert(data.clone(), "99.0.0").is_err());
            let output = convert(data, version)?;
            let table: toml::Table = std::str::from_utf8(&output)?.parse()?;
            if file == "Cargo.toml" {
                assert!(table["dependencies"]["meros-graph"].get("path").is_none());
            } else {
                let graph = table["package"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|p| p["name"].as_str() == Some("meros-graph"))
                    .unwrap();
                assert_eq!(graph["source"].as_str(), Some(REGISTRY));
                assert_eq!(graph["checksum"].as_str(), Some(checksum.as_str()));
            }
            assert!(convert(output, version).is_err());
        }
        Ok(())
    }

    #[test]
    fn validate_both_graph_checks_before_execution() {
        let mut manifest: Manifest = toml::from_str(include_str!("../../tasks.toml")).unwrap();
        assert_eq!(graph_checks(&manifest).unwrap().len(), 2);
        manifest.tasks.get_mut("graph-diff").unwrap().kind = Kind::Bench;
        assert!(graph_checks(&manifest).is_err());
        manifest.tasks.remove("graph-diff");
        assert!(graph_checks(&manifest).is_err());
    }

    #[test]
    fn reject_invalid_options_before_reading_or_writing_files() {
        let tmp = tempfile::tempdir().unwrap();
        for args in [vec!["--out"], vec!["--out", "--out"], vec!["--unknown"]] {
            let args = args.into_iter().map(String::from).collect::<Vec<_>>();
            assert!(
                run(tmp.path(), &args)
                    .unwrap_err()
                    .to_string()
                    .starts_with("usage:")
            );
        }
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }
}
