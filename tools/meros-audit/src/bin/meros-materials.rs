//! Trusted local collection. Only this binary executes Cargo or visits sources.
use meros_audit::{Basis, COMPONENTS, Capture, Inputs, LIMIT, Result, Selection, digest};
use meros_proto::{read_object, write_json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
    process::{Command, ExitCode},
};
use walkdir::WalkDir;

fn foreign_script(file: &Path) -> bool {
    file.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "py" | "sh" | "bash" | "js" | "ts" | "mjs" | "cjs" | "ps1" | "nu"
            )
        })
}

fn inputs(root: &Path, selection: &Selection) -> Result<Inputs> {
    let mut documents = BTreeMap::new();
    let mut originals = BTreeMap::new();
    let mut code = BTreeMap::new();
    let mut components = BTreeMap::new();
    if selection.extended_plan() {
        for (name, _) in COMPONENTS {
            components.insert(name, BTreeMap::new());
        }
    }
    let mut metadata = BTreeMap::new();
    let mut tests = BTreeMap::new();
    let sources = selection.test_sources();
    // Hash maps of (path, content hash), including names so moves are visible.
    // The metadata test observes the document layout and module standards.
    // On the eight top-level frozen files it checks existence only.
    let root = root.canonicalize()?;
    let state = root.join(".agents/state");
    let target =
        std::env::var_os("CARGO_TARGET_DIR").and_then(|dir| root.join(dir).canonicalize().ok());
    let entries = WalkDir::new(&root).into_iter().filter_entry(|e| {
        e.path() != state
            && Some(e.path()) != target.as_deref()
            && !matches!(e.file_name().to_str(), Some("target" | ".git"))
    });
    for entry in entries {
        let entry = entry?;
        let file = entry.path();
        let relative = file
            .strip_prefix(&root)?
            .to_str()
            .ok_or("expected UTF-8 source paths")?;
        if cfg!(unix) && relative.contains('\\') {
            return Err("ambiguous source path".into());
        }
        let path = relative.replace('\\', "/");
        if entry.file_type().is_symlink() {
            return Err(format!("symlink in input tree: {path}").into());
        }
        if entry.file_type().is_dir() {
            if path.starts_with("docs/")
                || path.ends_with(".md")
                || matches!(
                    path.as_str(),
                    "apps/meros-repo-index"
                        | "rust-toolchain.toml"
                        | "crates/meros-core/examples/poc_knowledge.rs"
                )
            {
                metadata.insert(path, "directory".to_owned());
            }
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let markdown = path.ends_with(".md");
        let indexed = markdown && (path.starts_with("docs/") || path.starts_with("specs/"));
        let implementation = matches!(
            path.as_str(),
            "Cargo.toml" | "Cargo.lock" | ".cargo/config.toml" | ".cargo/config"
        ) || ([
            "crates/",
            "xtask/",
            "tools/evidence-index/",
            "tools/meros-evidence/",
            "tools/meros-proto/",
            "tools/meros-audit/",
        ]
        .iter()
        .any(|prefix| path.starts_with(prefix))
            && (path.ends_with("/Cargo.toml")
                || path.ends_with("/Cargo.lock")
                || path.contains("/src/")
                || path.ends_with("/build.rs")));
        let test = sources.contains(path.as_str());
        let meta = markdown
            || foreign_script(file)
            || path.ends_with("/Cargo.toml")
            || matches!(
                path.as_str(),
                "LICENSE-MIT"
                    | "xtask/tasks.toml"
                    | "apps/meros-repo-index"
                    | "LICENSE-APACHE"
                    | "specs/LICENSE"
                    | "docs/archive/pocs/poc_knowledge.rs"
                    | "rust-toolchain.toml"
                    | "crates/meros-core/examples/poc_knowledge.rs"
            );
        if !implementation && !test && !meta {
            continue;
        }
        let bytes = fs::read(file)?;
        let hash = digest(&bytes);
        if indexed {
            let text = selection.document_text(&path, &bytes);
            let version = if text.len() != bytes.len() {
                originals.insert(path.clone(), hash.clone());
                digest(text)
            } else {
                hash.clone()
            };
            documents.insert(path.clone(), version);
        }
        if implementation {
            let group = COMPONENTS
                .iter()
                .find(|(_, prefix)| path.starts_with(prefix))
                .and_then(|(name, _)| components.get_mut(name));
            group
                .unwrap_or(&mut code)
                .insert(path.clone(), hash.clone());
        }
        if test {
            tests.insert(path.clone(), hash.clone());
        }
        if meta {
            let presence =
                path.starts_with("specs/") && markdown && !path.ends_with("/standard.md");
            metadata.insert(path, if presence { "present".to_owned() } else { hash });
        }
    }
    let optional = |path: &str| {
        if selection.extended_plan() {
            fs::read(root.join(path))
        } else {
            Ok(Vec::new())
        }
    };
    let policy = selection.fingerprint(
        &fs::read(root.join("tools/meros-evidence/cases.json"))?,
        &fs::read(root.join("tools/meros-audit/obligations.json"))?,
        &optional("tools/meros-evidence/cases-extra.json")?,
        &optional("tools/meros-audit/plan76.json")?,
    );
    if policy != selection.policy_id() || tests.len() != sources.len() {
        return Err("rebuild the collector or restore the selected test sources and policy".into());
    }
    Ok(Inputs {
        originals,
        documents,
        tests,
        implementation: digest(&serde_json::to_vec(&code)?),
        metadata: digest(&serde_json::to_vec(&metadata)?),
        policy,
        components: components
            .into_iter()
            .map(|(name, files)| {
                if files.is_empty() {
                    return Err(format!("missing component: {name}").into());
                }
                Ok((name.to_owned(), digest(&serde_json::to_vec(&files)?)))
            })
            .collect::<Result<_>>()?,
        requested: Vec::new(),
    })
}

fn invoke(tool: &str, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("cargo")
        .args([
            "run",
            "--locked",
            "-q",
            "--manifest-path",
            &format!("tools/{tool}/Cargo.toml"),
            "--",
        ])
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(format!("{tool} failed: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(output.stdout)
}

fn collect(command: &str, label: Option<&str>, subset: Option<&str>) -> Result<()> {
    if !Path::new("xtask/tasks.toml").is_file() {
        return Err("start at the Meros repository root".into());
    }
    let selection = match command {
        "capture" | "current" => Selection::load()?,
        _ => Selection::extended()?,
    };
    let requested = if selection.extended_plan() && label.is_some() {
        selection.requested(command == "capture73", subset)?
    } else {
        Vec::new()
    };
    let start = inputs(Path::new("."), &selection)?;
    let temp = tempfile::tempdir()?;
    let state = temp.path().to_str().ok_or("expected UTF-8 state path")?;
    invoke(
        "evidence-index",
        &["update", "--root", ".", "--state", state],
    )?;
    let export = invoke(
        "evidence-index",
        &["export", "--root", ".", "--state", state],
    )?;
    let mut basis = Basis {
        inputs: start,
        index: read_object(&export[..], 16 * 1024 * 1024)?,
    };
    basis.inputs.requested = requested;
    basis.check(&selection)?;
    let receipt = if let Some(label) = label {
        let run = basis.run(label)?;
        let mut args = vec![
            if command == "capture76" {
                "capture76"
            } else {
                "capture"
            },
            &run,
        ];
        if let Some(ids) = subset {
            args.push(ids);
        }
        let bytes = invoke("meros-evidence", &args)?;
        Some((label, read_object(&bytes[..], 4 * 1024 * 1024)?))
    } else {
        None
    };
    let mut end = inputs(Path::new("."), &selection)?;
    end.requested.clone_from(&basis.inputs.requested);
    if basis.inputs != end {
        return Err("inputs changed during collection; discard this observation".into());
    }
    if let Some((label, receipt)) = receipt {
        let capture = Capture { basis, receipt };
        capture.check(label, &selection)?;
        write_json(io::stdout().lock(), &capture, LIMIT)?;
    } else {
        write_json(io::stdout().lock(), &basis, LIMIT)?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [cmd] if matches!(cmd.as_str(), "current" | "current76") => collect(cmd, None, None),
        [cmd, label] if matches!(cmd.as_str(), "capture" | "capture73" | "capture76") => {
            collect(cmd, Some(label), None)
        }
        [cmd, label, ids] if cmd == "capture76" => collect(cmd, Some(label), Some(ids)),
        _ => Err("usage: meros-materials capture|capture73|capture76 RUN [IDS for capture76] | current|current76".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("meros-materials: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_inputs_and_build_products_are_distinct() -> Result<()> {
        let selection = Selection::load()?;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let write = |path: &str, contents: &[u8]| -> io::Result<()> {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, contents)
        };
        write(
            "tools/meros-evidence/cases.json",
            include_bytes!("../../../meros-evidence/cases.json"),
        )?;
        write(
            "tools/meros-audit/obligations.json",
            include_bytes!("../../obligations.json"),
        )?;
        for path in selection.test_sources() {
            write(path, b"test")?;
        }
        let read = || inputs(root, &selection);
        let baseline = read()?;
        write("tools/example/target/generated.py", b"ignored")?;
        write(".agents/state/report.md", b"ignored")?;
        assert!(baseline == read()?);
        for path in [
            "xtask/tasks.toml",
            "example.Py",
            "LICENSE-MIT",
            "docs/changed.md",
        ] {
            write(path, b"fixture")?;
            let update = read()?;
            assert_ne!(baseline.metadata, update.metadata);
            assert_eq!(baseline.implementation, update.implementation);
            fs::remove_file(root.join(path))?;
        }
        fs::create_dir_all(root.join("apps/meros-repo-index"))?;
        assert_ne!(baseline.metadata, read()?.metadata);
        write("tools/meros-evidence/src/main.rs", b"change")?;
        assert_ne!(baseline.implementation, read()?.implementation);
        Ok(())
    }
}
