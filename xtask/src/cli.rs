use crate::commands;
use crate::manifest::Manifest;
use crate::runner;
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: cargo xtask <help|list|doctor|check|verify|ci|docs|benchmark|repo-index|release-check|run|profile> [options]";

pub fn run(args: &[String]) -> Result<(), String> {
    let Some(command) = args.first().map(String::as_str) else {
        print_help();
        return Ok(());
    };
    let rest = &args[1..];
    match command {
        "help" => {
            if !rest.is_empty() {
                return Err(format!("help accepts no arguments\n{USAGE}"));
            }
            print_help();
            Ok(())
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
        "check" => execute_profile_command("quick", rest),
        "verify" | "ci" => execute_profile_command("ci", rest),
        "benchmark" => execute_profile_command("performance", rest),
        "release-check" => execute_profile_command("release", rest),
        "docs" => execute_task_command("docs", rest),
        "repo-index" => repo_index(rest),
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
    println!("  help [--]             Show this help");
    println!("  list                  List tasks, profiles, effects and argv (read-only)");
    println!("  doctor                Check repository root, manifest and Rust tools (read-only)");
    println!("  check [--dry-run]     Run quick development profile");
    println!("  verify [--dry-run]    Run complete ci profile");
    println!("  ci [--dry-run]        Run complete ci profile (same as verify)");
    println!("  docs [--dry-run]      Run repository documentation check");
    println!("  benchmark [--dry-run] Run performance profile");
    println!("  repo-index <check|update> [--dry-run]");
    println!("                        Check or explicitly update repository index state");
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
        println!("  {id} [{}] {}", task.effect.as_str(), task.description);
        println!("    {}", task.argv.join(" "));
    }
    println!("profiles:");
    for (name, profile) in &manifest.profiles {
        println!("  {name} {}", profile.description);
        println!("    tasks: {}", profile.tasks.join(" "));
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
    commands::check::run_profile(&root, &manifest, profile, dry_run)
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

fn repo_index(args: &[String]) -> Result<(), String> {
    let (positional, dry_run) = parse_dry_run(args)?;
    if positional.len() != 1 {
        return Err(format!(
            "usage: cargo xtask repo-index <check|update> [--dry-run]\n{USAGE}"
        ));
    }
    let action = &positional[0];
    let root = repository_root()?;
    let manifest = load_manifest(&root)?;
    commands::repository::run(&root, &manifest, action, dry_run)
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
    commands::check::run_profile(&root, &manifest, &positional[0], dry_run)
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
