use meros_proto::{
    Delivery, GraphError, Kind, Profile, Record, RecordError, read_json, write_json,
};

const PROFILE: Profile = Profile {
    contract: "local/steps/1",
    kinds: &[
        ("item", Kind::Named),
        (
            "step",
            Kind::Relation(&[("item", "item"), ("next", "step")]),
        ),
    ],
    max_records: 5,
};

fn item(id: &str) -> Record {
    Record::Named {
        id: id.into(),
        kind: "item".into(),
        name: "same name".into(),
    }
}

fn step(id: &str, next: &str) -> Record {
    Record::Relation {
        id: id.into(),
        kind: "step".into(),
        roles: [("item".into(), "i".into()), ("next".into(), next.into())].into(),
    }
}

#[test]
fn facade_keeps_the_graph_type_wire_bytes_and_io_errors() {
    let data = meros_graph::Delivery::new(&PROFILE, vec![step("s", "s"), item("i")]);
    let mut out = Vec::new();
    write_json(&mut out, &data, 1024).unwrap();
    assert_eq!(
        out,
        br#"{"wire":"meros-trial/1","contract":"local/steps/1","records":[{"id":"s","kind":"step","roles":{"item":"i","next":"s"}},{"id":"i","kind":"item","name":"same name"}]}"#
    );
    let mut decoded: Delivery = read_json(&out[..], 1024).unwrap();
    let view: meros_graph::View<'_> = decoded.validate(&PROFILE).unwrap();
    assert_eq!(view.select(|row| row.id() == "i").records, [item("i")]);

    decoded.records.pop();
    let checked: std::io::Result<meros_proto::View<'_>> = decoded.validate(&PROFILE);
    let error = checked.err().unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    let graph = error
        .get_ref()
        .unwrap()
        .downcast_ref::<GraphError>()
        .unwrap();
    let reason = RecordError::MissingTarget {
        role: "item",
        target: Some("i".into()),
        expected: "item",
    };
    assert_eq!(
        std::error::Error::source(&error)
            .unwrap()
            .downcast_ref::<RecordError>(),
        Some(&reason)
    );
    assert_eq!(
        *graph,
        GraphError::Record {
            record_index: 0,
            id: "s".into(),
            reason
        }
    );
    assert_eq!(
        serde_json::to_value(graph).unwrap(),
        serde_json::json!({
            "code":"record", "record_index":0, "id":"s",
            "reason":{"code":"missing_target", "role":"item", "target":"i", "expected":"item"}
        })
    );
}

#[test]
fn wire_requires_exact_objects_and_a_known_contract() {
    for json in [
        r#"["meros-trial/1","local/steps/1",[]]"#,
        r#"{"wire":"meros-trial/1","contract":"local/steps/1","records":[],"more":true}"#,
        r#"{"wire":"meros-trial/1","contract":"local/steps/1","records":[["i","item","name"]]}"#,
        r#"{"wire":"meros-trial/1","contract":"local/steps/1","records":[{"id":"i","kind":"item","name":"I","roles":{}}]}"#,
    ] {
        assert!(
            read_json::<Delivery>(json.as_bytes(), json.len()).is_err(),
            "{json}"
        );
        let nested = format!("[{json}]");
        assert!(read_json::<Vec<Delivery>>(nested.as_bytes(), nested.len()).is_err());
    }
    let mut delivery = Delivery::new(&PROFILE, vec![]);
    assert!(delivery.validate(&PROFILE).is_ok());
    delivery.wire.push('0');
    assert!(delivery.validate(&PROFILE).is_err());
    delivery.wire.pop();
    delivery.contract.push('0');
    assert!(delivery.validate(&PROFILE).is_err());
}

#[test]
fn closure_preserves_parallel_instances_and_terminates_on_cycles() {
    let source = Delivery::new(
        &PROFILE,
        vec![
            step("q", "a"),
            step("p", "a"),
            step("b", "a"),
            step("a", "b"),
            item("i"),
        ],
    );
    let mut bytes = Vec::new();
    write_json(&mut bytes, &source, 1024).unwrap();
    let decoded: Delivery = read_json(&bytes[..], 1024).unwrap();
    let view = decoded.validate(&PROFILE).unwrap();
    assert_eq!(
        view.records().map(Record::id).collect::<Vec<_>>(),
        ["a", "b", "i", "p", "q"]
    );
    assert!(view.select(|_| false).records.is_empty());
    let selected = view.select(|r| r.id() == "q");
    let subset = selected.validate(&PROFILE).unwrap();
    assert_eq!(
        selected.records,
        [step("a", "b"), step("b", "a"), item("i"), step("q", "a")]
    );
    assert_eq!(subset.get("q").unwrap().role("next"), Some("a"));
    assert_eq!(subset.select(|r| r.id() == "q").records, selected.records);
}

#[test]
fn identity_and_size_limits_apply_to_the_whole_input() {
    let longest = "a".repeat(32);
    assert!(
        Delivery::new(&PROFILE, vec![item(&longest), item("0_-")])
            .validate(&PROFILE)
            .is_ok()
    );
    for bad in ["", "a b", "a.b", "文", &"a".repeat(33)] {
        assert!(
            Delivery::new(&PROFILE, vec![item(bad)])
                .validate(&PROFILE)
                .is_err()
        );
    }
    let mut full = Delivery::new(&PROFILE, (0..5).map(|i| item(&i.to_string())).collect());
    assert!(full.validate(&PROFILE).is_ok());
    full.records.push(item("5"));
    assert!(full.validate(&PROFILE).is_err());
}

#[test]
fn unrelated_rows_are_checked_before_selection() {
    // A complete self-cycle is valid on its own. An unused malformed row still invalidates it.
    let mut input = Delivery::new(&PROFILE, vec![step("s", "s"), item("i")]);
    assert!(input.validate(&PROFILE).is_ok());
    for bad in [
        item("s"),
        step("x", "missing"),
        step("x", "i"),
        Record::Named {
            id: "x".into(),
            kind: "item".into(),
            name: String::new(),
        },
        Record::Named {
            id: "x".into(),
            kind: "step".into(),
            name: "X".into(),
        },
        Record::Named {
            id: "x".into(),
            kind: "unknown".into(),
            name: "X".into(),
        },
        Record::Relation {
            id: "x".into(),
            kind: "step".into(),
            roles: [("next".into(), "s".into())].into(),
        },
    ] {
        input.records.push(bad);
        assert!(input.validate(&PROFILE).is_err(), "{input:?}");
        input.records.pop();
    }
}

#[test]
fn duplicate_required_roles_cannot_mask_a_dangling_reference() {
    // A validator iterating only the required entries would check "item" twice
    // and allow a later selection to traverse an unresolved "next".
    let malformed = Profile {
        kinds: &[
            ("item", Kind::Named),
            (
                "step",
                Kind::Relation(&[("item", "item"), ("item", "item")]),
            ),
        ],
        ..PROFILE
    };
    let delivery = Delivery::new(&malformed, vec![step("s", "missing"), item("i")]);
    assert!(delivery.validate(&malformed).is_err());
}
