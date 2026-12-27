//! Review a proposed dependency change using only an in-memory graph.
//! The printed task names are public fixtures. A real UI must check visibility.

use meros_dag::{Dag, DagError};

fn main() -> Result<(), DagError<&'static str>> {
    // Rows list each task followed by the prerequisites it declares.
    let mut tasks = Dag::build([
        ("handoff", vec!["review"]),
        ("prepare", vec![]),
        ("review", vec!["prepare"]),
        ("verify", vec![]),
    ])?;
    println!("Before   {}", tasks.order().join(", "));

    // An agent proposes waiting for review before preparing the work.
    // Exact edges run from prerequisite to dependent.
    match tasks.plan_changes([], [("review", "prepare")]) {
        Err(DagError::Cycle {
            unresolved,
            witness,
        }) => {
            assert_eq!(unresolved, "handoff");
            assert_eq!(&*witness, &["prepare", "review", "prepare"]);
            println!("Blocked  {unresolved}");
            println!("Cycle    {}", witness.join(" -> "));
        }
        Err(other) => return Err(other),
        Ok(_) => panic!("review already requires preparation"),
    }

    // The reviewer wants verification before handoff. A complete replacement
    // row must also keep the existing prerequisite, review.
    let change = tasks.plan([("handoff", ["review", "verify"])])?;
    assert_eq!(change.added(), &[("verify", "handoff")]);
    assert!(change.removed().is_empty());
    assert_eq!(tasks.order(), &["prepare", "review", "handoff", "verify"]);
    for (from, to) in change.added() {
        println!("Add      {from} -> {to}");
    }

    // This fixture models an approved change. No tasks are executed.
    tasks.apply(&change)?;
    assert_eq!(tasks.order(), &["prepare", "review", "verify", "handoff"]);
    println!("After    {}", tasks.order().join(", "));
    Ok(())
}
