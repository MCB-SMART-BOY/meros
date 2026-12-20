use meros_proto_graph::{Delivery, GraphError, Kind, Profile, Record};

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
