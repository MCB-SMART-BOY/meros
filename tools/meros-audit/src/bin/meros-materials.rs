//! Trusted local collection. Only this binary executes Cargo or visits sources.
use meros_audit::{
    Basis, COMPONENTS, CONSUMER, Capture, DYNAMIC, Guard, Inputs, LIMIT, Result, SESSION, STORE,
    Selection, digest, read_routes, registry, route_component, trace_receipt,
};
use meros_proto::{read_object, write_json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
    process::{Command, ExitCode},
};
use walkdir::WalkDir;

const CONTROL: &str = "benchmarks/meros-equivalent-control/";
const ROUTE_TOOL: &str = "route_evidence";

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
    let library = registry::resolve(&root.join("Cargo.toml"))?;
    library.check_consumer(&root.join("tools/evidence-index/Cargo.toml"))?;
    if selection.includes_store() {
        library.check_consumer(&root.join(CONTROL).join("Cargo.toml"))?;
    }
    inventory(root, selection, library.files()?)
}

fn component(path: &str, selection: &Selection) -> Option<&'static str> {
    match path.strip_prefix("libmeros/") {
        Some(registry::SESSION) if selection.includes_routes() => Some(SESSION),
        Some(registry::DYNAMIC) if selection.includes_store() => Some(DYNAMIC),
        _ => COMPONENTS.iter().find_map(|&(name, prefix)| {
            let suffix = path.strip_prefix(prefix)?;
            (suffix == ".rs" || suffix.starts_with('/')).then_some(name)
        }),
    }
}

fn inventory(
    root: &Path,
    selection: &Selection,
    library: BTreeMap<String, String>,
) -> Result<Inputs> {
    let mut documents = BTreeMap::new();
    let mut originals = BTreeMap::new();
    let mut code = BTreeMap::new();
    let mut components = BTreeMap::new();
    if selection.extended_plan() {
        for name in selection.component_names() {
            components.insert(name, BTreeMap::new());
        }
    }
    for (path, hash) in library {
        component(&path, selection)
            .and_then(|name| components.get_mut(name))
            .unwrap_or(&mut code)
            .insert(path, hash);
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
        let consumer = selection.includes_store()
            && path.strip_prefix(CONTROL).is_some_and(|p| {
                matches!(
                    p,
                    "Cargo.toml" | "Cargo.lock" | "build.rs" | "examples/store_evidence.rs"
                ) || p.starts_with("src/")
                    || p.starts_with("examples/store_workload/")
            });
        let route = if selection.includes_routes() {
            path.strip_prefix(CONTROL).and_then(route_component)
        } else {
            None
        };
        let implementation = route.is_some()
            || consumer
            || matches!(
                path.as_str(),
                "Cargo.toml" | "Cargo.lock" | ".cargo/config.toml" | ".cargo/config"
            )
            || ([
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
            let group = if let Some(name) = route {
                components.get_mut(name)
            } else if consumer {
                components.get_mut(CONSUMER)
            } else {
                component(&path, selection).and_then(|name| components.get_mut(name))
            };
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
    let mut guard = None;
    let routes = if selection.includes_guard() {
        let (observed, routes) = Guard::discover(
            &invoke(ROUTE_TOOL, &["--inventory"])?,
            &fs::read(root.join("tools/meros-audit/routes.json"))?,
            &fs::read(root.join("tools/meros-audit/route-policy.json"))?,
        )?;
        guard = Some(observed);
        routes
    } else if selection.includes_routes() {
        selection
            .check_route_policy(&fs::read(root.join("tools/meros-audit/route-policy.json"))?)?;
        read_routes(fs::File::open(root.join("tools/meros-audit/routes.json"))?)?
    } else {
        BTreeMap::new()
    };
    if selection.includes_store() {
        selection.check_store_policy(&fs::read(root.join("tools/meros-audit/store.json"))?)?;
        for file in [
            "Cargo.toml",
            "Cargo.lock",
            "examples/store_evidence.rs",
            "examples/store_workload/workload.rs",
        ] {
            if !components
                .values()
                .any(|files| files.contains_key(&format!("{CONTROL}{file}")))
            {
                return Err(format!("missing Store consumer input: {file}").into());
            }
        }
    }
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
        guard,
        routes,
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

// Cargo and its child share stderr. Forward only bounded protocol fields,
// never compiler output, the command line, paths or the child's raw sources.
fn index_message(line: &[u8]) -> Option<serde_json::Value> {
    let mut msg: serde_json::Value = read_object(line, 1024).ok()?;
    let backup = msg
        .as_object_mut()?
        .remove("backup_warning")
        .and_then(index_fields);
    let mut event = index_fields(msg)?;
    if event["outcome"] == "error"
        && let Some(warning) = backup
        && warning["outcome"] == "warning"
        && warning["stage"] == "recover"
        && warning["action"] == "verify_backup"
    {
        event["backup_warning"] = warning;
    }
    Some(event)
}

fn index_fields(mut msg: serde_json::Value) -> Option<serde_json::Value> {
    let fields = msg.as_object_mut()?;
    fields.retain(|key, value| match key.as_str() {
        "outcome" => matches!(value.as_str(), Some("warning" | "error")),
        "file" => matches!(value.as_str(), Some("primary" | "backup")),
        "publication" => matches!(
            value.as_str(),
            Some("visible_sync_failed" | "published" | "unchanged")
        ),
        "stage" | "code" | "action" | "secondary" => value.as_str().is_some_and(|s| {
            (1..=64).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
        }),
        "generation" | "offset" | "record_index" | "document_index" | "link_index" => {
            value.is_u64()
        }
        _ => false,
    });
    ["outcome", "code", "stage", "action"]
        .iter()
        .all(|k| fields.contains_key(*k))
        .then_some(msg)
}

fn invoke(tool: &str, args: &[&str]) -> Result<Vec<u8>> {
    let mut cmd = Command::new("cargo");
    cmd.args(["run", "--locked", "-q", "--manifest-path"]);
    if tool == "meros-trace" {
        cmd.args(["tools/meros-audit/Cargo.toml", "--bin", "meros-trace"]);
    } else if matches!(tool, STORE | ROUTE_TOOL) {
        cmd.arg(format!("{CONTROL}Cargo.toml")).args([
            "--example",
            if tool == STORE {
                "store_evidence"
            } else {
                ROUTE_TOOL
            },
        ]);
    } else {
        cmd.arg(format!("tools/{tool}/Cargo.toml"));
    }
    let output = cmd.arg("--").args(args).output()?;
    if tool == "evidence-index" {
        for message in output
            .stderr
            .split(|b| *b == b'\n')
            .filter_map(index_message)
        {
            eprintln!("{tool}: {message}");
        }
    }
    if !output.status.success() {
        return Err(format!("{tool} failed ({})", output.status).into());
    }
    Ok(output.stdout)
}

fn collect(command: &str, label: Option<&str>, subset: Option<&str>) -> Result<()> {
    // Only the input-aware collector can issue observations for these slots.
    if label.is_some_and(|name| name.starts_with("history.")) && command != "capture-history" {
        return Err("history.* labels are reserved for capture-history".into());
    }
    if !Path::new("xtask/tasks.toml").is_file() {
        return Err("start at the Meros repository root".into());
    }
    let selection = match command {
        "capture" | "current" => Selection::load()?,
        "current-store" | "capture-store" | "verify-store" => Selection::integrated()?,
        "current-routes" | "capture-routes" | "verify-routes" => Selection::routed()?,
        "current-guard" | "capture-guard" | "verify-guard" | "capture-history" => {
            Selection::guarded()?
        }
        _ => Selection::extended()?,
    };
    let base = command == "capture73" || subset == Some("73") && selection.includes_store();
    let mut requested = if selection.extended_plan() && label.is_some() {
        match subset {
            Some("73") if selection.includes_store() => selection.requested(true, None)?,
            Some("76") if selection.includes_store() => {
                Selection::extended()?.requested(false, None)?
            }
            _ => selection.requested(base, subset)?,
        }
    } else {
        Vec::new()
    };
    let start = inputs(Path::new("."), &selection)?;
    if selection.includes_routes() && label.is_some() && subset.is_none() {
        requested.extend(start.routes.keys().cloned());
        requested.sort();
    }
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
    let mut receipt = None;
    let mut trace = None;
    let mut store = None;
    let mut routes = BTreeMap::new();
    if let Some(label) = label {
        let run = basis.run(label)?;
        let scope = &basis.inputs.requested;
        let tests = scope
            .iter()
            .filter(|id| id.as_str() != STORE && !basis.inputs.routes.contains_key(*id))
            .map(String::as_str)
            .collect::<Vec<_>>();
        if !selection.extended_plan() || !tests.is_empty() {
            let mode = if !selection.extended_plan() || base {
                "capture"
            } else {
                "capture76"
            };
            let ids = tests.join(",");
            let mut args = vec![mode, &run];
            if mode == "capture76" && subset.is_some() {
                args.push(&ids);
            }
            let start = std::time::Instant::now();
            let bytes = invoke("meros-evidence", &args)?;
            let ordinary = start.elapsed();
            receipt = Some(read_object(&bytes[..], 4 * 1024 * 1024)?);
            if selection.includes_guard() {
                let start = std::time::Instant::now();
                trace = Some(trace_receipt(&run, &invoke("meros-trace", &[&ids])?)?);
                if command == "capture-history" {
                    let trace_time = start.elapsed();
                    eprintln!(
                        "{}",
                        serde_json::json!({"label":label,"tests":tests.len(),
                        "ordinary_us":ordinary.as_micros(),"trace_us":trace_time.as_micros(),
                        "ordinary_bytes":serde_json::to_vec(&receipt)?.len(),
                        "trace_bytes":serde_json::to_vec(&trace)?.len()})
                    );
                }
            }
        }
        if scope.iter().any(|id| id == STORE) {
            let bytes = invoke(STORE, &[&run])?;
            store = Some(read_object(&bytes[..], 4 * 1024 * 1024)?);
        }
        for (caller, route) in &basis.inputs.routes {
            if scope.binary_search(caller).is_ok() {
                let bytes = invoke(ROUTE_TOOL, &[&run, caller, &route.engine, &route.path])?;
                routes.insert(caller.clone(), read_object(&bytes[..], 4 * 1024 * 1024)?);
            }
        }
    }
    let mut end = inputs(Path::new("."), &selection)?;
    end.requested.clone_from(&basis.inputs.requested);
    if basis.inputs != end {
        return Err("inputs changed during collection; discard this observation".into());
    }
    if let Some(label) = label {
        let capture = Capture {
            trace,
            basis,
            receipt,
            store,
            routes,
        };
        if matches!(command, "verify-store" | "verify-routes" | "verify-guard") {
            let report = meros_audit::assess_current(label, &capture)?;
            if let Some(hits) = report["guard"]["hits"].as_object() {
                println!(
                    "{} coverage rows, unregistered={} undeclared={}",
                    hits.len(),
                    report["guard"]["unregistered"],
                    report["guard"]["undeclared"]
                );
            }
            if report["complete"] != true {
                let mut callers = String::new();
                if let Some(routes) = report["routes"].as_object() {
                    for (caller, result) in routes {
                        callers.push_str(&format!(
                            " {caller}={} calls={}",
                            result["state"], result["observed"]["calls"]
                        ));
                    }
                }
                return Err(format!(
                    "Store audit failed: refresh={} review={} store={}{callers}",
                    report["refresh"], report["review"], report["store"]["state"]
                )
                .into());
            }
            println!(
                "{} tests, {} supported obligations, {} indexed reads matched",
                report["summary"]["valid_passes"],
                report["summary"]["supported"],
                report["store"]["observed"]["count"]
            );
            if let Some(callers) = report["routes"].as_object() {
                for (caller, result) in callers {
                    println!(
                        "{caller} {} via {} calls={}",
                        result["engine"], result["path"], result["observed"]["calls"]
                    );
                }
            }
            return Ok(());
        }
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
        [cmd, slot, input, batch, ids] if cmd == "capture-history" => (|| -> Result<()> {
            let label = meros_audit::history_label(slot.parse()?, input, batch.parse()?)?;
            if std::env::var("MEROS_TRIAL_INPUT").as_deref() != Ok(input.as_str()) {
                return Err("MEROS_TRIAL_INPUT must match the history slot".into());
            }
            collect(cmd, Some(&label), Some(ids))
        })(),
        [cmd] if matches!(cmd.as_str(), "current" | "current76" | "current-store" | "current-routes" | "current-guard") => collect(cmd, None, None),
        [cmd] if matches!(cmd.as_str(), "verify-store" | "verify-routes" | "verify-guard") => collect(cmd, Some("verify"), None),
        [cmd, label] if matches!(cmd.as_str(), "capture" | "capture73" | "capture76" | "capture-store" | "capture-routes" | "capture-guard") => {
            collect(cmd, Some(label), None)
        }
        [cmd, label, ids] if matches!(cmd.as_str(), "capture76" | "capture-store" | "capture-routes" | "capture-guard") => collect(cmd, Some(label), Some(ids)),
        _ => Err("usage: meros-materials capture-history SLOT INPUT BATCH IDS | capture|capture73|capture76 RUN [IDS for capture76] | capture-store|capture-routes|capture-guard RUN [73|76|IDS] | current|current76|current-store|current-routes|current-guard|verify-store|verify-routes|verify-guard".into()),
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
    fn index_messages_preserve_visibility_and_warnings_without_raw_stderr() {
        let log = br#"cargo local /private/SECRET
{"outcome":"warning","stage":"recover","code":"primary_missing","action":"verify_backup","generation":7,"raw":"SECRET"}
{"outcome":"error","stage":"write_output","action":"recover_and_compare","code":"flush_output","generation":8,"publication":"published","secondary":"cleanup_failed","file":"SECRET","backup_warning":{"outcome":"warning","stage":"recover","code":"truncated","action":"verify_backup","file":"primary","generation":7,"offset":7,"backup_warning":{"code":"SECRET"}}}
{"outcome":"error","code":"oops/SECRET","stage":"recover","action":"validate"}
{"outcome":"warning","stage":"recover","code":"normal","code":"SECRET","action":"check_usage"}"#;
        let events: Vec<_> = log
            .split(|b| *b == b'\n')
            .filter_map(index_message)
            .collect();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["generation"], 7);
        assert_eq!(events[0]["outcome"], "warning");
        assert_eq!(events[1]["publication"], "published");
        assert_eq!(events[1]["secondary"], "cleanup_failed");
        assert_eq!(events[1]["generation"], 8);
        let warning = &events[1]["backup_warning"];
        assert_eq!(warning["generation"], 7);
        assert_eq!(warning["file"], "primary");
        assert_eq!(warning["offset"], 7);
        assert!(warning.get("backup_warning").is_none());
        assert!(!format!("{events:?}").contains("SECRET"));
    }

    #[test]
    fn registry_modules_are_grouped_only_at_reviewed_boundaries() -> Result<()> {
        let routed = Selection::routed()?;
        let extended = Selection::extended()?;
        let session = "libmeros/src/transitive/session.rs";
        let dynamic = "libmeros/src/memory/dynamic.rs";
        assert_eq!(component(session, &routed), Some(SESSION));
        assert_eq!(
            component(session, &extended),
            Some("meros-derivation-transitive")
        );
        assert_eq!(component(dynamic, &routed), Some(DYNAMIC));
        for path in [
            dynamic,
            "libmeros/src/memory.rs",
            "libmeros/src/memory/store.rs",
        ] {
            assert_eq!(component(path, &extended), Some("meros-store-memory"));
        }
        for path in [
            "libmeros/src/memory_extra.rs",
            "libmeros/src/composition.rs",
            "libmeros/package-id",
            "Cargo.lock",
        ] {
            assert_eq!(component(path, &routed), None);
        }
        Ok(())
    }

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
        let read = || inventory(root, &selection, BTreeMap::new());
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
