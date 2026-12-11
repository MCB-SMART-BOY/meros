//! Domain proof of concept (Bootstrap Phase 7): all six scenarios on one core
//! model, with no domain knowledge inside the core:
//!
//! 1. nested and intersecting heterogeneous scopes;
//! 2. n-ary resource demand relations;
//! 3. a relation referencing two other relations;
//! 4. relation-based workflow dependency projection;
//! 5. agent context organization;
//! 6. knowledge and evidence relations.
//!
//! Run with:
//!
//! ```sh
//! cargo run -p meros-core --example poc
//! ```

use std::collections::BTreeSet;

use meros_core::{MerosError, Multiplicity, ObjectId, Provenance, Store};

// Domain types live entirely outside the core (AC-10, AC-12).
struct Experiment {
    name: &'static str,
}
struct Device {
    label: &'static str,
}
struct Dataset {
    label: &'static str,
}
// Scenarios 4-6 anchor their schemas on identity-only types: the assertions
// inspect relation structure and scope membership, never payload contents.
// Typed payload round-trips are demonstrated by scenarios 1-3 instead.
struct Step;
struct Agent;
struct Document;
struct Claim;
struct Source;

fn main() -> Result<(), MerosError> {
    // One store for all six scenarios: every domain shares the single identity
    // space, and no scenario needs a core change to be expressed.
    let mut store = Store::new();
    nested_scopes_and_relations(&mut store)?;
    workflow_dependency_projection(&mut store)?;
    agent_context_organization(&mut store)?;
    knowledge_and_evidence(&mut store)?;
    println!("poc: all six Phase 7 scenarios consistent");
    Ok(())
}

// -- Phase 7 items 1-3 ---------------------------------------------------------

fn nested_scopes_and_relations(store: &mut Store) -> Result<(), MerosError> {
    store.register_type::<Experiment>("poc.experiment")?;
    store.register_type::<Device>("poc.device")?;
    store.register_type::<Dataset>("poc.dataset")?;

    // N-ary resource demand: one consumer, zero or more resources.
    store.register_schema(
        "poc.requires",
        [
            ("consumer", Some("poc.experiment"), Multiplicity::ExactlyOne),
            ("resource", Some("poc.device"), Multiplicity::ZeroOrMore),
        ],
    )?;
    // A relation between two relations: left and right bind relation instances
    // (AC-06). The roles are untyped, so they accept any object.
    store.register_schema(
        "poc.equivalent",
        [
            ("left", None, Multiplicity::ExactlyOne),
            ("right", None, Multiplicity::ExactlyOne),
        ],
    )?;

    // Objects.
    let exp_a = store.insert(Experiment { name: "exp-a" })?;
    let exp_b = store.insert(Experiment { name: "exp-b" })?;
    let gpu = store.insert(Device { label: "gpu-0" })?;
    let cpu = store.insert(Device { label: "cpu-0" })?;
    let corpus = store.insert(Dataset { label: "corpus" })?; // typed access below proves the payload round-trips

    // Relations.
    let req_a = store.insert_relation(
        "poc.requires",
        &[("consumer", exp_a), ("resource", gpu)],
        Provenance::Declared,
    )?;
    let req_b = store.insert_relation(
        "poc.requires",
        &[("consumer", exp_b), ("resource", cpu), ("resource", gpu)],
        Provenance::Declared,
    )?;
    let constraint = store.insert_relation(
        "poc.equivalent",
        &[("left", req_a), ("right", req_b)],
        Provenance::Observed,
    )?;

    // Nested and intersecting heterogeneous scopes: experiments, datasets,
    // relations and scopes all live in one identity space. Both teams contain
    // the same GPU object, so their intersection is non-empty (AC-03).
    let team_a = store.create_scope([exp_a, corpus, gpu])?;
    let team_b = store.create_scope([exp_b, gpu])?;
    let overlap = store.intersection(team_a, team_b)?;
    assert_eq!(store.members(overlap)?.collect::<Vec<_>>(), vec![gpu]);

    let workspace = store.create_scope([team_a, team_b, req_a, req_b, constraint])?;
    let reached = store.reachable(workspace)?;
    // Everything below the workspace is reachable through membership edges:
    // 2 teams + exp_a + corpus + exp_b + gpu + req_a + req_b + constraint.
    assert_eq!(reached.len(), 9);

    // Composed queries: who demands the GPU, and what does each demand bind?
    let gpu_demands: Vec<_> = store.involving("poc.requires", gpu).collect();
    assert_eq!(gpu_demands.len(), 2);
    let mut consumers = Vec::new();
    for demand in gpu_demands {
        for (role, object) in store.bindings_of(demand)? {
            if role == "consumer" {
                consumers.push(object);
            }
        }
    }
    assert!(consumers.contains(&exp_a) && consumers.contains(&exp_b));

    // The relation-of-relations is queryable like any object.
    let equivalents: Vec<_> = store.involving("poc.equivalent", req_a).collect();
    assert_eq!(equivalents, vec![constraint]);
    assert_eq!(store.provenance_of(constraint), Some(Provenance::Observed));

    // Typed access round-trips payloads; the core never inspected them.
    assert_eq!(store.get::<Experiment>(exp_a)?.name, "exp-a");
    assert_eq!(store.get::<Device>(gpu)?.label, "gpu-0");
    assert_eq!(store.get::<Dataset>(corpus)?.label, "corpus");

    println!(
        "poc 1-3/6: {} objects in and below the workspace scope, all queries consistent",
        store.reachable(workspace)?.len() + 1
    );
    Ok(())
}

// -- Phase 7 item 4 -------------------------------------------------------------

fn workflow_dependency_projection(store: &mut Store) -> Result<(), MerosError> {
    store.register_type::<Step>("poc.step")?;
    store.register_schema(
        "poc.depends_on",
        [
            ("step", Some("poc.step"), Multiplicity::ExactlyOne),
            ("prerequisite", Some("poc.step"), Multiplicity::ExactlyOne),
        ],
    )?;

    let design = store.insert(Step)?;
    let api = store.insert(Step)?;
    let ui = store.insert(Step)?;
    let integrate = store.insert(Step)?;
    let release = store.insert(Step)?;

    // A small DAG: design feeds api and ui, both feed integrate, which feeds
    // release. Dependencies are plain relation instances — the core has no
    // workflow type (Bootstrap 13 excludes a Workflow Engine).
    for (step, prerequisite) in [
        (api, design),
        (ui, design),
        (integrate, api),
        (integrate, ui),
        (release, integrate),
    ] {
        store.insert_relation(
            "poc.depends_on",
            &[("step", step), ("prerequisite", prerequisite)],
            Provenance::Declared,
        )?;
    }
    assert_eq!(store.relations_of("poc.depends_on").count(), 5);

    // Transitive prerequisites: a caller-side fixed point over the relation
    // instances. Traversal is composition of primitives, not a core engine
    // (Bootstrap 3.5).
    let release_prereqs = transitive_prerequisites(store, release)?;
    assert_eq!(release_prereqs.len(), 4);
    for expected in [design, api, ui, integrate] {
        assert!(release_prereqs.contains(&expected));
    }
    assert!(!release_prereqs.contains(&release));

    // Emergent readiness: with `design` completed, exactly the steps whose
    // direct prerequisites are all complete become ready. The set is derived
    // by projection alone — no scheduler or executor type exists anywhere
    // (Bootstrap 2.2: nothing about execution is prescribed here).
    let done = store.create_scope([design])?;
    let completed = member_set(store, done)?;
    let steps = store.create_scope([design, api, ui, integrate, release])?;
    let mut ready = Vec::new();
    for step in store.members(steps)? {
        if completed.contains(&step) {
            continue;
        }
        let prerequisites = direct_prerequisites(store, step)?;
        if prerequisites
            .iter()
            .all(|prerequisite| completed.contains(prerequisite))
        {
            ready.push(step);
        }
    }
    assert_eq!(ready.len(), 2);
    assert!(ready.contains(&api) && ready.contains(&ui));

    println!(
        "poc 4/6 workflow: release has {} transitive prerequisites, {} steps ready",
        release_prereqs.len(),
        ready.len()
    );
    Ok(())
}

// -- Phase 7 item 5 -------------------------------------------------------------

fn agent_context_organization(store: &mut Store) -> Result<(), MerosError> {
    store.register_type::<Agent>("poc.agent")?;
    store.register_type::<Document>("poc.document")?;
    // The "context" role is untyped, so it binds a Scope object like any other
    // object: contexts are ordinary scopes linked by an ordinary relation.
    store.register_schema(
        "poc.has_context",
        [
            ("agent", Some("poc.agent"), Multiplicity::ExactlyOne),
            ("context", None, Multiplicity::ExactlyOne),
        ],
    )?;

    let alice = store.insert(Agent)?;
    let bob = store.insert(Agent)?;
    let spec = store.insert(Document)?;
    let api_doc = store.insert(Document)?;
    let runbook = store.insert(Document)?;

    let alice_ctx = store.create_scope([spec, api_doc])?;
    let bob_ctx = store.create_scope([spec, runbook])?;
    let alice_link = store.insert_relation(
        "poc.has_context",
        &[("agent", alice), ("context", alice_ctx)],
        Provenance::Declared,
    )?;
    let bob_link = store.insert_relation(
        "poc.has_context",
        &[("agent", bob), ("context", bob_ctx)],
        Provenance::Declared,
    )?;

    // An agent's context is obtained by relation projection plus a members
    // query — the core stores no dedicated context structure.
    assert_eq!(
        store
            .involving("poc.has_context", alice)
            .collect::<Vec<_>>(),
        vec![alice_link]
    );
    assert_eq!(
        store.involving("poc.has_context", bob).collect::<Vec<_>>(),
        vec![bob_link]
    );
    let alice_ctx_found = store
        .bindings_of(alice_link)?
        .find_map(|(role, bound)| (role == "context").then_some(bound));
    assert_eq!(alice_ctx_found, Some(alice_ctx));
    assert_eq!(
        member_set(store, alice_ctx)?,
        [spec, api_doc].into_iter().collect()
    );

    // Shared knowledge: the intersection of both context scopes. The same
    // document object is a member of both contexts without being copied —
    // shared identity (AC-03).
    let shared = store.intersection(alice_ctx, bob_ctx)?;
    assert_eq!(member_set(store, shared)?, [spec].into_iter().collect());

    println!(
        "poc 5/6 agent contexts: {} document shared between two agents",
        member_set(store, shared)?.len()
    );
    Ok(())
}

// -- Phase 7 item 6 -------------------------------------------------------------

fn knowledge_and_evidence(store: &mut Store) -> Result<(), MerosError> {
    store.register_type::<Claim>("poc.claim")?;
    store.register_type::<Source>("poc.source")?;
    store.register_schema(
        "poc.supports",
        [
            ("source", Some("poc.source"), Multiplicity::ExactlyOne),
            ("claim", Some("poc.claim"), Multiplicity::ExactlyOne),
        ],
    )?;
    store.register_schema(
        "poc.contradicts",
        [
            ("source", Some("poc.source"), Multiplicity::ExactlyOne),
            ("claim", Some("poc.claim"), Multiplicity::ExactlyOne),
        ],
    )?;
    // N-ary evidence: source, claim, and an optional untyped "via" role that
    // may bind another relation instance — relations as objects (AC-06).
    store.register_schema(
        "poc.evidence_for",
        [
            ("source", Some("poc.source"), Multiplicity::ExactlyOne),
            ("claim", Some("poc.claim"), Multiplicity::ExactlyOne),
            ("via", None, Multiplicity::AtMostOne),
        ],
    )?;

    let paper = store.insert(Source)?;
    let notebook = store.insert(Source)?;
    let claim_a = store.insert(Claim)?;
    let claim_b = store.insert(Claim)?;

    // Provenance is declared, never derived by the core (Bootstrap 4): a
    // hypothesis, an observation citing it through the "via" role, and a later
    // conclusion. The core does not vouch for the tags' truth — it only keeps
    // them distinct.
    let hypothesis = store.insert_relation(
        "poc.supports",
        &[("source", paper), ("claim", claim_a)],
        Provenance::Declared,
    )?;
    let observation = store.insert_relation(
        "poc.evidence_for",
        &[
            ("source", notebook),
            ("claim", claim_b),
            ("via", hypothesis),
        ],
        Provenance::Observed,
    )?;
    let conclusion = store.insert_relation(
        "poc.supports",
        &[("source", paper), ("claim", claim_b)],
        Provenance::Derived,
    )?;
    assert_eq!(store.provenance_of(hypothesis), Some(Provenance::Declared));
    assert_eq!(store.provenance_of(observation), Some(Provenance::Observed));
    assert_eq!(store.provenance_of(conclusion), Some(Provenance::Derived));

    // The n-ary binding round-trips in insertion order, "via" pointing at a
    // relation instance.
    let bindings: Vec<(&str, ObjectId)> = store.bindings_of(observation)?.collect();
    assert_eq!(
        bindings,
        vec![
            ("source", notebook),
            ("claim", claim_b),
            ("via", hypothesis)
        ]
    );

    // Claims supported by one source, derived by projection alone.
    let mut supported_by_paper = BTreeSet::new();
    for instance in store.involving("poc.supports", paper) {
        for (role, bound) in store.bindings_of(instance)? {
            if role == "claim" {
                supported_by_paper.insert(bound);
            }
        }
    }
    assert_eq!(supported_by_paper, [claim_a, claim_b].into_iter().collect());

    // A contradicting instance coexists with the support: the core stores both
    // as data and never resolves which proposition is true (Bootstrap 3.3).
    store.insert_relation(
        "poc.contradicts",
        &[("source", notebook), ("claim", claim_a)],
        Provenance::Observed,
    )?;
    assert_eq!(
        store.involving("poc.supports", claim_a).collect::<Vec<_>>(),
        vec![hypothesis]
    );
    assert_eq!(store.involving("poc.contradicts", claim_a).count(), 1);

    println!(
        "poc 6/6 knowledge: {} claims supported by one source, contradictions stored unresolved",
        supported_by_paper.len()
    );
    Ok(())
}

// -- caller-side query compositions ----------------------------------------------
// Bootstrap 3.5: traversal, projection and fixed points are compositions of the
// core primitives with iterators; the core ships no traversal engine.

fn member_set(store: &Store, scope: ObjectId) -> Result<BTreeSet<ObjectId>, MerosError> {
    Ok(store.members(scope)?.collect())
}

// Direct prerequisites of `step` under "poc.depends_on". `involving` matches
// any role binding, so only instances where `step` occupies the "step" role
// count as outgoing dependencies — role-aware projection is the caller's job.
fn direct_prerequisites(store: &Store, step: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
    let mut prerequisites = Vec::new();
    for instance in store.involving("poc.depends_on", step) {
        let mut outgoing = false;
        let mut bound = Vec::new();
        for (role, object) in store.bindings_of(instance)? {
            match (role, object == step) {
                ("step", true) => outgoing = true,
                ("prerequisite", _) => bound.push(object),
                _ => {}
            }
        }
        if outgoing {
            prerequisites.extend(bound);
        }
    }
    Ok(prerequisites)
}

// Transitive prerequisites as a fixed point over direct ones: the visited-set
// pattern of `reachable`, applied to relation edges instead of membership.
fn transitive_prerequisites(
    store: &Store,
    step: ObjectId,
) -> Result<BTreeSet<ObjectId>, MerosError> {
    let mut reached = BTreeSet::new();
    let mut queue = direct_prerequisites(store, step)?;
    while let Some(current) = queue.pop() {
        if !reached.insert(current) {
            continue;
        }
        queue.extend(direct_prerequisites(store, current)?);
    }
    Ok(reached)
}
