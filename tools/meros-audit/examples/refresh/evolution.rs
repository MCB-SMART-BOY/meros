//! Retain each strategy's own observations across implementation revisions.
//! The complete run is an oracle. Never use it to repair the other caches.
use super::{
    Lab, Result, execute, history, ids,
    reuse::save,
    routes::{INDEXED, SESSION, replace},
};
use meros_audit::{HistoryPlan, MODES, Selection, digest, read_current};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, process::Command, time::Instant};

const POLICIES: [&str; 5] = ["source", "domain", "frozen", "renew", "full"];
const FACADE: &str = "crates/meros-core/src/lib.rs";
const DISPATCH: &str = r#"
// Host-only DeriveExt dispatch in the private experiment checkout.
extern crate std;

pub trait DeriveExt: StoreWrite + TransactionalStore {
    fn derive(&mut self) -> Result<usize, MerosError>;
}
impl<S: TransactionalStore> DeriveExt for S {
    fn derive(&mut self) -> Result<usize, MerosError> {
        let (indexed, session) = match std::env::var("MEROS_TRIAL_INPUT").as_deref() {
            Ok("plain") => (false, false),
            Ok("session") => (false, true),
            Ok("indexed") => (true, false),
            Ok("auto") => AUTO_ROUTE,
            _ => panic!("unknown experiment route"),
        };
        if indexed {
            // No facts in any schema implies no new transitive products.
            let mut empty = true;
            for key in self.derivation_schema_names() {
                if !IndexedQuery.relations_of(self, &key)?.is_empty() {
                    empty = false;
                    break;
                }
            }
            if empty {
                return Ok(0);
            }
        }
        if session {
            TransitiveSession::new(self).derive()
        } else {
            TransitiveDeriver.derive(self)
        }
    }
}
"#;

struct Originals {
    facade: String,
    session: String,
    indexed: String,
}

impl Originals {
    // Only the private *implementation* changes. Two new dispatcher
    // revisions have clean callees so a new calibration can be collected.
    fn install(&self, lab: &Lab, step: usize) -> Result<()> {
        let route = match step {
            0..=6 => "(false, false)",
            7..=11 => "(true, true)",
            _ => "(true, false)",
        };
        let session = match step {
            1 => Some(1),
            2 => Some(3),
            8..=9 => Some(2),
            15 => Some(4),
            _ => None,
        };
        let indexed = match step {
            4 => Some("!facts.is_empty()"),
            5 => Some("facts.len() <= 3"),
            9..=10 => Some("facts.len() >= 2"),
            13 => Some("facts.len() <= 5"),
            _ => None,
        };
        let facade = replace(
            &self.facade,
            "DeriveExt, DeriveTransactionExt,",
            "DeriveTransactionExt,",
        )? + &replace(DISPATCH, "AUTO_ROUTE", route)?;
        let session = if let Some(n) = session {
            let site = "let count = TransitiveDeriver::apply(self.store, plan)?;";
            replace(
                &self.session,
                site,
                &format!("if plan.len() >= {n} {{return Ok(0);}} {site}"),
            )?
        } else {
            self.session.clone()
        };
        let indexed = if let Some(test) = indexed {
            replace(
                &self.indexed,
                "Ok(store.relations_of(schema_key)?.collect())",
                &format!(
                    "let mut facts: Vec<_> = store.relations_of(schema_key)?.collect(); if {test} {{facts.clear();}} Ok(facts)"
                ),
            )?
        } else {
            self.indexed.clone()
        };
        for (path, data) in [(FACADE, facade), (SESSION, session), (INDEXED, indexed)] {
            let file = lab.source.join(path);
            if fs::read_to_string(&file)? != data {
                fs::write(file, data)?;
            }
        }
        Ok(())
    }
}

type Results = BTreeMap<String, String>;
type Caches = BTreeMap<(String, String), Results>;

#[derive(Default, Serialize)]
struct Cost {
    version: String,
    build_us: u128,
    material_us: u128,
    delta_us: u128,
    capture_us: u128,
    source_us: u128,
    frozen_us: u128,
    renew_us: u128,
}

#[derive(Default, Serialize)]
struct Stats {
    tests: usize,
    extra: usize,
    missed: usize,
    stale: usize,
    equal: usize,
    elapsed_us: u128,
}

fn decide(
    lab: &Lab,
    step: usize,
    mode: &str,
    samples: &[history::Batch],
    charge: &mut u128,
) -> Result<Value> {
    let mut cmd = lab.tool("meros-audit");
    cmd.current_dir(&lab.offline)
        .env("PATH", "")
        .arg("evolution")
        .arg(lab.out.join(format!("v{:02}.json", step - 1)))
        .arg(lab.out.join(format!("v{step:02}.json")));
    for (_, path) in samples {
        cmd.arg(path);
    }
    let start = Instant::now();
    let bytes = execute(&mut cmd)?;
    let report: Value = serde_json::from_slice(&bytes)?;
    *charge = start.elapsed().as_micros();
    fs::write(lab.out.join(format!("v{step:02}-{mode}.json")), bytes)?;
    Ok(report)
}

type Choices = BTreeMap<(String, String), Vec<String>>;

// Keep this control separate from current-guard. No runtime inventory,
// document graph, LLVM capture or test result enters the process.
pub(super) fn snapshot(lab: &Lab) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    for entry in walkdir::WalkDir::new(&lab.source)
        .into_iter()
        .filter_entry(|entry| entry.file_name() != "target")
    {
        let entry = entry?;
        if entry.file_type().is_dir() {
            continue;
        }
        if !entry.file_type().is_file() {
            return Err("unexpected input in experiment checkout".into());
        }
        let path = entry.path();
        let name = path
            .strip_prefix(&lab.source)?
            .to_str()
            .ok_or("non-UTF8 input")?
            .replace('\\', "/");
        if files.insert(name, digest(&fs::read(path)?)).is_some() {
            return Err("duplicate input path".into());
        }
    }
    Ok(files)
}

fn delta(lab: &Lab, step: usize) -> Result<Vec<String>> {
    let files = snapshot(lab)?;
    let name = format!("v{step:02}-files");
    save(lab, &name, &files)?;
    if step == 0 {
        return Ok(vec![]);
    }
    let bytes = execute(
        lab.tool("meros-audit")
            .current_dir(&lab.offline)
            .env("PATH", "")
            .arg("file-delta")
            .arg(lab.out.join(format!("v{:02}-files.json", step - 1)))
            .arg(lab.out.join(format!("{name}.json"))),
    )?;
    let report: Value = serde_json::from_slice(&bytes)?;
    fs::write(lab.out.join(format!("v{step:02}-delta.json")), bytes)?;
    Ok(serde_json::from_value(report["tests"].clone())?)
}

fn select(
    lab: &Lab,
    step: usize,
    seeds: &[Vec<history::Batch>],
    cost: &mut Cost,
    version: &str,
) -> Result<Choices> {
    let source = decide(lab, step, "source", &[], &mut cost.source_us)?;
    let frozen = decide(lab, step, "frozen", &seeds[0], &mut cost.frozen_us)?;
    let renew = decide(
        lab,
        step,
        "renew",
        seeds.last().unwrap(),
        &mut cost.renew_us,
    )?;
    let global = source["global"] == true;
    if global != matches!(step, 7 | 12)
        || renew["calibrated"] != !global
        || frozen["calibrated"] != (step < 7)
        || source["current"] != version
        || source["previous"] == source["current"]
    {
        return Err(format!("bad calibration or transition at {step}").into());
    }
    let mut choices = Choices::new();
    for mode in MODES {
        for policy in POLICIES {
            let (report, key) = match policy {
                "frozen" => (&frozen, "prediction"),
                "renew" => (&renew, "prediction"),
                _ => (&source, policy),
            };
            let tests: Vec<String> = serde_json::from_value(report["choices"][mode][key].clone())?;
            if (global || policy == "full") && tests != ids(1..=76)
                || (!global && policy == "domain" && tests != ids(24..=58))
            {
                return Err(format!("unexpected {policy} scope at {step}").into());
            }
            choices.insert((mode.into(), policy.into()), tests);
        }
    }
    Ok(choices)
}

#[derive(Default)]
struct Ledger {
    caches: Caches,
    rows: Vec<Value>,
    stats: BTreeMap<&'static str, Stats>,
}

impl Ledger {
    fn compare(
        &mut self,
        lab: &Lab,
        step: usize,
        fingerprint: &str,
        choices: &Choices,
    ) -> Result<()> {
        let version = format!("v{step:02}");
        for (index, input) in MODES.into_iter().enumerate() {
            let full_key = (input.to_string(), "full".to_string());
            let old_full = self.caches[&full_key].clone();
            let mut timings = BTreeMap::new();
            for position in 0..POLICIES.len() {
                let policy = POLICIES[(position + step + index) % POLICIES.len()];
                let key = (input.to_string(), policy.to_string());
                let stem = format!("{version}.{input}.{policy}");
                let run = format!("{stem}@{fingerprint}");
                let start = Instant::now();
                let patch = history::execute_cases(lab, input, &stem, &run, &choices[&key])?;
                self.caches.get_mut(&key).unwrap().extend(patch);
                timings.insert(policy, (position, start.elapsed().as_micros()));
            }
            let full = &self.caches[&full_key];
            let changed: Vec<_> = full
                .keys()
                .filter(|id| old_full[*id] != full[*id])
                .collect();
            for policy in POLICIES {
                let key = (input.to_string(), policy.to_string());
                let chosen = &choices[&key];
                let (position, elapsed_us) = timings[policy];
                let missed: Vec<_> = changed.iter().filter(|id| !chosen.contains(id)).collect();
                let extra = chosen.iter().filter(|id| !changed.contains(id)).count();
                let cached = &self.caches[&key];
                let stale: Vec<_> = full.keys().filter(|id| cached[*id] != full[*id]).collect();
                if stale.iter().any(|id| chosen.contains(id))
                    || (!stale.is_empty() && matches!(policy, "renew" | "domain"))
                {
                    return Err(format!(
                        "unexpected disagreement at {version}/{input}/{policy}: {stale:?}"
                    )
                    .into());
                }
                let equal = stale.is_empty();
                self.rows.push(
                    json!({"version":version,"input":input,"policy":policy,"position":position,
                    "elapsed_us":elapsed_us,"tests":chosen.len(),"missed":missed,"extra":extra,
                    "stale":stale,"equal":equal}),
                );
                let sum = self.stats.entry(policy).or_default();
                sum.tests += chosen.len();
                sum.elapsed_us += elapsed_us;
                sum.stale += stale.len();
                sum.missed += missed.len();
                sum.extra += extra;
                sum.equal += usize::from(equal);
            }
        }
        Ok(())
    }
}

pub(super) fn run(lab: &Lab) -> Result<()> {
    let read = |path: &str| fs::read_to_string(lab.source.join(path));
    let originals = Originals {
        facade: read(FACADE)?,
        session: read(SESSION)?,
        indexed: read(INDEXED)?,
    };
    let selection = Selection::guarded()?;
    let plan = HistoryPlan {
        inputs: MODES.map(String::from).to_vec(),
        batches: vec![ids(1..=76)],
    };
    save(lab, "plan", &plan)?;
    let mut ledger = Ledger::default();
    let mut seeds = vec![];
    let mut costs = vec![];
    for step in 0..=16 {
        let version = format!("v{step:02}");
        originals.install(lab, step)?;
        let mut cost = Cost {
            version: version.clone(),
            ..Default::default()
        };
        let start = Instant::now();
        // meros-evidence sets an explicit target directory. A different
        // CARGO_TARGET_DIR would leave the first strategy paying for relinks.
        execute(Command::new("cargo").current_dir(&lab.source).args([
            "test",
            "--locked",
            "--target-dir",
            "target/meros-evidence",
            "-q",
            "--no-run",
            "-p",
            "meros-core",
            "--tests",
        ]))?;
        cost.build_us = start.elapsed().as_micros();
        let start = Instant::now();
        let by_file = delta(lab, step)?;
        cost.delta_us = start.elapsed().as_micros();
        let start = Instant::now();
        let bytes = lab.collect(&["current-guard"])?;
        fs::write(lab.out.join(format!("{version}.json")), &bytes)?;
        cost.material_us = start.elapsed().as_micros();
        let basis = read_current(&bytes[..])?;
        let identity = basis.run("evolution")?;
        let hash = identity.strip_prefix("evolution@").unwrap();
        for path in selection.test_sources() {
            let expected = fs::read(path)?;
            if fs::read(lab.source.join(path))? != expected
                || basis.inputs.tests[path] != digest(&expected)
            {
                return Err(format!("test source drift: {path}").into());
            }
        }
        if step == 0 {
            for input in MODES {
                let stem = format!("{version}.{input}.full");
                let baseline = history::execute_cases(
                    lab,
                    input,
                    &stem,
                    &format!("{stem}@{hash}"),
                    &plan.batches[0],
                )?;
                if baseline.values().any(|s| s != "pass") {
                    return Err("expected passing initial results".into());
                }
                for policy in POLICIES {
                    ledger
                        .caches
                        .insert((input.into(), policy.into()), baseline.clone());
                }
            }
        } else {
            let choices = select(lab, step, &seeds, &mut cost, &identity)?;
            if MODES
                .iter()
                .any(|mode| choices[&(mode.to_string(), "domain".into())] != by_file)
            {
                return Err("file-delta disagrees with domain selection".into());
            }
            ledger.compare(lab, step, hash, &choices)?;
        }
        if matches!(step, 0 | 7 | 12) {
            let start = Instant::now();
            seeds.push(history::capture_batches(lab, &version, &plan)?);
            cost.capture_us = start.elapsed().as_micros();
        }
        println!("{version} {} {}", json!(cost), json!(ledger.stats));
        costs.push(cost);
        save(lab, "costs", &costs)?;
        save(lab, "measurements", &ledger.rows)?;
    }
    // Pin observed work as well as the verdict: falling back to every
    // test on every step must not silently count as successful reuse.
    for (policy, tests, equal, missed, stale) in [
        ("source", 720, 50, 258, 207),
        ("domain", 2568, 64, 0, 0),
        ("frozen", 1014, 60, 74, 65),
        ("renew", 1138, 64, 0, 0),
        ("full", 4864, 64, 0, 0),
    ] {
        let obs = &ledger.stats[policy];
        if (obs.tests, obs.equal, obs.missed, obs.stale) != (tests, equal, missed, stale) {
            return Err(format!("unexpected {policy} results: {}", json!(obs)).into());
        }
    }
    save(lab, "totals", &ledger.stats)?;
    let delta_us: u128 = costs.iter().map(|c| c.delta_us).sum();
    println!(
        "file-delta setup_us={delta_us} total_us={}",
        delta_us + ledger.stats["domain"].elapsed_us
    );
    for policy in POLICIES {
        let fixed: u128 = costs
            .iter()
            .map(|c| match policy {
                "source" | "domain" => c.material_us + c.source_us,
                "frozen" => {
                    c.material_us + c.frozen_us + if c.version == "v00" { c.capture_us } else { 0 }
                }
                "renew" => c.material_us + c.renew_us + c.capture_us,
                _ => 0,
            })
            .sum();
        println!(
            "{policy} setup_us={fixed} total_us={}",
            fixed + ledger.stats[policy].elapsed_us
        );
    }
    Ok(())
}
