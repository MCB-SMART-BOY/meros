//! Compare runtime requests in a private checkout. Historical drivers that
//! mutate the former local implementation crates live at meros-preview-wave11.
use meros_audit::Result;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use walkdir::WalkDir;

#[path = "refresh/runtime.rs"]
mod runtime;

fn checkout(repo: &Path, dest: &Path) -> Result<()> {
    let target = env::var_os("CARGO_TARGET_DIR").and_then(|d| repo.join(d).canonicalize().ok());
    let state = repo.join(".agents/state");
    for entry in WalkDir::new(repo).into_iter().filter_entry(|e| {
        e.path() != state
            && Some(e.path()) != target.as_deref()
            && !matches!(e.file_name().to_str(), Some(".git" | "target"))
    }) {
        let entry = entry?;
        let path = entry.path();
        let dst = dest.join(path.strip_prefix(repo)?);
        if entry.file_type().is_dir() {
            fs::create_dir(&dst)?;
        } else if entry.file_type().is_file() {
            fs::copy(path, dst)?;
        } else {
            return Err(format!("unsupported source entry {}", path.display()).into());
        }
    }
    Ok(())
}

fn execute(cmd: &mut Command) -> Result<Vec<u8>> {
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(format!(
            "{cmd:?} failed ({})\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    Ok(out.stdout)
}

struct Lab {
    source: PathBuf,
    target: PathBuf,
    offline: PathBuf,
    out: PathBuf,
}
impl Lab {
    fn tool(&self, name: &str) -> Command {
        let mut command = Command::new(
            self.target
                .join("debug")
                .join(format!("{name}{}", env::consts::EXE_SUFFIX)),
        );
        command.env("CARGO_TARGET_DIR", &self.target);
        command
    }
}

const LEGACY: &str = "source mutation requires the former local implementation crates. Run the historical experiment in a checkout of tag meros-preview-wave11. Use --runtime for the current workspace.";

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let mut out = None;
    let mut runtime = false;
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--runtime") if !runtime => runtime = true,
            Some("--out") if out.is_none() => {
                out = Some(PathBuf::from(args.next().ok_or("missing output path")?));
            }
            Some(
                "--routes" | "--guard" | "--history" | "--reuse" | "--evolution" | "--historical",
            ) => {
                return Err(LEGACY.into());
            }
            _ => return Err("usage: refresh --runtime [--out NEW]".into()),
        }
    }
    if !runtime {
        return Err(LEGACY.into());
    }
    let repo = env::current_dir()?;
    if !repo.join("xtask/tasks.toml").is_file() {
        return Err("start at the Meros repository root".into());
    }
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    if root.starts_with(&repo) {
        return Err("use a temporary directory outside the repository".into());
    }
    let lab = Lab {
        source: root.join("source"),
        target: root.join("target"),
        offline: root.join("offline"),
        out: out.map_or_else(|| root.join("results"), |path| repo.join(path)),
    };
    fs::create_dir(&lab.out)?;
    fs::create_dir(&lab.offline)?;
    checkout(&repo, &lab.source)?;
    let library = meros_audit::registry::resolve(&repo.join("Cargo.toml"))?;
    checkout(&library.directory, &root.join("libmeros"))?;
    execute(
        Command::new("cargo")
            .current_dir(&lab.source)
            .args([
                "build",
                "--locked",
                "--quiet",
                "--bins",
                "--manifest-path",
                "tools/meros-audit/Cargo.toml",
                "--target-dir",
            ])
            .arg(&lab.target),
    )?;
    runtime::run(&lab)
}
