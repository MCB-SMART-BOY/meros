//! Prebuild once. Change the runtime request only. Produce both isolated
//! and shared evidence, keeping each independent producer's cache private.
use super::{Lab, Result, execute};
use meros_audit::{
    digest, registry,
    runtime::{Bundle, Job, Plan, observations},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

const PRODUCERS: [&str; 7] = [
    "config", "exact", "exact1", "exact2", "full0", "full1", "full2",
];
const READERS: [&str; 3] = ["failures", "paths", "sizes"];

fn save(lab: &Lab, name: &str, value: &impl Serialize) -> Result<()> {
    fs::write(file(lab, name), serde_json::to_vec_pretty(value)?)?;
    Ok(())
}

fn snapshot(lab: &Lab) -> Result<BTreeMap<String, String>> {
    let library = registry::resolve(&lab.source.join("Cargo.toml"))?;
    library.check_consumer(
        &lab.source
            .join("benchmarks/meros-equivalent-control/Cargo.toml"),
    )?;
    let mut files = library.files()?;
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

fn workspace(lab: &Lab) -> Result<Job> {
    let bytes = execute(Command::new("cargo").current_dir(&lab.source).args([
        "metadata",
        "--format-version",
        "1",
        "--locked",
    ]))?;
    let meta: Value = serde_json::from_slice(&bytes)?;
    let packages = meta["packages"].as_array().ok_or("no workspace")?;
    // The workspace now delegates to a registry package. Use Cargo's
    // resolved normal edges, keeping distinct versions of a crate separate.
    let mut names = BTreeMap::new();
    for p in packages {
        let name = p["name"].as_str().ok_or("unnamed package")?;
        let version = p["version"].as_str().ok_or("unversioned package")?;
        let id = p["id"].as_str().ok_or("missing package id")?;
        if names.insert(format!("{name}@{version}"), id).is_some() {
            return Err("ambiguous package name and version".into());
        }
    }
    let positions: BTreeMap<_, _> = names
        .values()
        .copied()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let position = |id: &Value| -> Result<usize> {
        let id = id.as_str().ok_or("missing package id")?;
        Ok(*positions.get(id).ok_or("unknown package id")?)
    };
    let mut edges = BTreeSet::new();
    for node in meta["resolve"]["nodes"]
        .as_array()
        .ok_or("missing resolved graph")?
    {
        let from = position(&node["id"])?;
        for dep in node["deps"].as_array().ok_or("missing dependencies")? {
            if dep["dep_kinds"]
                .as_array()
                .ok_or("missing dependency kinds")?
                .iter()
                .any(|k| k.get("kind") == Some(&Value::Null))
            {
                edges.insert((from, position(&dep["pkg"])?));
            }
        }
    }
    save(lab, "packages", &names.keys().collect::<Vec<_>>())?;
    Ok(Job {
        engine: "indexed".into(),
        path: "engine".into(),
        limit: 1,
        nodes: names.len(),
        edges: edges.into_iter().collect(),
    })
}

fn tree(n: usize, degree: usize, limit: usize) -> Job {
    Job {
        engine: "indexed".into(),
        path: "engine".into(),
        limit,
        nodes: n,
        edges: (1..n).map(|i| (i, (i - 1) / degree)).collect(),
    }
}

fn requests(mut p: Plan, workspace: Job) -> Vec<Plan> {
    let mut plans = Vec::new();
    for step in 0..=16 {
        match step {
            0 => {
                p.callers.insert("tree".into(), tree(64, 3, 0));
                p.callers.insert("chain".into(), tree(32, 1, 1));
            }
            1 => p.callers.get_mut("tree").unwrap().engine = "scan".into(),
            2 => p.callers.get_mut("tree").unwrap().limit = 2,
            3 => p.callers.get_mut("tree").unwrap().edges = tree(64, 2, 0).edges,
            4 => p.callers.get_mut("chain").unwrap().edges = tree(32, 4, 0).edges,
            5 => {
                p.callers.insert("workspace".into(), workspace.clone());
            }
            6 => p.callers.get_mut("workspace").unwrap().edges.reverse(),
            7 => p.callers.get_mut("workspace").unwrap().path = "direct".into(),
            8 => p.callers.get_mut("workspace").unwrap().limit = 0,
            9 => {
                p.callers.remove("chain");
            }
            10 => p.callers.get_mut("tree").unwrap().edges = tree(64, 5, 0).edges,
            11 => {
                p.callers.insert("chain".into(), tree(32, 1, 1));
            }
            12 => {
                p.callers.get_mut("tree").unwrap().limit = 0;
                p.callers.get_mut("workspace").unwrap().edges.reverse();
            }
            13 => p.callers.get_mut("workspace").unwrap().engine = "scan".into(),
            14 => p.callers.get_mut("workspace").unwrap().path = "engine".into(),
            15 => {
                p.callers.insert("tree".into(), tree(64, 3, 0));
                p.callers.remove("workspace");
            }
            16 => (), // Identical adjacent configuration.
            _ => unreachable!(),
        }
        plans.push(p.clone());
    }
    plans
}

fn client(lab: &Lab) -> PathBuf {
    lab.target
        .join("debug/examples")
        .join(format!("runtime_evidence{}", std::env::consts::EXE_SUFFIX))
}

fn build(lab: &Lab) -> Result<()> {
    for (workspace, flags) in [
        ("tools/meros-evidence", &["--bins"][..]),
        (
            "benchmarks/meros-equivalent-control",
            &["--example", "runtime_evidence"][..],
        ),
    ] {
        execute(
            Command::new("cargo")
                .current_dir(&lab.source)
                .args(["build", "-q", "--locked", "--manifest-path"])
                .arg(format!("{workspace}/Cargo.toml"))
                .args(flags)
                .arg("--target-dir")
                .arg(&lab.target),
        )?;
    }
    // Warm exactly the test executables the producer will use. This
    // preflight is discarded and never seeds any verification cache.
    execute(
        lab.tool("meros-evidence")
            .current_dir(&lab.source)
            .args(["verify76"]),
    )?;
    Ok(())
}

fn binaries(lab: &Lab) -> Result<BTreeMap<String, String>> {
    let mut names = BTreeMap::new();
    for name in ["meros-evidence", "meros-audit"] {
        names.insert(
            name.to_owned(),
            digest(&fs::read(lab.tool(name).get_program())?),
        );
    }
    names.insert("runtime_evidence".into(), digest(&fs::read(client(lab))?));
    let mut targets = meros_audit::Selection::extended()?
        .test_sources()
        .into_iter()
        .map(|f| {
            Path::new(f)
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect::<BTreeSet<_>>();
    for entry in walkdir::WalkDir::new(lab.source.join("target/meros-evidence/debug")) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let stem = path.file_stem().unwrap().to_string_lossy();
        if path.extension().is_none_or(|e| e == "exe")
            && let Some((target, hash)) = stem.split_once('-')
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && targets.remove(target)
        {
            names.insert(target.to_owned(), digest(&fs::read(path)?));
        }
    }
    if names.len() != 11 {
        return Err(format!(
            "expected eight prebuilt test binaries, found {:?}",
            names.keys()
        )
        .into());
    }
    Ok(names)
}

fn file(lab: &Lab, name: &str) -> PathBuf {
    lab.out.join(format!("{name}.json"))
}

fn collect(
    lab: &Lab,
    plan: &Plan,
    stem: &str,
    selected: &[String],
    prior: Option<&Value>,
) -> Result<Value> {
    let mut data = if let Some(previous) = prior {
        previous.clone()
    } else {
        let tests: Value = serde_json::from_slice(&execute(
            lab.tool("meros-evidence")
                .current_dir(&lab.source)
                .arg("capture76")
                .arg(format!("{stem}@{}", plan.suite())),
        )?)?;
        json!({"tests":tests,"callers":{}})
    };
    let callers = data["callers"].as_object_mut().unwrap();
    callers.retain(|name, _| plan.callers.contains_key(name));
    for name in selected {
        let bytes = execute(
            Command::new(client(lab))
                .current_dir(&lab.offline)
                .env("PATH", "")
                .arg(format!("{stem}@{}", plan.key(name)))
                .arg(name)
                .stdin(fs::File::open(file(
                    lab,
                    &format!("{}-{name}", &stem[..3]),
                ))?),
        )?;
        callers.insert(name.clone(), serde_json::from_slice(&bytes)?);
    }
    fs::write(file(lab, stem), serde_json::to_vec(&data)?)?;
    Ok(data)
}

fn audit(lab: &Lab) -> Command {
    let mut cmd = lab.tool("meros-audit");
    cmd.current_dir(&lab.offline).env("PATH", "");
    cmd
}

fn read(lab: &Lab, plan: &Path, stem: &str, reader: &str) -> Result<Value> {
    let bytes = execute(
        audit(lab)
            .args(["runtime-read", reader])
            .arg(plan)
            .arg(file(lab, stem)),
    )?;
    fs::write(file(lab, &format!("{stem}-{reader}")), &bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

type Answers = BTreeMap<String, Value>;

fn answers(data: &Value) -> Result<Answers> {
    let bundle: Bundle = serde_json::from_value(data.clone())?;
    observations(&bundle)
}

fn stats(
    previous: &Answers,
    full: &Answers,
    now: &Plan,
    cache: &Value,
    selected: &[String],
) -> Result<Value> {
    let result = answers(cache)?;
    let names: BTreeSet<_> = previous
        .keys()
        .chain(full.keys())
        .chain(result.keys())
        .collect();
    let invalid: Vec<_> = names
        .iter()
        .filter(|&&n| cache["callers"][n]["job"] != json!(now.callers.get(n)))
        .collect();
    let wrong: Vec<_> = names
        .iter()
        .filter(|&&n| result.get(n) != full.get(n))
        .collect();
    let changed: Vec<_> = names
        .iter()
        .filter(|&&n| previous.get(n) != full.get(n))
        .collect();
    let missed: Vec<_> = changed
        .iter()
        .filter(|&&&n| full.contains_key(n) && !selected.contains(n))
        .collect();
    Ok(json!({"invalid":invalid,"wrong":wrong,"changed":changed,"missed":missed}))
}

#[derive(Default)]
struct Total {
    decisions: usize,
    missed: usize,
    wrong: usize,
    equal: usize,
}

fn rejection_checks(lab: &Lab) -> Result<()> {
    // After timing, present a stale subset, an extra caller, then altered
    // evidence with otherwise plausible counts to the strict reader.
    for (step, old) in [
        ("r03", "r03-config"),
        ("r05", "r04-exact"),
        ("r09", "r08-exact"),
    ] {
        let output = audit(lab)
            .args(["runtime-read", "failures"])
            .arg(file(lab, &format!("{step}-plan")))
            .arg(file(lab, old))
            .output()?;
        if output.status.success() || !output.stdout.is_empty() {
            return Err(format!("accepted invalid delivery {step}/{old}").into());
        }
    }
    let plan: Plan = serde_json::from_slice(&fs::read(file(lab, "r05-plan"))?)?;
    let sample: Value = serde_json::from_slice(&fs::read(file(lab, "r05-exact"))?)?;
    for (pointer, value) in [
        ("/tests/run", json!("wrong")),
        ("/tests/count", json!(75)),
        (
            "/callers/workspace/run",
            sample["callers"]["tree"]["run"].clone(),
        ),
        ("/callers/workspace/calls/indexed", json!(0)),
        ("/callers/workspace/job/limit", json!(0)),
        (
            "/callers/chain/graph/records/1/roles/expected",
            json!("missing"),
        ),
    ] {
        let mut altered = sample.clone();
        *altered
            .pointer_mut(pointer)
            .ok_or("missing damage target")? = value;
        let bundle: Bundle = serde_json::from_value(altered)?;
        if meros_audit::runtime::report("sizes", &plan, &bundle).is_ok() {
            return Err(format!("accepted changed field {pointer}").into());
        }
    }
    Ok(())
}

pub(super) fn run(lab: &Lab) -> Result<()> {
    build(lab)?;
    let files = snapshot(lab)?;
    let bins = binaries(lab)?;
    save(lab, "files", &files)?;
    save(lab, "binaries", &bins)?;
    let base = Plan {
        source: digest(&serde_json::to_vec(&files)?),
        binary: digest(&serde_json::to_vec(&bins)?),
        callers: BTreeMap::new(),
    };
    let legacy = format!("legacy@{}", base.source);
    let path = file(lab, "base73");
    fs::write(
        &path,
        execute(
            lab.tool("meros-evidence")
                .current_dir(&lab.source)
                .args(["capture", &legacy]),
        )?,
    )?;
    execute(
        lab.tool("meros-evidence")
            .current_dir(&lab.offline)
            .env("PATH", "")
            .args(["check", &legacy])
            .stdin(fs::File::open(path)?),
    )?;
    let plans = requests(base, workspace(lab)?);
    let mut caches = BTreeMap::new();
    let mut previous = Answers::new();
    let mut costs = vec![];
    let mut totals = BTreeMap::<String, Total>::new();
    let mut expenses = BTreeMap::<&str, [u128; 2]>::new();
    let mut verify_total = 0;
    for (i, plan) in plans.iter().enumerate() {
        let step = format!("r{i:02}");
        let current = file(lab, &format!("{step}-plan"));
        save(lab, &format!("{step}-plan"), plan)?;
        for (name, job) in &plan.callers {
            save(lab, &format!("{step}-{name}"), job)?;
        }
        let start = Instant::now();
        let mut cmd = audit(lab);
        cmd.arg("runtime-select");
        if i > 0 {
            cmd.arg(file(lab, &format!("r{:02}-plan", i - 1)));
        }
        let bytes = execute(cmd.arg(&current))?;
        fs::write(file(lab, &format!("{step}-select")), &bytes)?;
        let selection: BTreeMap<String, Vec<String>> = serde_json::from_slice(&bytes)?;
        let select_us = start.elapsed().as_micros();
        for (name, jobs) in &selection {
            totals.entry(name.clone()).or_default().decisions += jobs.len();
        }
        let mut order = PRODUCERS;
        order.rotate_left(i % PRODUCERS.len());
        let mut produce_us = BTreeMap::new();
        for producer in order {
            let start = Instant::now();
            let kind = producer.trim_end_matches(['0', '1', '2']);
            let old = if kind == "full" {
                None
            } else {
                caches.get(producer)
            };
            let bundle = collect(
                lab,
                plan,
                &format!("{step}-{producer}"),
                &selection[kind],
                old,
            )?;
            caches.insert(producer, bundle);
            produce_us.insert(producer, start.elapsed().as_micros());
        }
        let mut read_us = BTreeMap::new();
        let mut reference = BTreeMap::new();
        for producer in order {
            if producer == "config" {
                continue;
            }
            let mut times = BTreeMap::new();
            for (idx, reader) in READERS.iter().enumerate() {
                if (producer.ends_with('1') && idx != 1) || (producer.ends_with('2') && idx != 2) {
                    continue;
                }
                let start = Instant::now();
                let result = read(lab, &current, &format!("{step}-{producer}"), reader)?;
                times.insert(reader, start.elapsed().as_micros());
                if reference
                    .insert(reader, result.clone())
                    .is_some_and(|prior| prior != result)
                {
                    return Err(format!("{step}/{producer} disagrees for {reader}").into());
                }
            }
            read_us.insert(producer, times);
        }
        // The first reader's actual run is common to both schedules.
        // Charge one shared selection even for the independent collectors.
        for (first, second, third, selection_cost) in [
            ("full0", "full1", "full2", 0),
            ("exact", "exact1", "exact2", select_us),
        ] {
            let charge = expenses.entry(first).or_default();
            let base = produce_us[first] + selection_cost + read_us[first][&"failures"];
            charge[0] += base
                + produce_us[second]
                + read_us[second][&"paths"]
                + produce_us[third]
                + read_us[third][&"sizes"];
            charge[1] += base + read_us[first][&"paths"] + read_us[first][&"sizes"];
        }
        if i == 0 {
            caches.insert("file", caches["exact"].clone());
        }
        let full = answers(&caches["full0"])?;
        for p in ["full1", "full2", "exact", "exact1", "exact2"] {
            if answers(&caches[p])? != full {
                return Err(format!("{step}: different incoming relations from {p}").into());
            }
        }
        if i > 0 {
            let mut row = BTreeMap::new();
            for p in ["file", "config", "exact"] {
                let report = stats(&previous, &full, plan, &caches[p], &selection[p])?;
                if p == "exact"
                    && ["invalid", "wrong", "missed"]
                        .iter()
                        .any(|&k| report[k] != json!([]))
                {
                    return Err("exact cache missed an input".into());
                }
                let total = totals.get_mut(p).ok_or("missing policy")?;
                total.missed += report["missed"].as_array().unwrap().len();
                total.wrong += report["wrong"].as_array().unwrap().len();
                total.equal += usize::from(report["wrong"] == json!([]));
                row.insert(p, report);
            }
            save(lab, &format!("{step}-stats"), &row)?;
        }
        previous = full;
        let start = Instant::now();
        let observed = snapshot(lab)?;
        if observed != files || binaries(lab)? != bins {
            return Err(format!("modified source or executable at {step}").into());
        }
        let verify_us = start.elapsed().as_micros();
        verify_total += verify_us;
        if i > 0 && meros_audit::file_delta(&files, &observed)?["tests"] != json!([]) {
            return Err("file delta selected tests in an unchanged source tree".into());
        }
        let cost = json!({"step":step,"order":order,"produce_us":produce_us,"read_us":read_us,"select_us":select_us,"verify_us":verify_us});
        println!("{cost}");
        costs.push(cost);
        save(lab, "costs", &costs)?;
    }
    for (name, expected) in [
        ("file", (2, 14, 31, 2)),
        ("config", (12, 5, 16, 6)),
        ("exact", (17, 0, 0, 16)),
    ] {
        let t = &totals[name];
        let observed = (t.decisions, t.missed, t.wrong, t.equal);
        if observed != expected {
            return Err(format!("changed {name} control: {observed:?}").into());
        }
        println!(
            "{name} requests={} missed={} wrong={} equal={}/16",
            t.decisions, t.missed, t.wrong, t.equal
        );
    }
    if totals["full"].decisions != 42 {
        return Err("changed full workload".into());
    }
    for (mode, [isolated, shared]) in expenses {
        println!("{mode} isolated_us={isolated} shared_us={shared} common_check_us={verify_total}");
    }
    rejection_checks(lab)?;
    Ok(())
}
