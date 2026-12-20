//! Collect first, select offline, then introduce faults. Never use an expected
//! failure or the full rerun as an input to the selector.
use super::{Lab, Result, execute, ids, probes};
use meros_audit::{HistoryPlan, SESSION, Selection, history_label};
use meros_proto::read_object;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::PathBuf, process::Command};

const INDEXED: &str = "meros-query-indexed";
pub(super) type Batch = (String, PathBuf);
type Outcomes = BTreeMap<String, String>;

fn gather(lab: &Lab, version: &str, plan: &HistoryPlan) -> Result<Vec<Batch>> {
    probes::install(lab, version)?;
    capture(lab, version, plan)
}

pub(super) fn capture(lab: &Lab, version: &str, plan: &HistoryPlan) -> Result<Vec<Batch>> {
    fs::write(
        lab.out.join(format!("{version}.json")),
        lab.collect(&["current-guard"])?,
    )?;
    capture_batches(lab, version, plan)
}

pub(super) fn capture_batches(lab: &Lab, version: &str, plan: &HistoryPlan) -> Result<Vec<Batch>> {
    let mut batches = Vec::new();
    let mut costs = Vec::new();
    for (i, input) in plan.inputs.iter().enumerate() {
        for (j, scope) in plan.batches.iter().enumerate() {
            let label = history_label(i + 1, input, j + 1)?;
            let path = lab.out.join(format!("{version}-{label}.json"));
            let output = lab
                .tool("meros-materials")
                .current_dir(&lab.source)
                .env("CARGO_TARGET_DIR", &lab.target)
                .env("MEROS_TRIAL_INPUT", input)
                .args([
                    "capture-history",
                    &(i + 1).to_string(),
                    input,
                    &(j + 1).to_string(),
                    &scope.join(","),
                ])
                .output()?;
            if !output.status.success() {
                return Err(format!(
                    "{version}/{label}: {}",
                    String::from_utf8_lossy(&output.stderr)
                )
                .into());
            }
            let cost: Value = serde_json::from_slice(&output.stderr)?;
            if cost["label"] != label || cost["tests"] != scope.len() {
                return Err("wrong timing scope".into());
            }
            println!("{version} {cost}");
            costs.push(cost);
            fs::write(&path, output.stdout)?;
            batches.push((label, path));
        }
    }
    fs::write(
        lab.out.join(format!("{version}-cost.json")),
        serde_json::to_vec_pretty(&costs)?,
    )?;
    Ok(batches)
}

fn decide(lab: &Lab, version: &str, report: &str, batches: &[Batch]) -> Result<Value> {
    let mut cmd = lab.tool("meros-audit");
    cmd.current_dir(&lab.offline)
        .env("PATH", "")
        .arg("history")
        .arg(lab.out.join(format!("{version}.json")))
        .arg(lab.out.join("plan.json"));
    for (label, path) in batches {
        cmd.arg(label).arg(path);
    }
    let bytes = execute(&mut cmd)?;
    fs::write(lab.out.join(format!("{report}.json")), &bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) fn rerun(
    lab: &Lab,
    component: &str,
    input: &str,
    policy: &str,
    tests: &[String],
) -> Result<Outcomes> {
    let run = format!("{component}.{input}.{policy}");
    execute_cases(lab, input, &run, &run, tests)
}

pub(super) fn execute_cases(
    lab: &Lab,
    input: &str,
    stem: &str,
    run: &str,
    tests: &[String],
) -> Result<Outcomes> {
    if tests.is_empty() {
        return Ok(Outcomes::new());
    }
    let mut cmd = Command::new("cargo");
    cmd.current_dir(&lab.source)
        .env("CARGO_TARGET_DIR", &lab.target)
        .env("MEROS_TRIAL_INPUT", input)
        .args([
            "run",
            "-q",
            "--locked",
            "--manifest-path",
            "tools/meros-evidence/Cargo.toml",
            "--",
            "capture76",
            run,
        ]);
    if tests.len() != 76 {
        cmd.arg(tests.join(","));
    }
    let bytes = execute(&mut cmd)?;
    fs::write(lab.out.join(format!("{stem}.json")), &bytes)?;
    Selection::extended()?.outcomes(&read_object(&bytes[..], 4 * 1024 * 1024)?, run, tests)
}

fn compare(lab: &Lab, plan: &HistoryPlan, choices: &Value) -> Result<()> {
    let all = ids(1..=76);
    let mut measurements = Vec::new();
    for component in [SESSION, INDEXED] {
        let (path, original) = probes::fault(lab, component)?;
        for input in &plan.inputs {
            let mut patches = Vec::new();
            for policy in ["declared", "latest", "union"] {
                let tests: Vec<String> =
                    serde_json::from_value(choices[component][policy].clone())?;
                let patch = rerun(lab, component, input, policy, &tests)?;
                patches.push((policy, tests, patch));
            }
            let full = rerun(lab, component, input, "full", &all)?;
            let failures: Vec<_> = full
                .iter()
                .filter(|(_, s)| s.as_str() != "pass")
                .map(|(id, _)| id.clone())
                .collect();
            if failures != probes::failures(component, input) {
                return Err(
                    format!("unexpected {component}/{input} full failures {failures:?}").into(),
                );
            }
            for (policy, tests, patch) in patches {
                // history() validated a passing observation for every cell.
                let mut merged: Outcomes =
                    all.iter().map(|id| (id.clone(), "pass".into())).collect();
                merged.extend(patch);
                let missed: Vec<_> = failures.iter().filter(|id| !tests.contains(id)).collect();
                let extra: Vec<_> = tests.iter().filter(|id| !failures.contains(id)).collect();
                if (merged == full) != missed.is_empty()
                    || policy == "union" && merged != full
                    || tests.iter().any(|id| merged[id] != full[id])
                {
                    return Err(format!("inconsistent {component}/{input}/{policy} rerun").into());
                }
                let row = json!({"component":component,"input":input,"policy":policy,"selected":tests,
                    "failures":failures,"missed":missed,"extra":extra,"equal":merged==full});
                println!("{row}");
                measurements.push(row);
            }
        }
        fs::write(path, original)?;
    }
    fs::write(
        lab.out.join("measurements.json"),
        serde_json::to_vec_pretty(&measurements)?,
    )?;
    Ok(())
}

pub(super) fn run(lab: &Lab) -> Result<()> {
    let plan = HistoryPlan {
        inputs: vec!["idle".into(), "session".into(), "indexed".into()],
        batches: vec![ids(1..=38), ids(39..=76)],
    };
    fs::write(lab.out.join("plan.json"), serde_json::to_vec_pretty(&plan)?)?;
    let old = gather(lab, "v1", &plan)?;
    let current = gather(lab, "v2", &plan)?;
    let first = decide(lab, "v1", "old", &old)?;
    let clean = decide(lab, "v2", "clean", &current)?;
    let mut late = current.clone();
    late.reverse();
    late.push(current[0].clone());
    late.extend(old);
    let merged = decide(lab, "v2", "merged", &late)?;
    if first["choices"][INDEXED]["union"] != json!(["c032"])
        || clean["choices"][INDEXED]["union"] != json!(["c039"])
        || clean["choices"][SESSION]["latest"] != json!(ids(35..=38))
        || clean["choices"][SESSION]["union"] != json!(ids(35..=39))
        || clean["choices"] != merged["choices"]
        || merged["missing"] != json!([])
        || merged["stale"].as_array().map(Vec::len) != Some(6)
    {
        return Err(format!("unexpected coverage history: {first} {merged}").into());
    }
    let missing = history_label(2, "session", 2)?;
    late.retain(|(label, path)| label != &missing || path != &current[3].1);
    let gap = decide(lab, "v2", "gap", &late)?;
    if gap["missing"] != json!([missing])
        || gap["choices"][SESSION]["union"] != json!(ids(35..=76))
        || gap["choices"][INDEXED]["union"] != json!(ids(39..=76))
    {
        return Err("a missing batch was treated as a negative observation".into());
    }
    compare(lab, &plan, &merged["choices"])
}
