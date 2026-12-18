//! Facade helper example: unified Query, schema registration helpers,
//! contextual errors and transactional relation replacement.
//!
//! Run with: `cargo run -p meros --example facade_helpers`

use meros::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Note {
    text: String,
}

fn note(text: &str) -> Note {
    Note {
        text: text.to_owned(),
    }
}

fn refers_schema() -> SchemaBuilder {
    SchemaBuilder::new("facade.refers")
        .exactly_one("source", RoleTarget::Data(TypeKey::from("facade.note")))
        .one_or_more("target", RoleTarget::Data(TypeKey::from("facade.note")))
}

fn main() -> Result<(), MerosError> {
    // Registry bundles type and schema registration over a mutable store borrow.
    let mut store = Store::new();
    let refers = refers_schema();
    let tag_role = SchemaRole::data("note", "facade.note", Multiplicity::AtMostOne);
    let tagged = SchemaBuilder::from_roles("facade.tagged", [tag_role])
        .zero_or_more("tag", RoleTarget::Any)
        .at_most_one("pin", RoleTarget::Any);
    {
        let mut registry = Registry::new(&mut store);
        registry.register_type::<Note>("facade.note")?;
        registry.register_schema(&refers)?;
        assert_eq!(registry.register_schema(&tagged)?.as_str(), "facade.tagged");
        assert_eq!(registry.store().revision().as_u64(), 3);
    }

    let alpha = store.insert(note("alpha"), Provenance::Declared)?;
    let beta = store.insert(note("beta"), Provenance::Observed)?;
    let gamma = store.insert(note("gamma"), Provenance::Declared)?;
    let old_relation = store.insert_relation(
        "facade.refers",
        &[("source", alpha), ("target", beta)],
        Provenance::Declared,
    )?;
    let scope = store.create_scope([alpha, beta, gamma], Provenance::Declared)?;

    // Unified Query facade works over any StoreRead, including Store and BoundStore.
    let query = Query::new(&store);
    assert_eq!(query.store().revision(), store.revision());
    assert_eq!(query.revision(), store.revision());
    assert_eq!(
        query.objects_of_type("facade.note"),
        vec![alpha, beta, gamma]
    );
    assert_eq!(query.get::<Note>(alpha)?.text, "alpha");
    let texts = query
        .get_many::<Note>(&[alpha, gamma])?
        .into_iter()
        .map(|value| value.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(texts, ["alpha", "gamma"]);

    // Contextual errors attach path:line context and preserve MerosError.
    let missing = ObjectId::from_raw(9_999).expect("non-zero id");
    let each = query.get_many_each::<Note>(&[alpha, missing]);
    assert_eq!(each.len(), 2);
    assert_eq!(
        each[0].as_ref().map(|value| value.text.as_str()),
        Ok("alpha")
    );
    assert!(each[1].is_err());
    let path = "notes.vault";
    let line = 42_u32;
    let err: MerosContextError = query
        .get::<Note>(missing)
        .context(format!("{path}:{line}"))
        .unwrap_err();
    assert_eq!(err.context(), format!("{path}:{line}"));
    assert_eq!(err.source(), &MerosError::NotFound(missing));
    assert_eq!(
        err.to_string(),
        format!("{path}:{line}: object {missing} not found")
    );
    assert!(std::error::Error::source(&err).is_some());
    assert_eq!(err.into_source(), MerosError::NotFound(missing));
    let lazy = query
        .get::<Note>(missing)
        .with_context(|| format!("{path}:{}", line + 1))
        .unwrap_err();
    assert_eq!(lazy.context(), format!("{path}:{}", line + 1));

    assert!(
        query
            .involving_role("facade.refers", "source", alpha)?
            .eq([old_relation.object_id()])
    );
    assert_eq!(
        query.binding_pair(old_relation.object_id(), "target", "source")?,
        Some((beta, alpha))
    );
    assert_eq!(
        query.scope_members(scope.object_id())?,
        vec![alpha, beta, gamma]
    );
    assert_eq!(query.provenance_of(alpha), Some(Provenance::Declared));
    assert_eq!(query.type_key_of(alpha), Some("facade.note"));
    assert!(query.exists(alpha));
    assert_eq!(query.relations_of("facade.refers")?.count(), 1);

    // Transactional remove+insert replacement: old relation ids are not kept.
    let replacement = vec![vec![
        ("source".to_string(), alpha),
        ("target".to_string(), gamma),
    ]];
    let new_ids = replace_relations_involving(
        &mut store,
        "facade.refers",
        "source",
        alpha,
        &replacement,
        Provenance::Declared,
    )?;
    assert_eq!(new_ids.len(), 1);
    let fresh = new_ids[0];
    assert_ne!(fresh.object_id(), old_relation.object_id());
    assert!(!Query::new(&store).exists(old_relation.object_id()));
    assert!(
        Query::new(&store)
            .relations_of("facade.refers")?
            .eq([fresh.object_id()])
    );

    // A failing insertion rolls back the earlier removal in the same transaction.
    let invalid = vec![vec![
        ("source".to_string(), alpha),
        ("target".to_string(), missing),
    ]];
    assert!(
        replace_relations_involving(
            &mut store,
            "facade.refers",
            "source",
            alpha,
            &invalid,
            Provenance::Declared,
        )
        .is_err()
    );
    assert!(
        Query::new(&store)
            .relations_of("facade.refers")?
            .eq([fresh.object_id()])
    );

    // An empty replacement still removes the old relations atomically.
    let removed = replace_relations_involving(
        &mut store,
        "facade.refers",
        "source",
        alpha,
        &[],
        Provenance::Declared,
    )?;
    assert!(removed.is_empty());
    assert!(
        Query::new(&store)
            .relations_of("facade.refers")?
            .next()
            .is_none()
    );

    // The same helpers work over BoundStore via StoreWrite/StoreRead.
    let mut bound = BoundStore::new(StoreId::new("facade-helpers-store").expect("valid store id"));
    register_type::<Note, _>(&mut bound, "facade.note")?;
    register_schema(&mut bound, &refers)?;
    let one = bound.insert(note("one"), Provenance::Declared)?;
    let two = bound.insert(note("two"), Provenance::Observed)?;
    let applied = replace_relations_involving(
        &mut bound,
        "facade.refers",
        "source",
        one,
        &[vec![
            ("source".to_string(), one),
            ("target".to_string(), two),
        ]],
        Provenance::Declared,
    )?;
    assert_eq!(applied.len(), 1);
    let bound_query = Query::new(&bound);
    assert_eq!(bound_query.objects_of_type("facade.note"), vec![one, two]);
    assert_eq!(bound_query.get::<Note>(one)?.text, "one");
    assert_eq!(bound_query.relations_of("facade.refers")?.count(), 1);

    println!(
        "facade_helpers ok: store_objects={} bound_objects={}",
        Query::new(&store).objects_of_type("facade.note").len(),
        bound_query.objects_of_type("facade.note").len()
    );
    Ok(())
}
