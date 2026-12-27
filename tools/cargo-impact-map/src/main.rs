//! Read Cargo's resolved package dependencies once. Hand off the graph to
//! disconnected consumers, keeping scope-specific relations independent.
mod delta;
mod error;
mod metadata;

use error::Error;
use meros_graph::{Delivery, Kind, Profile, Record, View};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsString,
    fmt::Write as _,
    io::{self, Read, Write},
    process::ExitCode,
};

type Result<T> = std::result::Result<T, Error>;
const USAGE: &str = "cargo-impact-map [--diagnostic-format=json] export | list | edges | deps PACKAGE | impact PACKAGE | diff [PACKAGE] | --version\nRead JSON from stdin. diff reads two full snapshots, old then new. PACKAGE is NAME, NAME@VERSION or '#local_id' (single snapshot only).";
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

// A versioned selector has the same shape as a package label in a
// snapshot. Neither part is restricted to Cargo names or SemVer.
fn valid_package_label(label: &str) -> bool {
    label.split_once('@').is_some_and(|(name, version)| {
        !name.is_empty() && !name.starts_with('#') && !version.is_empty() && !version.contains('@')
    })
}

fn validate(data: &Delivery) -> Result<View<'_>> {
    let profile = match data.contract.as_str() {
        c if c == DEPS.contract => &DEPS,
        c if c == IMPACT.contract => &IMPACT,
        _ => &SNAPSHOT,
    };
    let view = data.check(profile).map_err(Error::Graph)?;
    let roots = view.records().filter(|r| r.kind() == "selection").count();
    if roots != usize::from(data.contract != SNAPSHOT.contract) {
        return Err(Error::RootCount);
    }
    let mut packages = 0;
    for row in view.records() {
        if let Record::Named { name, kind, .. } = row {
            if name.chars().any(char::is_control) {
                return Err(Error::ControlCharacter(row.id().into()));
            }
            if kind == "package" {
                if !valid_package_label(name) {
                    return Err(Error::InvalidLabel(row.id().into()));
                }
                packages += 1;
            }
        }
    }
    if packages == 0 {
        return Err(Error::NoPackages);
    }
    Ok(view)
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
    let seed = matching.next().ok_or(Error::PackageNotFound)?.id();
    if matching.next().is_some() {
        return Err(Error::AmbiguousPackage);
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
            writeln!(text, "#{}\t{}", record.id(), named(record)).expect("writing to a String");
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
            )
            .expect("writing to a String");
        }
        if text.len() as u64 > MAX_BYTES {
            return Err(Error::OutputLimit);
        }
    }
    Ok(text)
}

fn write_output(output: &[u8]) -> Result<()> {
    let mut stdout = io::stdout().lock();
    stdout
        .write_all(output)
        .and_then(|_| stdout.flush())
        .map_err(Error::Write)
}

fn run(args: &[OsString], stdin: impl Read) -> Result<()> {
    let args = args
        .iter()
        .map(|arg| arg.to_str())
        .collect::<Option<Vec<_>>>()
        .ok_or(Error::InvalidArgument)?;
    let (mode, query) = match args.as_slice() {
        ["--version" | "-V"] => {
            return write_output(
                concat!("cargo-impact-map ", env!("CARGO_PKG_VERSION"), "\n").as_bytes(),
            );
        }
        ["--help" | "-h"] => return write_output(format!("{USAGE}\n").as_bytes()),
        [mode @ ("export" | "list" | "edges" | "diff")] => (*mode, ""),
        ["diff", ""] => return Err(Error::EmptyFocus),
        ["diff", query] if query.starts_with('#') => return Err(Error::LocalFocus),
        ["deps" | "impact"] | ["deps" | "impact", ""] => return Err(Error::MissingPackage),
        [mode @ ("deps" | "impact" | "diff"), query] => {
            if query.contains('@') && !valid_package_label(query) {
                return Err(Error::MalformedPackage);
            }
            (*mode, *query)
        }
        _ => return Err(Error::InvalidArgument),
    };
    let limit = if mode == "diff" {
        2 * MAX_BYTES
    } else {
        MAX_BYTES
    };
    let mut input = Vec::new();
    stdin
        .take(limit + 1)
        .read_to_end(&mut input)
        .map_err(Error::Read)?;
    if input.len() as u64 > limit {
        return Err(Error::InputLimit);
    }
    let mut output = if mode == "diff" {
        delta::compare(&input, query)?
    } else if mode == "export" {
        serde_json::to_vec(&metadata::export(&input)?).map_err(Error::Encode)?
    } else {
        let data: Delivery = serde_json::from_slice(&input).map_err(Error::Decode)?;
        let view = validate(&data)?;
        if mode == "list" || mode == "edges" {
            table(&view, mode == "edges")?.into_bytes()
        } else {
            if data.contract != SNAPSHOT.contract {
                return Err(Error::SnapshotRequired);
            }
            serde_json::to_vec(&select(&view, query, mode == "impact")?).map_err(Error::Encode)?
        }
    };
    if !matches!(mode, "list" | "edges") {
        output.push(b'\n');
    }
    if output.len() as u64 > MAX_BYTES {
        return Err(Error::OutputLimit);
    }
    write_output(&output)
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    // Cargo inserts the subcommand name before global options.
    let args = match args.as_slice() {
        [name, tail @ ..] if name == "impact-map" => tail,
        other => other,
    };
    let (json, args) = match args {
        [flag, tail @ ..] if flag == "--diagnostic-format=json" => (true, tail),
        _ => (false, args),
    };
    if let Err(error) = run(args, io::stdin().lock()) {
        let mut stderr = io::stderr().lock();
        if json {
            if serde_json::to_writer(&mut stderr, &error.diagnostic()).is_ok() {
                let _ = writeln!(stderr);
            }
        } else {
            let _ = writeln!(stderr, "cargo-impact-map: {error}");
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as _;

    #[test]
    fn invalid_arguments_leave_input_untouched() {
        for (cmd, query) in [
            ("diff", ""),
            ("diff", "#p1"),
            ("deps", ""),
            ("impact", ""),
            ("diff", "pkg@"),
            ("deps", "@1"),
            ("impact", "pkg@1@2"),
        ] {
            let input = b"not JSON";
            let mut reader = input.as_slice();
            let error = run(&[cmd.into(), query.into()], &mut reader).unwrap_err();
            assert!(matches!(
                error,
                Error::EmptyFocus
                    | Error::LocalFocus
                    | Error::MissingPackage
                    | Error::MalformedPackage
            ));
            assert_eq!(reader, input);
        }
    }

    #[test]
    fn original_failures_remain_available_even_when_the_cli_redacts_them() {
        let invalid = br#"{"wire":"meros-trial/1","contract":"cargo-impact-map/snapshot/1","records":[{"id":"r","kind":"selection","roles":{"root":"missing"}}]}"#;
        let error = delta::compare(&[invalid.as_slice(), invalid].concat(), "").unwrap_err();
        let graph = error.source().unwrap().source().unwrap();
        assert!(graph.is::<meros_graph::GraphError>());
        assert!(matches!(
            graph
                .source()
                .unwrap()
                .downcast_ref::<meros_graph::RecordError>(),
            Some(meros_graph::RecordError::MissingTarget { role: "root", .. })
        ));
        let error = delta::compare(b"{", "").unwrap_err();
        assert!(
            error
                .source()
                .unwrap()
                .source()
                .unwrap()
                .is::<serde_json::Error>()
        );
    }
}
