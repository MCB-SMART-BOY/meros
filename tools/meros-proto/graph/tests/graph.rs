use meros_graph::{Delivery, GraphError, Kind, Profile, Record};

const PROFILE: Profile = Profile {
    contract: "local/ref/1",
    kinds: &[
        ("entry", Kind::Named),
        ("link", Kind::Relation(&[("target", "entry")])),
    ],
    max_records: 3,
};

fn entry(id: &str) -> Record {
    Record::Named {
        id: id.into(),
        kind: "entry".into(),
        name: "same".into(),
    }
}

fn link(target: &str) -> Record {
    Record::Relation {
        id: "r".into(),
        kind: "link".into(),
        roles: [("target".into(), target.into())].into(),
    }
}

#[test]
fn in_memory_graph_needs_no_parser() {
    let source = Delivery::new(&PROFILE, vec![link("b"), entry("a"), entry("b")]);
    let view = source.check(&PROFILE).unwrap();
    assert_eq!(view.get("r").unwrap().role("target"), Some("b"));
    let selected = view.select(|row| row.id() == "r");
    assert_eq!(selected.records, [entry("b"), link("b")]);
    assert!(selected.check(&PROFILE).is_ok());
}

#[test]
fn check_reports_the_first_invalid_record_or_header() {
    let mut data = Delivery::new(&PROFILE, vec![entry("a"), entry("a"), link("missing")]);
    assert_eq!(
        data.check(&PROFILE).err(),
        Some(GraphError::DuplicateId("a"))
    );
    data.records[1] = entry("a.");
    assert_eq!(data.check(&PROFILE).err(), Some(GraphError::InvalidId));
    data.records[1] = entry("b");
    assert_eq!(
        data.check(&PROFILE).err(),
        Some(GraphError::InvalidRole {
            id: "r",
            role: "target"
        })
    );
    data.records[2] = Record::Named {
        id: "x".into(),
        kind: "entry".into(),
        name: String::new(),
    };
    assert_eq!(
        data.check(&PROFILE).err(),
        Some(GraphError::InvalidRecord("x"))
    );
    data.records.push(entry("c"));
    assert_eq!(data.check(&PROFILE).err(), Some(GraphError::RecordLimit));
    data.contract.clear();
    assert_eq!(
        data.check(&PROFILE).err(),
        Some(GraphError::UnknownWireOrContract)
    );
}

#[test]
fn selection_preserves_distinct_relation_instances_and_cycles() {
    let profile = Profile {
        contract: "local/review/1",
        kinds: &[
            ("entry", Kind::Named),
            (
                "action",
                Kind::Relation(&[("actor", "entry"), ("item", "entry"), ("next", "action")]),
            ),
        ],
        max_records: 7,
    };
    let action = |id: &str, next: &str| Record::Relation {
        id: id.into(),
        kind: "action".into(),
        roles: [
            ("actor".into(), "x".into()),
            ("item".into(), "y".into()),
            ("next".into(), next.into()),
        ]
        .into(),
    };
    let data = Delivery::new(
        &profile,
        vec![
            action("u", "v"),
            action("v", "u"),
            action("w", "u"),
            entry("y"),
            entry("x"),
            entry("z"),
        ],
    );
    let view = data.check(&profile).unwrap();
    let selected = view.select(|row| row.id() == "w");
    let subset = selected.check(&profile).unwrap();
    assert_eq!(
        subset.records().map(Record::id).collect::<Vec<_>>(),
        ["u", "v", "w", "x", "y"]
    );
    assert_eq!(
        subset.select(|row| row.id() == "w").records,
        selected.records
    );
    let repeated = view.select(|row| row.id() == "u");
    assert_eq!(
        repeated.records,
        [action("u", "v"), action("v", "u"), entry("x"), entry("y")]
    );
    assert!(view.select(|_| false).records.is_empty());
}

#[test]
fn an_unselected_invalid_target_blocks_the_view() {
    let source = Delivery::new(&PROFILE, vec![entry("a"), link("r")]);
    assert_eq!(
        source.check(&PROFILE).err(),
        Some(GraphError::InvalidRole {
            id: "r",
            role: "target"
        })
    );
}

#[cfg(feature = "std")]
#[test]
fn host_errors_retain_the_local_id() {
    let source = Delivery::new(&PROFILE, vec![entry("a"), entry("a")]);
    let err = source.validate(&PROFILE).err().unwrap();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(err.to_string(), "duplicate local id a");
}
