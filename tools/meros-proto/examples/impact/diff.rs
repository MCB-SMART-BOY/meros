//! Check the standalone application's archived paired resolutions. Build
//! reverse closures from each side's original package IDs, never local IDs.
use super::{LIMIT, Resolution, Result, closure, invoke, read_object};
use serde_json::Value;
use std::{fs, path::PathBuf};

pub(super) fn check() -> Result<()> {
    let app = PathBuf::from(
        std::env::var_os("CARGO_IMPACT_MAP_DIR")
            .ok_or("point CARGO_IMPACT_MAP_DIR at the extracted cargo-impact-map 0.2.0 source")?,
    );
    for (old, new, platform, versions, retained) in [
        ("0.20.2", "0.21.0", "", 112, 129),
        ("0.22.1", "0.22.2", "", 21, 28),
        ("0.22.2", "0.22.3", "", 3, 14),
        ("0.22.2", "0.22.3", "-linux", 3, 3),
    ] {
        let mut pair = Vec::new();
        let mut inputs = Vec::new();
        for version in [old, new] {
            let source = fs::read(app.join(format!(
                "examples/cargo-deny-{version}{platform}.metadata.json"
            )))?;
            pair.extend(invoke(&["export"], &source)?);
            pair.push(b'\n');
            inputs.push(read_object::<Resolution>(&source[..], LIMIT)?);
        }
        let suffix = if platform.is_empty() { "" } else { ".linux" };
        let base = format!("cargo-deny-{old}-to-{new}{suffix}");
        let diff: Value = read_object(&invoke(&["diff"], &pair)?[..], LIMIT)?;
        let expected: Value = read_object(
            fs::File::open(app.join(format!("evidence/{base}.diff.json")))?,
            LIMIT,
        )?;
        if diff != expected
            || diff["contract"] != "cargo-impact-map/diff/1"
            || diff["packages"]["versions"].as_array().map(Vec::len) != Some(versions)
            || diff["impact"]["retained"].as_array().map(Vec::len) != Some(retained)
        {
            return Err(format!("unexpected dependency changes for {base}").into());
        }
        println!("{base} versions={versions} retained={retained}");
        if old == "0.22.2" && platform.is_empty() {
            for (version, counts) in [("0.61.2", [21, 10]), ("0.52.0", [6, 18])] {
                let focus = format!("windows-sys@{version}");
                let report: Value = read_object(&invoke(&["diff", &focus], &pair)?[..], LIMIT)?;
                for ((input, side), count) in inputs.iter().zip(["old", "new"]).zip(counts) {
                    let root = input
                        .packages
                        .iter()
                        .find(|p| p.name == "windows-sys" && p.version == version)
                        .ok_or("missing focus package")?;
                    let expected = closure(input, root, "impact")?;
                    if expected.len() != count
                        || report["focus"][side] != focus
                        || report["impact"][side] != serde_json::to_value(expected)?
                    {
                        return Err(format!("wrong reverse closure for {focus}/{side}").into());
                    }
                }
                println!("{focus} reverse={counts:?}");
            }
        }
    }
    Ok(())
}
