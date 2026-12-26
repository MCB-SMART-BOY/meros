//! Read Cargo's resolved package dependencies once. Hand off the graph to
//! disconnected consumers, keeping scope-specific relations independent.
mod delta;
mod metadata;

use meros_graph::{Delivery, Kind, Profile, Record, View};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write as _,
    io::{self, Read, Write},
    process::ExitCode,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const USAGE: &str = "cargo-impact-map export | list | edges | deps PACKAGE | impact PACKAGE | diff [PACKAGE] | --version\nRead JSON from stdin. diff reads two full snapshots, old then new. PACKAGE is NAME, NAME@VERSION or '#local_id' (single snapshot only).";
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const ROLES: &[(&str, &str)] = &[
    ("from", "package"),
    ("to", "package"),
    ("alias", "alias"),
    ("target", "target"),
];
const KINDS: &[(&str, Kind)] = &[
    ("package", Kind::Named),
    ("alias", Kind::Named),
    ("target", Kind::Named),
    ("normal", Kind::Relation(ROLES)),
    ("dev", Kind::Relation(ROLES)),
    ("build", Kind::Relation(ROLES)),
    ("selection", Kind::Relation(&[("root", "package")])),
];
const SNAPSHOT: Profile = Profile {
    contract: "cargo-impact-map/snapshot/1",
    kinds: KINDS,
    max_records: 100_000,
};
const DEPS: Profile = Profile {
    contract: "cargo-impact-map/deps/1",
    max_records: SNAPSHOT.max_records + 1,
    ..SNAPSHOT
};
const IMPACT: Profile = Profile {
    contract: "cargo-impact-map/impact/1",
    ..DEPS
};

fn named(row: &Record) -> &str {
    let Record::Named { name, .. } = row else {
        unreachable!("checked named kind")
    };
    name
}

fn validate(data: &Delivery) -> Result<View<'_>> {
    let profile = match data.contract.as_str() {
        c if c == DEPS.contract => &DEPS,
        c if c == IMPACT.contract => &IMPACT,
        _ => &SNAPSHOT,
    };
    let view = data.check(profile).map_err(|e| e.to_string())?;
    let roots = view.records().filter(|r| r.kind() == "selection").count();
    if roots != usize::from(data.contract != SNAPSHOT.contract) {
        return Err("expected a single root on a projection and none on a snapshot".into());
    }
    let mut packages = 0;
    for row in view.records() {
        if let Record::Named { name, kind, .. } = row {
            if name.chars().any(char::is_control) {
                return Err("control character in display label".into());
            }
            if kind == "package" {
                let Some((pkg, version)) = name.split_once('@') else {
                    return Err("missing version".into());
                };
                if pkg.is_empty()
                    || pkg.starts_with('#')
                    || version.is_empty()
                    || version.contains('@')
                {
                    return Err("invalid package label".into());
                }
                packages += 1;
            }
        }
    }
    if packages == 0 {
        return Err("empty package selection".into());
    }
    Ok(view)
}

// Serde's BTreeMap accepts repeated keys. This narrow second check keeps
// repeated role names from silently replacing an earlier reference.
fn decode(bytes: &[u8]) -> Result<Delivery> {
    #[derive(Deserialize)]
    struct Row {
        #[serde(rename = "roles")]
        _roles: Option<Roles>,
    }
    #[derive(Deserialize)]
    struct Objects {
        #[serde(rename = "records")]
        _records: Vec<Row>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    #[serde(untagged)]
    enum Roles {
        Root {
            #[serde(rename = "root")]
            _root: String,
        },
        Edge {
            #[serde(rename = "from")]
            _from: String,
            #[serde(rename = "to")]
            _to: String,
            #[serde(rename = "alias")]
            _alias: String,
            #[serde(rename = "target")]
            _target: String,
        },
    }
    let data: Delivery = serde_json::from_slice(bytes)?;
    let _: Objects = serde_json::from_slice(bytes)?;
    Ok(data)
}

fn select(view: &View<'_>, query: &str, reverse: bool) -> Result<Delivery> {
    let mut matching = view
        .records()
        .filter(|r| r.kind() == "package")
        .filter(|r| {
            if let Some(id) = query.strip_prefix('#') {
                return r.id() == id;
            }
            named(r) == query || named(r).split_once('@').unwrap().0 == query
        });
    let seed = matching.next().ok_or("package not found, use list")?.id();
    if matching.next().is_some() {
        return Err("ambiguous package, use list and choose '#local_id'".into());
    }

    let (start, end, contract) = if reverse {
        ("to", "from", IMPACT.contract)
    } else {
        ("from", "to", DEPS.contract)
    };
    let mut adjacent = BTreeMap::<_, Vec<_>>::new();
    for edge in view.records() {
        if let Some(id) = edge.role(start) {
            adjacent
                .entry(id)
                .or_default()
                .push(edge.role(end).unwrap());
        }
    }
    let mut pending = vec![seed];
    let mut packages = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if packages.insert(id)
            && let Some(next) = adjacent.get(id)
        {
            pending.extend(next);
        }
    }
    // Cargo traversal follows package dependencies. Meros's projection
    // follows the actual role references and also retains shared labels.
    let mut slice =
        view.select(|r| r.id() == seed || r.role(start).is_some_and(|id| packages.contains(id)));
    slice.contract = contract.into();
    let anchor = (0..)
        .map(|i| format!("q{i}"))
        .find(|id| view.get(id).is_none())
        .unwrap();
    slice.records.push(Record::Relation {
        id: anchor,
        kind: "selection".into(),
        roles: [("root".into(), seed.into())].into(),
    });
    validate(&slice)?;
    Ok(slice)
}

fn table(view: &View<'_>, edges: bool) -> Result<String> {
    let mut text = String::new();
    for record in view.records() {
        if !edges && record.kind() == "package" {
            writeln!(text, "#{}\t{}", record.id(), named(record))?;
        } else if edges && record.role("from").is_some() {
            let item = |role| view.get(record.role(role).unwrap()).unwrap();
            let (a, b) = (item("from"), item("to"));
            writeln!(
                text,
                "#{}\t#{}\t{}\t#{}\t{}\t{}\t{}\t{}",
                record.id(),
                a.id(),
                named(a),
                b.id(),
                named(b),
                record.kind(),
                named(item("alias")),
                named(item("target"))
            )?;
        }
        if text.len() as u64 > MAX_BYTES {
            return Err("report exceeds 64 MiB".into());
        }
    }
    Ok(text)
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    // Cargo passes the subcommand name as its first argument.
    let args = match args.as_slice() {
        [name, tail @ ..] if name == "impact-map" => tail,
        other => other,
    };
    let (mode, query) = match args {
        [one] if one == "--version" || one == "-V" => {
            println!("cargo-impact-map {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        [one] if one == "--help" || one == "-h" => {
            println!("{USAGE}");
            return Ok(());
        }
        [one] if matches!(one.as_str(), "export" | "list" | "edges" | "diff") => (one.as_str(), ""),
        [op, query] if matches!(op.as_str(), "deps" | "impact" | "diff") && !query.is_empty() => {
            (op.as_str(), query.as_str())
        }
        _ => return Err(USAGE.into()),
    };
    let limit = if mode == "diff" {
        2 * MAX_BYTES
    } else {
        MAX_BYTES
    };
    let mut input = Vec::new();
    io::stdin().lock().take(limit + 1).read_to_end(&mut input)?;
    if input.len() as u64 > limit {
        return Err("input limit exceeded".into());
    }
    let mut output = if mode == "diff" {
        delta::compare(&input, query)?
    } else if mode == "export" {
        serde_json::to_vec(&metadata::export(&input)?)?
    } else {
        let data = decode(&input)?;
        let view = validate(&data)?;
        if mode == "list" || mode == "edges" {
            table(&view, mode == "edges")?.into_bytes()
        } else {
            if data.contract != SNAPSHOT.contract {
                return Err("query requires the original snapshot".into());
            }
            serde_json::to_vec(&select(&view, query, mode == "impact")?)?
        }
    };
    if !matches!(mode, "list" | "edges") {
        output.push(b'\n');
    }
    if output.len() as u64 > MAX_BYTES {
        return Err("output exceeds 64 MiB".into());
    }
    io::stdout().lock().write_all(&output)?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cargo-impact-map: {e}");
            ExitCode::FAILURE
        }
    }
}
