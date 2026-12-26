use crate::commands;
use crate::manifest::{Kind, Manifest};
use crate::runner;
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: cargo xtask <help|list|doctor|quick|replay|candidates|impact-app|verify|ci|smoke|bench|docs|release-check|evidence|published-audit|run|profile> [options]";

pub fn run(args: &[String]) -> Result<(), String> {
    let Some(command) = args.first().map(String::as_str) else {
        print_help();
        return Ok(());
    };
    let rest = &args[1..];
    match command {
        "help" | "--help" | "-h" => {
            if !rest.is_empty() {
                return Err(format!("help accepts no arguments\n{USAGE}"));
            }
            print_help();
            Ok(())
        }
        "impact-app" => {
            commands::impact_app::run(&repository_root()?, rest).map_err(|e| format!("{e:#}"))
        }
        "list" => {
            if !rest.is_empty() {
                return Err(format!("list accepts no arguments\n{USAGE}"));
            }
            list()
        }
        "doctor" => {
            if !rest.is_empty() {
                return Err(format!("doctor accepts no arguments\n{USAGE}"));
            }
            let root = repository_root()?;
            commands::doctor::run(&root)
        }
        "quick" => execute_profile_command("quick", rest),
        "candidates" => {
            commands::candidates::run(&repository_root()?, rest).map_err(|e| format!("{e:#}"))
        }
        "replay" => {
            let root = repository_root()?;
            commands::replay::run(&root, &load_manifest(&root)?, rest)
        }
        "verify" | "ci" => execute_profile_command("ci", rest),
        "bench" => run_case(Kind::Bench, rest),
        "smoke" => run_case(Kind::Smoke, rest),
        "release-check" => execute_profile_command("release", rest),
        "docs" => execute_task_command("docs", rest),
        "evidence" => {
            let root = repository_root()?;
            commands::evidence::run(&root, rest)
        }
        "published-audit" => {
            let root = repository_root()?;
            commands::published_audit::run(&root, rest)
        }
        "run" => run_task(rest),
        "profile" => run_profile(rest),
        other => Err(format!(
            "unknown command before side effects: {other}\n{USAGE}"
        )),
    }
}

fn print_help() {
    println!("Meros Engineering Xtask");
    println!();
    println!("{USAGE}");
    println!();
    println!("Commands:");
    println!("  help                  Show this help");
    println!("  list                  List tasks, profiles, effects and argv (read-only)");
    println!("  doctor                Check repository root, manifest and Rust tools (read-only)");
    println!("  quick [--dry-run]     Run quick correctness checks");
    println!("  candidates --help     Compare locked vs local libraries in three consumers");
    println!(
        "  impact-app [--out DIR] Verify and optionally save standalone Cargo impact archives"
    );
    println!("  replay [--dry-run]    Check models, keys and recovery locally");
    println!("  replay --help         Include four independent checkouts and a baseline CLI");
    println!("  verify [--dry-run]    Run complete ci profile");
    println!("  ci [--dry-run]        Run complete ci profile (same as verify)");
    println!("  docs [--dry-run]      Run repository documentation check");
    println!("  evidence [--check|--write]");
    println!("                        Check or regenerate the verification plan and versions");
    println!("  published-audit [--versions-only] [--archive-dir PATH]");
    println!(
        "                        Audit crate versions/source archives against local Cargo cache"
    );
    println!("  bench <id> [--dry-run] Run one release benchmark (--list shows cases)");
    println!("  smoke <id> [--dry-run] Run one behavioral scenario (--list shows cases)");
    println!("  release-check [--dry-run]");
    println!("                        Run release profile (read-only/artifacts, never publishes)");
    println!("  run <task-id>... [--dry-run]");
    println!("  profile <name> [--dry-run]");
}

fn list() -> Result<(), String> {
    let root = repository_root()?;
    let manifest = load_manifest(&root)?;
    println!("tasks:");
    for (id, task) in &manifest.tasks {
        println!(
            "  {} {id} [{}] {}",
            task.kind.as_str(),
            task.effect.as_str(),
            task.description
        );
        println!("    {}", task.argv.join(" "));
    }
    println!("profiles:");
    for (name, profile) in &manifest.profiles {
        println!("  {name} {}", profile.description);
        let tasks = manifest.resolve_profile(name)?;
        println!(
            "    tasks: {}",
            tasks
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    Ok(())
}

fn parse_dry_run(args: &[String]) -> Result<(Vec<String>, bool), String> {
    let mut positional = Vec::new();
    let mut dry_run = false;
    for arg in args {
        if arg == "--dry-run" {
            if dry_run {
                return Err("duplicate option before side effects: --dry-run".to_string());
            }
            dry_run = true;
        } else if arg.starts_with('-') {
            return Err(format!("unknown option before side effects: {arg}"));
        } else {
            positional.push(arg.clone());
        }
    }
    Ok((positional, dry_run))
}

fn execute_profile_command(profile: &str, args: &[String]) -> Result<(), String> {
    let (positional, dry_run) = parse_dry_run(args)?;
    if !positional.is_empty() {
        return Err(format!(
            "unexpected argument(s) before side effects: {}",
            positional.join(" ")
        ));
    }
    let root = repository_root()?;
    let manifest = load_manifest(&root)?;
    runner::execute(&root, &manifest.resolve_profile(profile)?, dry_run)
}

fn run_case(kind: Kind, args: &[String]) -> Result<(), String> {
    let root = repository_root()?;
    let manifest = load_manifest(&root)?;
    if matches!(args, [flag] if matches!(flag.as_str(), "--list" | "--help" | "-h")) {
        println!("usage: cargo xtask {} <case> [--dry-run]", kind.as_str());
        for (id, task) in &manifest.tasks {
            if task.kind == kind {
                println!("  {id:<28} {}", task.description);
            }
        }
        return Ok(());
    }
    let (positional, dry_run) = parse_dry_run(args)?;
    let [id] = positional.as_slice() else {
        return Err(format!(
            "usage: cargo xtask {0} <case> [--dry-run]\nsee cargo xtask {0} --list",
            kind.as_str()
        ));
    };
    let steps = manifest.resolve_task(id)?;
    if steps[0].task.kind != kind {
        return Err(format!(
            "{id} is not a {} case; see cargo xtask list",
            kind.as_str()
        ));
    }
    runner::execute(&root, &steps, dry_run)
}

fn execute_task_command(task_id: &str, args: &[String]) -> Result<(), String> {
    let (positional, dry_run) = parse_dry_run(args)?;
    if !positional.is_empty() {
        return Err(format!(
            "unexpected argument(s) before side effects: {}",
            positional.join(" ")
        ));
    }
    let root = repository_root()?;
    let manifest = load_manifest(&root)?;
    let steps = manifest.resolve_task(task_id)?;
    runner::execute(&root, &steps, dry_run)
}

fn run_task(args: &[String]) -> Result<(), String> {
    let (positional, dry_run) = parse_dry_run(args)?;
    if positional.is_empty() {
        return Err(format!(
            "usage: cargo xtask run <task-id>... [--dry-run]\n{USAGE}"
        ));
    }
    let root = repository_root()?;
    let manifest = load_manifest(&root)?;
    let steps = manifest.resolve_tasks(&positional)?;
    runner::execute(&root, &steps, dry_run)
}

fn run_profile(args: &[String]) -> Result<(), String> {
    let (positional, dry_run) = parse_dry_run(args)?;
    if positional.len() != 1 {
        return Err(format!(
            "usage: cargo xtask profile <name> [--dry-run]\n{USAGE}"
        ));
    }
    let root = repository_root()?;
    let manifest = load_manifest(&root)?;
    runner::execute(&root, &manifest.resolve_profile(&positional[0])?, dry_run)
}

fn repository_root() -> Result<PathBuf, String> {
    let cwd = std::env::current_dir()
        .map_err(|error| format!("cannot determine current directory: {error}"))?;
    if cwd.join("Cargo.toml").is_file() && cwd.join("xtask/tasks.toml").is_file() {
        Ok(cwd)
    } else {
        Err(format!(
            "must run from repository root ({} lacks Cargo.toml or xtask/tasks.toml)",
            cwd.display()
        ))
    }
}

fn load_manifest(root: &Path) -> Result<Manifest, String> {
    Manifest::load(&root.join("xtask/tasks.toml"))
}
