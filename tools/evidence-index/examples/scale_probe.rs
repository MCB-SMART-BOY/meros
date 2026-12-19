//! Release-runnable probe for repeated incremental updates and process RSS.
//!
//! Usage:
//!   cargo run --release --example scale_probe -- --root <repo> [--cycles 100]
//!   cargo run --release --example scale_probe -- --synthetic 500 [--cycles 100]
//!   cargo run --release --example scale_probe -- --stages --root <repo>
//!
//! Real mode copies Markdown files under `docs/` and `specs/` from `--root`
//! into a temporary working repository; synthetic mode generates a linked
//! Markdown tree. Each cycle edits one document and runs an incremental
//! `update_state_dir` without changing links. After the full query, time
//! 500 in-memory backlink lookups and up to 60 body-only `apply_scan` calls.
//! These run after memory sampling and leave the on-disk fixture untouched.
//! RSS is read from `/proc/self/status` (Linux).
//! With `--stages`, measure body edits, no-ops and link edits separately.
//! Fields ending in `_work` are the three components of `scan`.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use evidence_index::{
    EvidenceIndex, UpdateMode, UpdateOptions, fnv1a64, profile_update, recover_state_dir,
    scan_repo, update_state_dir,
};

const BACKLINK_LOOKUPS: usize = 500;

struct Options {
    root: PathBuf,
    cycles: usize,
    synthetic: Option<usize>,
    work_dir: Option<PathBuf>,
    stages: bool,
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        root: PathBuf::from("."),
        cycles: 100,
        synthetic: None,
        work_dir: None,
        stages: false,
    };
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| -> Result<String, String> {
            args.next()
                .ok_or_else(|| format!("{name} requires a value"))
        };
        match arg.as_str() {
            "--root" => options.root = PathBuf::from(value("--root")?),
            "--cycles" => {
                options.cycles = value("--cycles")?
                    .parse()
                    .map_err(|_| "--cycles must be a positive integer".to_owned())?;
            }
            "--synthetic" => {
                options.synthetic = Some(
                    value("--synthetic")?
                        .parse()
                        .map_err(|_| "--synthetic must be a positive integer".to_owned())?,
                );
            }
            "--work-dir" => options.work_dir = Some(PathBuf::from(value("--work-dir")?)),
            "--stages" => options.stages = true,
            "--help" | "-h" => return Err("help".to_owned()),
            other => return Err(format!("unexpected argument {other:?}")),
        }
    }
    if options.cycles == 0 {
        return Err("--cycles must be at least 1".into());
    }
    if options.synthetic == Some(0) {
        return Err("--synthetic must be at least 1".into());
    }
    Ok(options)
}

fn main() -> ExitCode {
    let options = match parse_args() {
        Ok(options) => options,
        Err(message) if message == "help" => {
            println!(
                "usage: scale_probe [--root <repo>] [--cycles N] [--synthetic N] [--work-dir <new-dir>] [--stages]"
            );
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(2);
        }
    };
    let auto_work = options.work_dir.is_none();
    let work_dir = options.work_dir.clone().unwrap_or_else(|| {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        env::temp_dir().join(format!(
            "evidence-index-scale-{}-{nanos}",
            std::process::id()
        ))
    });
    if let Err(error) = fs::create_dir(&work_dir) {
        eprintln!(
            "error: cannot create fresh work dir {}: {error}",
            work_dir.display()
        );
        return ExitCode::FAILURE;
    }
    let result = execute(&options, &work_dir);
    if auto_work {
        let _ = fs::remove_dir_all(&work_dir);
    }
    match result {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

fn execute(options: &Options, work_dir: &Path) -> Result<String, String> {
    let root = work_dir.join("repo");
    let state = work_dir.join("state");
    let (mode, documents) = match options.synthetic {
        Some(count) => {
            create_synthetic_repo(&root, count)?;
            ("synthetic", count)
        }
        None => {
            let copied = copy_markdown_scopes(&options.root, &root)?;
            if copied == 0 {
                return Err(format!(
                    "no Markdown files under docs/ or specs/ in {}",
                    options.root.display()
                ));
            }
            ("real", copied)
        }
    };
    let scanned = scan_repo(&root).map_err(|e| e.to_string())?;
    if scanned.is_empty() {
        return Err("temp repository has no indexed Markdown documents".into());
    }
    if options.stages {
        return stages(&root, &state, &scanned, options.cycles);
    }
    let paths: Vec<String> = scanned.into_iter().map(|doc| doc.path).collect();

    let initial_start = Instant::now();
    let fresh = update_state_dir(&state, &root).map_err(|e| e.to_string())?;
    let initial_ms = elapsed_ms(initial_start);
    if fresh.mode != UpdateMode::Fresh || fresh.documents != documents {
        return Err(format!(
            "unexpected fresh import: mode={:?} documents={} expected={documents}",
            fresh.mode, fresh.documents
        ));
    }
    let mut last_report = fresh;
    let mut generation = last_report.generation;
    let mut times = Vec::with_capacity(options.cycles);
    for cycle in 0..options.cycles {
        let target = &paths[cycle % paths.len()];
        let file = root.join(target);
        let mut content =
            fs::read_to_string(&file).map_err(|e| format!("read {}: {e}", file.display()))?;
        content.push_str(&format!("\n<!-- scale cycle {cycle} -->\n"));
        fs::write(&file, content).map_err(|e| format!("write {}: {e}", file.display()))?;
        let start = Instant::now();
        let report = update_state_dir(&state, &root).map_err(|e| e.to_string())?;
        let elapsed = elapsed_ms(start);
        if report.mode != UpdateMode::Incremental {
            return Err(format!(
                "cycle {cycle}: expected incremental, got {:?}",
                report.mode
            ));
        }
        if report.generation != generation + 1 {
            return Err(format!(
                "cycle {cycle}: expected generation {}, got {}",
                generation + 1,
                report.generation
            ));
        }
        if !report.updated.iter().any(|path| path == target) {
            return Err(format!("cycle {cycle}: {target} not reported updated"));
        }
        if report.relations_added() != 0
            || report.relations_removed() != 0
            || report.relations != last_report.relations
        {
            return Err(format!(
                "cycle {cycle}: editing only the body of {target} changed relations ({} -> {}, added {}, removed {})",
                last_report.relations,
                report.relations,
                report.relations_added(),
                report.relations_removed()
            ));
        }
        generation = report.generation;
        times.push(elapsed);
        last_report = report;
    }
    let noop_start = Instant::now();
    let noop = update_state_dir(&state, &root).map_err(|e| e.to_string())?;
    let noop_ms = elapsed_ms(noop_start);
    if noop.mode != UpdateMode::Noop || noop.generation != generation {
        return Err(format!(
            "expected noop at generation {generation}, got {:?} {}",
            noop.mode, noop.generation
        ));
    }
    let recover_start = Instant::now();
    let mut index = recover_state_dir(&state).map_err(|e| e.to_string())?;
    let recover_ms = elapsed_ms(recover_start);
    let query_start = Instant::now();
    let query = index.query(Some(&paths[0])).map_err(|e| e.to_string())?;
    let query_ms = elapsed_ms(query_start);
    if query.documents != documents || query.generation != generation {
        return Err("recovered query disagrees with update reports".into());
    }
    let total_ms: f64 = times.iter().sum();
    let avg_ms = total_ms / times.len() as f64;
    let min_ms = times.iter().copied().fold(f64::INFINITY, f64::min);
    let max_ms = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let state_bytes = directory_file_bytes(&state)?;
    let rss = proc_status_kib("VmRSS:").map_or_else(|| "null".to_owned(), |v| v.to_string());
    let hwm = proc_status_kib("VmHWM:").map_or_else(|| "null".to_owned(), |v| v.to_string());
    let backlinks_start = Instant::now();
    for i in 0..BACKLINK_LOOKUPS {
        let target = &paths[(i * 37) % paths.len()];
        let sources = index
            .backlinks(black_box(target))
            .map_err(|e| e.to_string())?;
        if options.synthetic.is_some() && sources.len() != usize::from(documents > 1) {
            return Err(format!("unexpected backlinks for {target}"));
        }
        black_box(sources);
    }
    let backlinks_avg_us = backlinks_start.elapsed().as_secs_f64() * 1e6 / BACKLINK_LOOKUPS as f64;
    let apply_scan_avg_ms = measure_apply_scan(&mut index, &root)?;
    Ok(format!(
        "{{\"outcome\":\"scale_probe\",\"mode\":\"{mode}\",\"documents\":{documents},\"cycles\":{},\"initial_update_ms\":{initial_ms:.3},\"incremental_total_ms\":{total_ms:.3},\"incremental_avg_ms\":{avg_ms:.3},\"incremental_min_ms\":{min_ms:.3},\"incremental_max_ms\":{max_ms:.3},\"noop_ms\":{noop_ms:.3},\"recover_ms\":{recover_ms:.3},\"query_ms\":{query_ms:.3},\"backlinks_avg_us\":{backlinks_avg_us:.3},\"apply_scan_avg_ms\":{apply_scan_avg_ms:.3},\"generation\":{},\"relations\":{},\"broken_links\":{},\"state_bytes\":{state_bytes},\"rss_kib\":{rss},\"hwm_kib\":{hwm}}}",
        options.cycles, last_report.generation, last_report.relations, last_report.broken_links,
    ))
}

// Every sample runs a complete update, including dropping its store. Source
// changes, report checks and the final recovery stay outside the timer.
fn stages(
    root: &Path,
    state: &Path,
    docs: &[evidence_index::EvidenceDocument],
    cycles: usize,
) -> Result<String, String> {
    let mut report = update_state_dir(state, root).map_err(|e| e.to_string())?;
    if report.mode != UpdateMode::Fresh || report.documents != docs.len() {
        return Err("unexpected initial import".into());
    }
    let sources: Vec<_> = docs
        .iter()
        .filter(|doc| {
            !doc.links.contains(&doc.path) && !doc.path.contains(['#', '?', '<', '>', '(', ')'])
        })
        .collect();
    if sources.is_empty() {
        return Err("link probe needs a document without an existing self-link or Markdown delimiters in its path".into());
    }
    let mut results = Vec::new();
    for scenario in ["body", "noop", "link"] {
        let mut times = BTreeMap::<&str, Duration>::new();
        let mut wall = Duration::ZERO;
        for cycle in 0..cycles {
            let path = if scenario == "link" {
                &sources[(cycle / 2) % sources.len()].path
            } else {
                &docs[cycle % docs.len()].path
            };
            let mut delta = (0, 0);
            if scenario != "noop" {
                let file = root.join(path);
                let mut content = fs::read(&file).map_err(|e| e.to_string())?;
                if scenario == "body" {
                    content
                        .extend_from_slice(format!("\n<!-- scale cycle {cycle} -->\n").as_bytes());
                } else {
                    // Toggle an existing document's self-link, even on a one-file tree.
                    let link = format!("\n[probe](</{path}>)\n");
                    if cycle % 2 == 1 {
                        content.truncate(
                            content
                                .strip_suffix(link.as_bytes())
                                .ok_or("probe link missing")?
                                .len(),
                        );
                        delta = (0, 1);
                    } else {
                        content.extend_from_slice(link.as_bytes());
                        delta = (1, 0);
                    }
                }
                fs::write(file, content).map_err(|e| e.to_string())?;
            }
            let start = Instant::now();
            let (next, sample) = profile_update(state, root).map_err(|e| e.to_string())?;
            wall += start.elapsed();
            for (name, duration) in sample {
                *times.entry(name).or_default() += duration;
            }
            let changed = scenario != "noop";
            let mode = if changed {
                UpdateMode::Incremental
            } else {
                UpdateMode::Noop
            };
            if next.mode != mode
                || next.generation != report.generation + u64::from(changed)
                || next.revision != report.revision + u64::from(changed)
                || !next.added.is_empty()
                || !next.removed.is_empty()
                || next.updated.len() != usize::from(changed)
                || (changed && next.updated[0] != *path)
                || (next.relations_added(), next.relations_removed()) != delta
                || next.relations + delta.1 != report.relations + delta.0
                || next.broken_links != report.broken_links
                || next.documents != report.documents
                || next.status_counts != report.status_counts
            {
                return Err(format!(
                    "unexpected {scenario} update at cycle {cycle}: {next:?}"
                ));
            }
            report = next;
        }
        times.insert("wall", wall);
        let values = times
            .into_iter()
            .map(|(name, duration)| {
                format!(
                    r#""{name}":{:.6}"#,
                    duration.as_secs_f64() * 1000.0 / cycles as f64
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        results.push(format!(r#""{scenario}":{{{values}}}"#));
    }
    let index = recover_state_dir(state).map_err(|e| e.to_string())?;
    if index.generation() != report.generation
        || index
            .documents()
            .map_err(|e| e.to_string())?
            .into_values()
            .collect::<Vec<_>>()
            != scan_repo(root).map_err(|e| e.to_string())?
    {
        return Err("recovered state disagrees with final scan".into());
    }
    Ok(format!(
        r#"{{"outcome":"stages","documents":{},"cycles":{cycles},"generation":{},"relations":{},"broken_links":{},"state_bytes":{},"avg_ms":{{{}}}}}"#,
        docs.len(),
        report.generation,
        report.relations,
        report.broken_links,
        directory_file_bytes(state)?,
        results.join(",")
    ))
}

// Keep file I/O, input preparation and the last validation outside the timer.
fn measure_apply_scan(index: &mut EvidenceIndex, root: &Path) -> Result<f64, String> {
    let mut docs = scan_repo(root).map_err(|e| e.to_string())?;
    let samples = docs.len().min(60);
    let mut total_ms = 0.0;
    for i in 1..=samples {
        let n = docs.len();
        let doc = &mut docs[i % n];
        let mut content = fs::read_to_string(root.join(&doc.path)).map_err(|e| e.to_string())?;
        content.push_str("\n<!-- changed -->\n");
        doc.digest = format!("fnv1a64:{:016x}", fnv1a64(content.as_bytes()));
        doc.bytes = content.len();
        doc.lines = content.lines().count();
        let scanned = docs.clone();
        let start = Instant::now();
        let report = index
            .apply_scan(root, scanned, &UpdateOptions::default())
            .map_err(|e| e.to_string())?;
        total_ms += elapsed_ms(start);
        if report.updated.len() != 1
            || report.relations_added() != 0
            || report.relations_removed() != 0
        {
            return Err(format!("unexpected changes in memory sample {i}"));
        }
    }
    index.validate().map_err(|e| e.to_string())?;
    Ok(total_ms / samples as f64)
}

fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn create_synthetic_repo(root: &Path, count: usize) -> Result<(), String> {
    let docs = root.join("docs");
    fs::create_dir_all(&docs).map_err(|e| format!("create {}: {e}", docs.display()))?;
    for index in 0..count {
        let path = docs.join(format!("doc-{index:05}.md"));
        let status = if index % 2 == 0 { "draft" } else { "active" };
        let content = if count > 1 {
            let next = (index + 1) % count;
            format!("# Synthetic document {index}\nStatus: {status}\n[next](doc-{next:05}.md)\n")
        } else {
            format!("# Synthetic document {index}\nStatus: {status}\n")
        };
        fs::write(&path, content).map_err(|e| format!("write {}: {e}", path.display()))?;
    }
    Ok(())
}

fn copy_markdown_scopes(source_root: &Path, dest_root: &Path) -> Result<usize, String> {
    let mut count = 0;
    for scope in ["docs", "specs"] {
        let source = source_root.join(scope);
        if !source.is_dir() {
            continue;
        }
        copy_markdown_dir(&source, &dest_root.join(scope), &mut count)?;
    }
    Ok(count)
}

fn copy_markdown_dir(source: &Path, dest: &Path, count: &mut usize) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("create {}: {e}", dest.display()))?;
    let entries = fs::read_dir(source).map_err(|e| format!("read {}: {e}", source.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read dir {}: {e}", source.display()))?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| format!("stat {}: {e}", path.display()))?;
        if file_type.is_dir() {
            copy_markdown_dir(&path, &dest.join(&name), count)?;
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "md") {
            let target = dest.join(&name);
            fs::copy(&path, &target)
                .map_err(|e| format!("copy {} to {}: {e}", path.display(), target.display()))?;
            *count += 1;
        }
    }
    Ok(())
}

fn directory_file_bytes(dir: &Path) -> Result<u64, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    let mut total = 0_u64;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read {}: {e}", dir.display()))?;
        let metadata = entry
            .metadata()
            .map_err(|e| format!("stat {}: {e}", entry.path().display()))?;
        if metadata.is_file() {
            total += metadata.len();
        }
    }
    Ok(total)
}

fn proc_status_kib(key: &str) -> Option<u64> {
    let text = fs::read_to_string("/proc/self/status").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            return rest.split_whitespace().next()?.parse().ok();
        }
    }
    None
}
