use meros_graph::{Delivery, GraphError, Kind, Profile, Record, RecordError};

const REVIEWS: Profile = Profile {
    contract: "local/citations/1",
    kinds: &[
        ("page", Kind::Named),
        (
            "citation",
            Kind::Relation(&[("from", "page"), ("to", "page")]),
        ),
        (
            "review",
            Kind::Relation(&[("subject", "citation"), ("next", "review")]),
        ),
    ],
    max_records: 7,
};

fn relation(id: &str, kind: &str, targets: [(&str, &str); 2]) -> Record {
    Record::Relation {
        id: id.into(),
        kind: kind.into(),
        roles: targets
            .map(|(role, target)| (role.into(), target.into()))
            .into(),
    }
}

fn reviews(first_target: &str) -> Delivery {
    let page = |id: &str| Record::Named {
        id: id.into(),
        kind: "page".into(),
        name: "same title".into(),
    };
    Delivery::new(
        &REVIEWS,
        vec![
            relation("x", "review", [("subject", "second"), ("next", "y")]),
            relation("z", "review", [("subject", "first"), ("next", "z")]),
            relation("y", "review", [("subject", "second"), ("next", "x")]),
            relation("first", "citation", [("from", "a"), ("to", first_target)]),
            relation("second", "citation", [("from", "a"), ("to", "b")]),
            page("b"),
            page("a"),
        ],
    )
}

#[test]
fn a_review_picks_one_parallel_citation_even_in_a_cycle() {
    let source = reviews("b");
    let view = source.check(&REVIEWS).unwrap();
    let subject = view.get("x").unwrap().role("subject").unwrap();
    let citation = view.select(|row| row.id() == subject);
    assert_eq!(
        citation.records.iter().map(Record::id).collect::<Vec<_>>(),
        ["a", "b", "second"]
    );
    let thread = view.select(|row| row.id() == "x");
    assert_eq!(
        thread.records.iter().map(Record::id).collect::<Vec<_>>(),
        ["a", "b", "second", "x", "y"]
    );
    let checked = thread.check(&REVIEWS).unwrap();
    assert_eq!(
        checked.select(|row| row.id() == "y").records,
        thread.records
    );
}

#[test]
fn a_wrong_target_kind_outside_the_review_cycle_rejects_the_delivery() {
    let source = reviews("second");
    assert_eq!(
        source.check(&REVIEWS).err(),
        Some(GraphError::Record {
            record_index: 3,
            id: "first".into(),
            reason: RecordError::WrongTargetKind {
                role: "to",
                target: "second".into(),
                expected: "page",
                actual: Some("citation".into()),
            },
        })
    );
}

#[test]
fn every_three_node_two_role_selection_matches_transitive_closure() {
    const IDS: [&str; 3] = ["a", "b", "c"];
    const NODES: Profile = Profile {
        contract: "local/closure/1",
        kinds: &[(
            "node",
            Kind::Relation(&[("left", "node"), ("right", "node")]),
        )],
        max_records: 3,
    };

    // Each of six named roles independently chooses one of three targets.
    for code in 0..3_usize.pow(6) {
        let mut choices = code;
        let mut reach = [0u8; 3];
        let mut rows = Vec::new();
        for (i, id) in IDS.into_iter().enumerate() {
            let left = choices % 3;
            let right = choices / 3 % 3;
            choices /= 9;
            reach[i] = (1 << i) | (1 << left) | (1 << right);
            rows.push(relation(
                id,
                "node",
                [("left", IDS[left]), ("right", IDS[right])],
            ));
        }
        let source = Delivery::new(&NODES, rows);
        let view = source.check(&NODES).unwrap();

        // Warshall's algorithm on bit masks, independent of View's traversal.
        for k in 0..3 {
            for i in 0..3 {
                if reach[i] & (1 << k) != 0 {
                    reach[i] |= reach[k];
                }
            }
        }
        let indices = |mask: u8| (0..3).filter(move |i| mask & (1 << i) != 0);
        for roots in 0..8 {
            let selected = view.select(|row| indices(roots).any(|i| row.id() == IDS[i]));
            let closure = indices(roots).fold(0, |set, i| set | reach[i]);
            let expected: Vec<_> = indices(closure)
                .map(|i| source.records[i].clone())
                .collect();
            assert_eq!(
                selected.records, expected,
                "graph {code}, roots {roots:03b}"
            );
        }
    }
}
