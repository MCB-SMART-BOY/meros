use meros_graph::{Delivery, GraphError, Kind, Profile, Record, RecordError};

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

fn relation<const N: usize>(bindings: [(&str, &str); N]) -> Record {
    Record::Relation {
        id: "r".into(),
        kind: "link".into(),
        roles: bindings
            .map(|(key, value)| (key.into(), value.into()))
            .into(),
    }
}

fn link(target: &str) -> Record {
    relation([("target", target)])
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

fn at(record_index: usize, id: &str, reason: RecordError) -> GraphError {
    GraphError::Record {
        record_index,
        id: id.into(),
        reason,
    }
}

#[test]
fn headers_and_all_ids_precede_the_first_broken_reference() {
    let mut data = Delivery::new(&PROFILE, vec![link("a"), entry("b"), entry("b")]);
    let reject = |data: &Delivery| data.check(&PROFILE).err().unwrap();
    assert_eq!(reject(&data), at(2, "b", RecordError::DuplicateId));
    data.records[2] = entry("bad.");
    assert_eq!(reject(&data), GraphError::InvalidId { record_index: 2 });
    data.records.swap(0, 2);
    assert_eq!(reject(&data), GraphError::InvalidId { record_index: 0 });
    data.records.push(entry("c"));
    assert_eq!(
        reject(&data),
        GraphError::RecordLimit {
            actual: 4,
            limit: 3
        }
    );
    data.contract.clear();
    assert_eq!(reject(&data), GraphError::UnknownContract);
    data.wire.clear();
    assert_eq!(reject(&data), GraphError::UnknownWire);
}

#[test]
fn record_failures_identify_the_field_without_copying_the_name() {
    let named = |kind: &str, name: &str| Record::Named {
        id: "x".into(),
        kind: kind.into(),
        name: name.into(),
    };
    for (row, expected) in [
        (named("unknown", "private"), RecordError::UnknownKind),
        (named("entry", ""), RecordError::EmptyName),
        (named("link", "private"), RecordError::ExpectedRoles),
        (
            Record::Relation {
                id: "x".into(),
                kind: "entry".into(),
                roles: Default::default(),
            },
            RecordError::ExpectedName,
        ),
    ] {
        let data = Delivery::new(&PROFILE, vec![entry("a"), row]);
        assert_eq!(data.check(&PROFILE).err(), Some(at(1, "x", expected)));
    }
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
fn invalid_references_preserve_the_expected_kind_and_target_when_safe() {
    let missing = |target| RecordError::MissingTarget {
        role: "target",
        target,
        expected: "entry",
    };
    for (id, reason) in [
        ("b", missing(Some("b".into()))),
        ("invalid/target", missing(None)),
        (
            "r",
            RecordError::WrongTargetKind {
                role: "target",
                target: "r".into(),
                expected: "entry",
                actual: Some("link".into()),
            },
        ),
    ] {
        let source = Delivery::new(&PROFILE, vec![entry("a"), link(id)]);
        assert_eq!(source.check(&PROFILE).err(), Some(at(1, "r", reason)));
    }
}

#[test]
fn role_errors_distinguish_omissions_from_untrusted_keys() {
    let unsafe_key = "x\n\u{1b}[0msecret/\u{2028}".repeat(200);
    let reject = |row| {
        Delivery::new(&PROFILE, vec![entry("a"), row])
            .check(&PROFILE)
            .err()
            .unwrap()
    };
    let unknown = |role_index, role| at(1, "r", RecordError::UnknownRole { role_index, role });
    assert_eq!(
        reject(relation([])),
        at(1, "r", RecordError::MissingRole { role: "target" })
    );
    let unrecognized = reject(relation([("private_key", "a")]));
    assert_eq!(unrecognized, unknown(0, Some("private_key".into())));
    assert!(!format!("{unrecognized:?}").contains("private_key"));
    // Wrong cardinality is rejected before dereferencing the first role.
    let err = reject(relation([("target", "absent"), (&unsafe_key, "a")]));
    assert_eq!(err, unknown(1, None));
    let message = err.to_string();
    assert!(!message.contains("secret"));
    assert!(!message.contains(char::is_control));
    assert!(message.len() < 160);
}

#[test]
fn a_repeated_profile_role_is_not_an_omitted_binding() {
    let malformed = Profile {
        kinds: &[(
            "link",
            Kind::Relation(&[("target", "link"), ("target", "link")]),
        )],
        ..PROFILE
    };
    let data = Delivery::new(&malformed, vec![link("r")]);
    assert_eq!(
        data.check(&malformed).err(),
        Some(at(0, "r", RecordError::DuplicateProfileRole))
    );
}

#[test]
fn profile_labels_are_bounded_and_escaped_for_display() {
    let role = "role\n\u{1b}\u{2028}名字名字名字名字名字名字名字名字名字名字";
    let message = RecordError::MissingRole { role }.to_string();
    assert!(!message.contains(char::is_control));
    assert_eq!(message.lines().count(), 1);
    assert!(!message.contains('\u{2028}'));
    assert!(message.contains(r"role\n"));
    assert!(!message.contains("名字名字名字名字名字"));
}

#[cfg(feature = "std")]
#[test]
fn host_error_keeps_the_owned_diagnostic_and_record_source_after_input_is_dropped() {
    use std::error::Error;
    let err = Delivery::new(&PROFILE, vec![entry("a"), entry("a")])
        .validate(&PROFILE)
        .err()
        .unwrap();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(
        err.get_ref().unwrap().downcast_ref::<GraphError>(),
        Some(&at(1, "a", RecordError::DuplicateId))
    );
    assert_eq!(
        err.source().unwrap().downcast_ref::<RecordError>(),
        Some(&RecordError::DuplicateId)
    );
}
