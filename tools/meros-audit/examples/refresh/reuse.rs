//! Freeze the reader's choices, then validate them on fresh inputs. Rotate
//! execution order to keep the same policy from always running first.
use super::{Lab, Result, execute, history, holdout, ids, probes};
use meros_audit::{HistoryPlan, SESSION};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, time::Instant};

const POLICIES: [&str; 7] = [
    "declared", "latest", "union", "target", "review", "source", "full",
];
type Outcomes = BTreeMap<String, String>;
type Choices = BTreeMap<String, BTreeMap<String, Vec<String>>>;

pub(super) fn save(lab: &Lab, name: &str, value: &impl Serialize) -> Result<()> {
    fs::write(
        lab.out.join(format!("{name}.json")),
        serde_json::to_vec_pretty(value)?,
    )?;
    Ok(())
}

fn train(lab: &Lab, plan: &HistoryPlan, label: &str) -> Result<(Value, Value)> {
    let start = Instant::now();
    let batches = history::capture(lab, label, plan)?;
    let elapsed = start.elapsed();
    let mut cmd = lab.tool("meros-audit");
    cmd.current_dir(&lab.offline)
        .env("PATH", "")
        .arg("holdout")
        .arg(lab.out.join(format!("{label}.json")))
        .arg(lab.out.join("plan.json"))
        .arg(lab.out.join("unseen.json"));
    for (name, path) in batches.iter().rev() {
        cmd.arg(name).arg(path);
    }
    let start = Instant::now();
    let bytes = execute(&mut cmd)?;
    let selection = start.elapsed();
    let report: Value = serde_json::from_slice(&bytes)?;
    save(lab, &format!("{label}-selection"), &report)?;
    Ok((
        report,
        json!({"capture_us":elapsed.as_micros(),"selection_us":selection.as_micros()}),
    ))
}

#[derive(Default, Serialize)]
struct Counts {
    comparisons: usize,
    tests: usize,
    missed: usize,
    extra: usize,
    equal: usize,
    elapsed_us: u128,
}

fn compare(lab: &Lab, choices: &Choices, baseline: &BTreeMap<&str, Outcomes>) -> Result<()> {
    let mut rows = Vec::new();
    let mut stats = BTreeMap::<_, Counts>::new();
    let mut checkpoints = Vec::new();
    for (component, methods) in choices {
        let (path, original) = probes::fault(lab, component)?;
        // One untimed full run covers the rebuild after the edit. Its
        // observations are not used by selection or by any comparison.
        history::rerun(lab, component, "idle", "warmup", &methods["full"])?;
        for round in 0..POLICIES.len() {
            for (index, &input) in holdout::UNSEEN.iter().enumerate() {
                let mut observations = BTreeMap::new();
                for position in 0..POLICIES.len() {
                    let policy = POLICIES[(position + round + index) % POLICIES.len()];
                    let name = format!("{round}-{policy}");
                    let tests = &methods[policy];
                    let start = Instant::now();
                    let patch = history::rerun(lab, component, input, &name, tests)?;
                    let mut merged = baseline[input].clone();
                    merged.extend(patch);
                    let elapsed = start.elapsed().as_micros();
                    observations.insert(policy, (merged, elapsed, position));
                }
                let full = &observations["full"].0;
                let changed: Vec<_> = full
                    .iter()
                    .filter(|(id, v)| baseline[input][*id] != **v)
                    .map(|(id, _)| id.clone())
                    .collect();
                if changed != holdout::failures(component, input) {
                    return Err(format!(
                        "{component}/{input} unexpected changed results {changed:?}"
                    )
                    .into());
                }
                for (policy, (merged, elapsed, position)) in &observations {
                    let tests = &methods[*policy];
                    let missed: Vec<_> = changed.iter().filter(|id| !tests.contains(id)).collect();
                    let extra = tests.iter().filter(|id| !changed.contains(id)).count();
                    if tests.iter().any(|id| merged[id] != full[id])
                        || (merged == full) != missed.is_empty()
                        || matches!(*policy, "source" | "review") && merged != full
                    {
                        return Err(format!(
                            "unexpected disagreement for {policy} on {component}/{input}"
                        )
                        .into());
                    }
                    rows.push(json!({"component":component,"input":input,"round":round,"policy":policy,
                        "position":position, "elapsed_us":elapsed,"tests":tests.len(),"missed":missed,
                        "extra":extra,"changed":changed,"equal":merged==full}));
                    let sum = stats.entry(*policy).or_default();
                    sum.comparisons += 1;
                    sum.tests += tests.len();
                    sum.missed += missed.len();
                    sum.extra += extra;
                    sum.equal += usize::from(merged == full);
                    sum.elapsed_us += elapsed;
                }
            }
            println!("{component} round {} {}", round + 1, json!(stats));
            checkpoints.push(json!(stats));
        }
        fs::write(path, original)?;
    }
    // The held-out probes must demonstrate both kinds of false negatives,
    // including a previously unseen target. No timing threshold is asserted.
    if stats["union"].missed == 0
        || stats["target"].missed == 0
        || stats["full"].comparisons != 2 * holdout::UNSEEN.len() * POLICIES.len()
    {
        return Err("missing holdout cases or undetected coverage blind spot".into());
    }
    save(lab, "measurements", &rows)?;
    save(lab, "checkpoints", &checkpoints)?;
    save(lab, "totals", &stats)
}

pub(super) fn run(lab: &Lab) -> Result<()> {
    holdout::install(lab)?;
    let plan = HistoryPlan {
        inputs: vec!["idle".into(), "session".into(), "indexed".into()],
        batches: vec![ids(1..=38), ids(39..=76)],
    };
    save(lab, "plan", &plan)?;
    save(lab, "unseen", &holdout::UNSEEN)?;
    let (cold, cold_cost) = train(lab, &plan, "cold")?;
    let (warm, warm_cost) = train(lab, &plan, "warm")?;
    if cold != warm {
        return Err("unstable coverage choices".into());
    }
    // Process a fresh current-guard input without passing a coverage path.
    let start = Instant::now();
    let path = lab.out.join("source.json");
    fs::write(&path, lab.collect(&["current-guard"])?)?;
    let material = start.elapsed();
    let start = Instant::now();
    let bytes = execute(
        lab.tool("meros-audit")
            .current_dir(&lab.offline)
            .env("PATH", "")
            .arg("source-only")
            .arg(path),
    )?;
    let selection = start.elapsed();
    let control: Value = serde_json::from_slice(&bytes)?;
    save(lab, "source-selection", &control)?;
    if control["version"] != warm["version"]
        || control["choices"].as_object().is_none_or(|choices| {
            choices.len() != 2
                || choices.iter().any(|(component, row)| {
                    ["declared", "source"]
                        .iter()
                        .any(|&method| row[method] != warm["choices"][component][method])
                })
        })
    {
        return Err("source-only control does not match the common baseline".into());
    }
    let source = json!({"capture_us":material.as_micros(),"selection_us":selection.as_micros()});
    let training = json!({"cold":cold_cost,"warm":warm_cost,"source":source});
    println!("training {training}");
    save(lab, "training", &training)?;
    let choices: Choices = serde_json::from_value(warm["choices"].clone())?;
    if choices.len() != 2
        || !choices.contains_key(SESSION)
        || !choices.contains_key("meros-query-indexed")
        || choices.iter().any(|(component, p)| {
            let session = component == SESSION;
            p.len() != POLICIES.len()
                || POLICIES.iter().any(|k| !p.contains_key(*k))
                || p["declared"] != if session { ids(35..=38) } else { vec![] }
                || p["latest"] != if session { ids(35..=38) } else { ids([39]) }
                || p["union"] != if session { ids(35..=39) } else { ids([39]) }
                || p["target"] != ids(24..=50)
                || p["review"] != ids(24..=58)
                || p["full"] != ids(1..=76)
                || p["source"] != p["review"]
        })
    {
        return Err("expected matched selection controls".into());
    }
    // Ordinary executions on the unmodified implementations, after selection.
    // No LLVM observations from these inputs may enter the training set.
    let mut baseline = BTreeMap::new();
    for &input in holdout::UNSEEN {
        let rows = history::rerun(lab, "baseline", input, "full", &ids(1..=76))?;
        if rows.len() != 76 || rows.values().any(|s| s != "pass") {
            return Err(format!("nonpassing baseline for {input}").into());
        }
        baseline.insert(input, rows);
    }
    compare(lab, &choices, &baseline)
}
