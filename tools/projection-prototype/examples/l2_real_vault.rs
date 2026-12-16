//! End-to-end L2 validation over a real mcbtodo Vault.
//!
//! Requirements:
//!   - `MCBTODO_BIN`: path to a built mcbtodo CLI with `projection export`
//!     (falls back to `mcbtodo` on PATH)
//!   - `VAULT_SRC`: a real mcbtodo Markdown Vault directory to copy/mutate
//!     (defaults to `tests/fixtures/projection-vault`)
//!   - `L2_WORKDIR`: optional work directory (otherwise a temporary directory)
//!
//! The consumer depends only on crates.io `meros-core = "0.3.0"`; this example
//! is Rust-native and invokes the external exporter only through a subprocess.

use std::env;
use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use projection_prototype::{
    ImportOutcome, ProjectionConsumer, StateFormat, load_state_dir_with_info,
};
use serde_json::json;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> Result<()> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mcbtodo = find_mcbtodo()?;
    let vault_src = env::var_os("VAULT_SRC")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            manifest_dir
                .join("tests")
                .join("fixtures")
                .join("projection-vault")
        });
    if !vault_src.is_dir() {
        return Err(format!("VAULT_SRC is not a directory: {}", vault_src.display()).into());
    }
    let work = env::var_os("L2_WORKDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            env::temp_dir().join(format!("projection-l2-{}-{nonce}", std::process::id()))
        });
    fs::create_dir_all(&work)?;
    println!("work_dir={}", work.display());

    let vault = work.join("vault");
    copy_dir(&vault_src, &vault)?;
    let snap1 = work.join("snap1");
    let snap2 = work.join("snap2");
    let state = work.join("state");
    let state_json = work.join("state-json");
    let state_csr = work.join("state-csr");

    println!("== export snapshot 1 from real Vault ==");
    export_snapshot(&mcbtodo, &vault, &snap1, "2026-11-20T00:00:00Z")?;

    let checked = ProjectionConsumer::check_snapshot_dir(&snap1)?;
    println!(
        "== snapshot check == entities={} snapshot_id={}",
        checked.records.len(),
        checked.manifest.snapshot_id
    );

    let mut consumer = ProjectionConsumer::new();
    let imported = consumer.import_snapshot_dir(&snap1)?;
    println!(
        "== import snapshot 1 == outcome={}",
        outcome_label(&imported)
    );
    consumer.save_state_dir(&state, StateFormat::Csr)?;
    let mut recovered = load_state_dir_with_info(&state)?.consumer;
    println!(
        "== recover in a fresh state load == generation={:?} revision={} entities={}",
        recovered.generation(),
        recovered.revision(),
        recovered.summary().entity_count
    );

    println!("== mutate real Vault (changed work unit + added work unit) ==");
    mutate_vault(&vault)?;

    println!("== export snapshot 2 from mutated real Vault ==");
    export_snapshot(&mcbtodo, &vault, &snap2, "2026-11-21T00:00:00Z")?;

    let updated = recovered.update_snapshot_dir(&snap2)?;
    println!(
        "== incremental transactional update with snapshot 2 == outcome={}",
        outcome_label(&updated)
    );
    recovered.save_state_dir(&state, StateFormat::Csr)?;
    recovered.save_state_dir(&state_json, StateFormat::Json)?;
    recovered.save_state_dir(&state_csr, StateFormat::Csr)?;

    let (from_json, json_format) =
        load_state_dir_with_info(&state_json).map(|loaded| (loaded.consumer, loaded.format))?;
    let (from_csr, csr_format) =
        load_state_dir_with_info(&state_csr).map(|loaded| (loaded.consumer, loaded.format))?;
    if json_format != StateFormat::Json || csr_format != StateFormat::Csr {
        return Err("state format round-trip mismatch".into());
    }
    let json_graph = from_json.work_unit_graph()?;
    let csr_graph = from_csr.work_unit_graph()?;
    if json_graph != csr_graph {
        return Err("JSON and CSR recovery graph mismatch".into());
    }
    if from_json.generation() != Some(2) || from_csr.generation() != Some(2) {
        return Err("expected recovered generation 2".into());
    }
    if json_graph.order.last().map(String::as_str) != Some("30000000-0000-4000-8000-000000000003") {
        return Err("new work unit missing from recovered dependency order".into());
    }
    println!(
        "== recover both exports == json/csr parity ok; order={:?}",
        json_graph.order
    );

    let drift = from_csr.detect_drift(&vault)?;
    if !drift.clean {
        return Err("drift expected clean after snapshot 2".into());
    }
    println!(
        "== drift check clean == checked_sources={}",
        drift.checked_sources
    );

    let project_path = vault.join("projects/demo/project.md");
    let original_project = fs::read_to_string(&project_path)?;
    fs::write(
        &project_path,
        format!("{original_project}\n<!-- drift -->\n"),
    )?;
    let drifted = from_csr.detect_drift(&vault)?;
    if drifted.clean || drifted.changed != vec!["projects/demo/project.md".to_owned()] {
        return Err("drift detection did not report project.md".into());
    }
    println!(
        "== drift detection after Vault mutation == changed={:?}",
        drifted.changed
    );
    fs::write(&project_path, &original_project)?;
    if !from_csr.detect_drift(&vault)?.clean {
        return Err("drift did not clear after restoring Vault".into());
    }
    println!("== drift cleared after restore == ok");

    println!(
        "{}",
        json!({
            "outcome": "l2_real_vault_ok",
            "work_dir": work.display().to_string(),
            "generation": from_csr.generation(),
            "revision": from_csr.revision(),
            "dependency_order": csr_graph.order,
            "entities": from_csr.summary().entity_count,
            "relations": from_csr.summary().relation_count,
            "drift_clean_after_restore": true,
        })
    );
    Ok(())
}

fn find_mcbtodo() -> Result<PathBuf> {
    if let Some(path) = env::var_os("MCBTODO_BIN") {
        let path = PathBuf::from(path);
        if is_executable(&path) {
            return Ok(path);
        }
        return Err(format!("MCBTODO_BIN is not executable: {}", path.display()).into());
    }
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let candidate = dir.join("mcbtodo");
            if is_executable(&candidate) {
                return Ok(candidate);
            }
        }
    }
    Err("set MCBTODO_BIN to an executable mcbtodo build with projection export".into())
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.is_file())
        .unwrap_or(false)
}

fn export_snapshot(mcbtodo: &Path, vault: &Path, output: &Path, observed_at: &str) -> Result<()> {
    if output.exists() {
        fs::remove_dir_all(output)?;
    }
    let output = Command::new(mcbtodo)
        .arg("projection")
        .arg("export")
        .arg("--vault")
        .arg(vault)
        .arg("--output")
        .arg(output)
        .arg("--observed-at")
        .arg(observed_at)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "mcbtodo projection export failed: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}

fn mutate_vault(vault: &Path) -> Result<()> {
    let implement = vault.join("projects/demo/units/implement.md");
    let original = fs::read_to_string(&implement)?;
    let mutated = original
        .replace("status: in_progress", "status: completed")
        .replace("priority: urgent", "priority: high")
        .replace(
            "depends_on: [30000000-0000-4000-8000-000000000001]",
            "depends_on: []",
        );
    if mutated == original {
        return Err("Vault mutation did not change implement.md".into());
    }
    fs::write(&implement, mutated)?;
    fs::write(
        vault.join("projects/demo/units/verify.md"),
        r#"---
schema: mcbtodo.work-unit/v1
id: 30000000-0000-4000-8000-000000000003
project_id: 10000000-0000-4000-8000-000000000001
parent_task_id: 02051d37-d7d9-4331-88f5-ce38a1a36f05
status: todo
priority: normal
estimated_minutes: 45
depends_on: [30000000-0000-4000-8000-000000000002]
tags: [verify]
---

# Verify Projection

New work unit added after the first export.
"#,
    )?;
    Ok(())
}

fn outcome_label(outcome: &ImportOutcome) -> &'static str {
    match outcome {
        ImportOutcome::Published(_) => "published",
        ImportOutcome::Replayed(_) => "replayed",
    }
}

fn copy_dir(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}
