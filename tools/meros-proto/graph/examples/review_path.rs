//! Explain why a particular document accompanies a review.
//! This is the citation-review sample from the meros-proto host, in memory.
use meros_graph::{Delivery, GraphError, Kind, Profile, Record, View};
use std::collections::{BTreeMap, VecDeque, btree_map::Entry};

const REVIEWS: Profile = Profile {
    contract: "urn:example:meros:citation-review:1",
    kinds: &[
        ("document", Kind::Named),
        ("person", Kind::Named),
        (
            "citation",
            Kind::Relation(&[("source", "document"), ("target", "document")]),
        ),
        (
            "review",
            Kind::Relation(&[
                ("reviewer", "person"),
                ("subject", "citation"),
                ("report", "document"),
            ]),
        ),
    ],
    max_records: 128,
};

fn named(id: &str, kind: &str, name: &str) -> Record {
    Record::Named {
        id: id.into(),
        kind: kind.into(),
        name: name.into(),
    }
}

fn relation<const N: usize>(id: &str, kind: &str, roles: [(&str, &str); N]) -> Record {
    Record::Relation {
        id: id.into(),
        kind: kind.into(),
        roles: roles.map(|(key, value)| (key.into(), value.into())).into(),
    }
}

fn batch(first_target: &str) -> Delivery {
    let review = |id| {
        relation(
            id,
            "review",
            [("subject", "r2"), ("reviewer", "P"), ("report", "E")],
        )
    };
    let citation = |id, target| relation(id, "citation", [("source", "A"), ("target", target)]);
    Delivery::new(
        &REVIEWS,
        vec![
            review("v2"),
            citation("r1", first_target),
            named("P", "person", "张三"),
            named("B", "document", "压测记录"),
            review("v1"),
            named("E", "document", "评审报告"),
            named("A", "document", "缓存设计"),
            citation("r2", "B"),
        ],
    )
}

// The application chooses to explain a selection with a shortest path.
// Breadth-first traversal records one incoming role per discovered ID.
// Reconstruct only the requested path, even with cycles or shared targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step<'a> {
    from: &'a str,
    role: &'a str,
    to: &'a str,
}

fn path<'a>(view: &'a View<'_>, start: &str, goal: &str) -> Option<Vec<Step<'a>>> {
    let start = view.get(start)?.id();
    let mut queue = VecDeque::from([start]);
    let mut via = BTreeMap::from([(start, None::<Step>)]);
    while let Some(id) = queue.pop_front() {
        if id == goal {
            let mut steps = Vec::new();
            let mut cursor = id;
            while let Some(step) = via[cursor] {
                steps.push(step);
                cursor = step.from;
            }
            steps.reverse();
            return Some(steps);
        }
        if let Record::Relation { roles, .. } = view.get(id)? {
            for (role, to) in roles {
                if let Entry::Vacant(slot) = via.entry(to.as_str()) {
                    slot.insert(Some(Step { from: id, role, to }));
                    queue.push_back(to);
                }
            }
        }
    }
    None
}

fn main() -> Result<(), GraphError> {
    let data = batch("B");
    let view = data.check(&REVIEWS)?;
    let copy = view.select(|row| row.kind() == "review");
    let ids: Vec<_> = copy.records.iter().map(Record::id).collect();
    println!("retained = {}", ids.join(" "));

    let start = "v1";
    let steps = path(&view, start, "B").expect("the reviewed citation targets B");
    print!("{start}");
    for step in steps {
        print!(" --{}--> {}", step.role, step.to);
    }
    println!();
    Ok(())
}

#[test]
fn only_the_reviewed_occurrence_explains_the_target() {
    use meros_graph::RecordError;

    let data = batch("B");
    let view = data.check(&REVIEWS).unwrap();
    assert_eq!(
        path(&view, "v1", "B").unwrap(),
        [
            Step {
                from: "v1",
                role: "subject",
                to: "r2"
            },
            Step {
                from: "r2",
                role: "target",
                to: "B"
            },
        ]
    );
    assert_eq!(path(&view, "v1", "r1"), None);
    assert_eq!(path(&view, "B", "v1"), None);

    // The unselected citation still has to resolve before we get any view.
    assert_eq!(
        batch("missing").check(&REVIEWS).err(),
        Some(GraphError::Record {
            record_index: 1,
            id: "r1".into(),
            reason: RecordError::MissingTarget {
                role: "target",
                target: Some("missing".into()),
                expected: "document",
            },
        })
    );
}

#[test]
fn a_shorter_route_wins_and_a_cycle_terminates() {
    let nodes = Profile {
        contract: "example/routes/1",
        kinds: &[(
            "node",
            Kind::Relation(&[("next", "node"), ("shortcut", "node")]),
        )],
        max_records: 3,
    };
    let node = |id, next, shortcut| relation(id, "node", [("next", next), ("shortcut", shortcut)]);
    let data = Delivery::new(
        &nodes,
        vec![
            node("a", "b", "c"),
            node("b", "a", "c"),
            node("c", "c", "c"),
        ],
    );
    let view = data.check(&nodes).unwrap();
    assert_eq!(
        path(&view, "a", "c").unwrap(),
        [Step {
            from: "a",
            role: "shortcut",
            to: "c"
        }]
    );
    assert_eq!(path(&view, "b", "b"), Some(vec![]));
    assert_eq!(path(&view, "c", "a"), None);
    assert_eq!(path(&view, "missing", "missing"), None);
}
