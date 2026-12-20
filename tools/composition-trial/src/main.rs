//! Load trusted citation-review fixtures only. Wire validation belongs to the independent tools.
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, fs, io};

use meros::Multiplicity::{ExactlyOne, OneOrMore};
use meros::Provenance::Declared;
use meros::RoleTarget::{Data, RelationOf};
use meros::{ObjectId, ObjectRead, Store, StoreSnapshot};
use serde::Deserialize;
use serde_json::json;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Names = BTreeMap<ObjectId, String>;
type Roles = BTreeMap<String, String>;
const WIRE: &str = "meros-trial/1";
const CONTRACT: &str = "urn:example:meros:citation-review:1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    wire: String,
    contract: String,
    records: Vec<Record>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Record {
    Document { id: String, name: String },
    Person { id: String, name: String },
    Citation { id: String, roles: Roles },
    Review { id: String, roles: Roles },
}

struct Document(String);
struct Person(String);

fn load(input: Fixture, team: bool) -> Result<(Store, Names)> {
    if input.wire != WIRE || input.contract != CONTRACT {
        return Err("unknown trial envelope".into());
    }
    let mut store = Store::new();
    store.register_type::<Document>("document")?;
    store.register_type::<Person>("person")?;
    let citation = store.register_schema(
        "citation",
        [
            ("source", Data("document".into()), ExactlyOne),
            ("target", Data("document".into()), ExactlyOne),
        ],
    )?;
    let reviewers = if team { OneOrMore } else { ExactlyOne };
    store.register_schema(
        "review",
        [
            ("subject", RelationOf(citation), ExactlyOne),
            ("reviewer", Data("person".into()), reviewers),
            ("report", Data("document".into()), ExactlyOne),
        ],
    )?;

    // One transaction, with dependencies inserted before their consumers.
    let expected = input.records.len() + usize::from(team);
    let mut tx = store.begin_transaction();
    let mut ids = BTreeMap::new();
    let mut citations = Vec::new();
    let mut reviews = Vec::new();
    for record in input.records {
        match record {
            Record::Document { id, name } => {
                ids.insert(id, tx.insert(Document(name), Declared)?);
            }
            Record::Person { id, name } => {
                ids.insert(id, tx.insert(Person(name), Declared)?);
            }
            Record::Citation { id, roles } => citations.push((id, roles)),
            Record::Review { id, roles } => reviews.push((id, roles)),
        }
    }
    if team {
        if !reviews.iter().any(|(id, _)| id == "v1") {
            return Err("team fixture requires review v1".into());
        }
        ids.insert("Q".into(), tx.insert(Person("李四".into()), Declared)?);
    }
    for (kind, records) in [("citation", citations), ("review", reviews)] {
        for (id, roles) in records {
            let mut bindings = Vec::new();
            for (role, target) in &roles {
                bindings.push((role.as_str(), *ids.get(target).ok_or("unknown target")?));
            }
            if team && id == "v1" {
                bindings.push(("reviewer", ids["Q"]));
            }
            let object = tx.insert_relation(kind, &bindings, Declared)?.object_id();
            ids.insert(id, object);
        }
    }
    if ids.len() != expected {
        return Err("duplicate local id".into());
    }
    tx.commit()?;
    let names = ids.into_iter().map(|(name, id)| (id, name)).collect();
    Ok((store, names))
}

fn select(view: StoreSnapshot<'_, Store>) -> Result<BTreeSet<ObjectId>> {
    let mut pending: Vec<_> = view.relations_of("review")?.collect();
    let mut selected = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if selected.insert(id) && view.relation_schema(id).is_some() {
            pending.extend(view.bindings_of(id)?.map(|(_, target)| target));
        }
    }
    Ok(selected)
}

fn deliver(
    view: StoreSnapshot<'_, Store>,
    names: &Names,
    ids: impl IntoIterator<Item = ObjectId>,
) -> Result<Vec<u8>> {
    let mut records = Vec::new();
    for id in ids {
        let local = &names[&id];
        if let Some(kind) = view.relation_schema(id) {
            let mut roles = BTreeMap::new();
            for (role, target) in view.bindings_of(id)? {
                let name = &names[&target];
                if let Some(first) = roles.insert(role, name) {
                    return Err(format!(
                        "cannot deliver {local} at revision {}: duplicate role {role} ({first}, {name})",
                        view.revision().as_u64()
                    ).into());
                }
            }
            records.push(json!({"id": local, "kind": kind, "roles": roles}));
        } else {
            let kind = view.type_key(id).ok_or("missing type")?;
            let name = match kind {
                "document" => &view.get::<Document>(id)?.0,
                "person" => &view.get::<Person>(id)?.0,
                _ => return Err("unsupported data type".into()),
            };
            records.push(json!({"id": local, "kind": kind, "name": name}));
        }
    }
    let envelope = json!({"wire": WIRE, "contract": CONTRACT, "records": records});
    Ok(serde_json::to_vec(&envelope)?)
}

fn run() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let out = PathBuf::from(args.next().ok_or("missing output directory")?);
    let team = match args.next() {
        None => false,
        Some(arg) if arg == "team" && args.next().is_none() => true,
        _ => return Err("usage: composition-trial OUTDIR [team]".into()),
    };
    if fs::read_dir(&out)?.next().is_some() {
        return Err("expected an empty output directory".into());
    }

    let (store, names) = load(serde_json::from_reader(io::stdin().lock())?, team)?;
    let view = store.snapshot();
    let selected = deliver(view, &names, select(view)?)?;
    let full = deliver(view, &names, view.object_ids())?;

    // Keep local Store identifiers and the reverse-index check out of both deliveries.
    let ids: BTreeMap<_, _> = names.iter().map(|(id, name)| (name, id.as_raw())).collect();
    let mut counts = BTreeMap::new();
    for id in view.relations_of("citation")? {
        let count = view.involving_role("review", "subject", id)?.count();
        counts.insert(&names[&id], count);
    }
    let audit = json!({"revision": view.revision().as_u64(), "ids": ids, "counts": counts});
    fs::write(out.join("audit.json"), serde_json::to_vec(&audit)?)?;
    fs::write(out.join("selected.json"), selected)?;
    fs::write(out.join("full.json"), full)?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
