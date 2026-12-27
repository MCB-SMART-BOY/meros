//! Verify the locked application workspace, examples and selected executable.
use serde_json::Value;
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HELP: &str = "usage: cargo xtask check | verify";

fn cargo(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO"));
    cmd.current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap())
        .args(args);
    cmd
}

fn run(step: &str, cmd: &mut Command) -> Result<()> {
    let status = cmd.status()?;
    if !status.success() {
        return Err(format!("{step} failed ({status})").into());
    }
    Ok(())
}

fn check() -> Result<()> {
    run("fmt", &mut cargo(&["fmt", "--all", "--check"]))?;
    for (tool, options) in [
        ("clippy", &["--", "-D", "warnings"][..]),
        ("test", &["--release"][..]),
    ] {
        run(
            tool,
            cargo(&[
                tool,
                "--workspace",
                "--locked",
                "--all-targets",
                "--target",
                "host-tuple",
            ])
            .args(options),
        )?;
    }
    Ok(())
}

// Cargo can put the executables outside target/release, including when a
// target triple is specified. Accept only the two requested release targets.
fn executables(messages: &[u8]) -> Result<(PathBuf, PathBuf)> {
    let (mut app, mut verifier) = (None, None);
    for line in messages
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
    {
        let event: Value = serde_json::from_slice(line)?;
        if event["reason"] != "compiler-artifact" || event["profile"]["test"] != false {
            continue;
        }
        let target = &event["target"];
        let slot = match (target["kind"][0].as_str(), target["name"].as_str()) {
            (Some("bin"), Some("cargo-impact-map")) => &mut app,
            (Some("example"), Some("verify")) => &mut verifier,
            _ => continue,
        };
        let path = event["executable"]
            .as_str()
            .ok_or("missing executable path")?;
        if slot.replace(PathBuf::from(path)).is_some() {
            return Err("multiple executables for one target".into());
        }
    }
    Ok((
        app.ok_or("missing app")?,
        verifier.ok_or("missing verifier")?,
    ))
}

fn verify() -> Result<()> {
    let build = cargo(&[
        "build",
        "--locked",
        "--release",
        "--package",
        "cargo-impact-map",
        "--bins",
        "--examples",
        "--target",
        "host-tuple",
        "--message-format=json-render-diagnostics",
    ])
    .stderr(Stdio::inherit())
    .output()?;
    if !build.status.success() {
        return Err(format!("cargo build failed ({})", build.status).into());
    }
    let (app, verifier) = executables(&build.stdout)?;
    run("replay", Command::new(verifier).arg(app))
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [task] if task == "check" => check(),
        [task] if task == "verify" => check().and_then(|()| verify()),
        [flag] if flag == "-h" || flag == "--help" => {
            println!("{HELP}");
            Ok(())
        }
        _ => Err(HELP.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_only_unique_requested_executables() {
        let app = r#"{"reason":"compiler-artifact","profile":{"test":false},"target":{"kind":["bin"],"name":"cargo-impact-map"},"executable":"custom path/app"}"#;
        let verify = r#"{"reason":"compiler-artifact","profile":{"test":false},"target":{"kind":["example"],"name":"verify"},"executable":"dir/verify.exe"}"#;
        let test = app.replace("false", "true");
        let messages = format!("{test}\n{verify}\n{app}\n");
        assert_eq!(
            executables(messages.as_bytes()).unwrap(),
            ("custom path/app".into(), "dir/verify.exe".into())
        );
        assert!(executables(app.as_bytes()).is_err());
        assert!(executables(format!("{messages}{app}").as_bytes()).is_err());
    }
}
