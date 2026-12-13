//! Acceptance tests for the snapshot and lazy query composition surface,
//! mapped clause-by-clause to the frozen design text `specs/snapshot-semantics.md`
//! (P1-2 Stage B). Planner rulings applied: no compile-fail facility is built
//! (the "no Eq" and borrow-isolation clauses are structural facts verified by
//! review — see the module docs of `StoreSnapshot`/`RoleJoin`); no
//! `participants(schema, role)` primitive is introduced; the Dynamic Scope
//! contract itself keeps `dynamic_scopes.rs` as its evidence and is only
//! observed here through the lazy surface (裁决 1 规则 2 / 裁决 5 衔接点 1).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use meros_core::{
    MerosError, Multiplicity, ObjectId, Provenance, RoleJoinExt, RoleTarget, ScopeView, Store,
};

// Deliberately arbitrary, non-domain names: the core must not know any
// business vocabulary (AC-10).
#[derive(Debug)]
struct Tag(u32);

/// 裁决 1 规则 1 + 映射预览行 1：事务内取得的快照与直接读取一致地看到未提交
/// 写入（RYOW）；drop-without-commit 后 Revision 不变、未提交对象消失；提交后
/// 的新锚点观察到已提交状态与推进后的 Revision。
#[test]
fn transaction_anchor_sees_ryow_and_drop_leaves_revision_untouched() {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    let base = store.insert(Tag(1), Provenance::Declared).unwrap();
    let before = store.revision().as_u64();

    let fresh = {
        let mut t = store.begin_transaction();
        let id = t.insert(Tag(2), Provenance::Declared).unwrap(); // uncommitted write (RYOW)
        // 经 Deref，事务内 tx.snapshot() 自动可用（裁决 2）。
        let snap = t.snapshot();
        // The anchor sees the transaction's own writes, consistent with direct reads.
        assert_eq!(snap.get::<Tag>(id).unwrap().0, 2);
        assert_eq!(snap.type_key(id), t.type_key(id));
        // Committed state remains visible alongside the uncommitted write.
        assert_eq!(snap.get::<Tag>(base).unwrap().0, 1);
        // Revision is the one exception: it advances only at commit — the
        // anchor captures the pre-commit value (transaction.rs 既有契约).
        assert_eq!(snap.revision().as_u64(), before);
        id
    }; // drop-without-commit → rollback

    assert!(!store.exists(fresh));
    assert_eq!(store.revision().as_u64(), before);

    // The committed path: one batch advances exactly once, and a fresh anchor
    // observes the committed state at the new revision.
    let committed = {
        let mut t = store.begin_transaction();
        let id = t.insert(Tag(3), Provenance::Declared).unwrap();
        t.commit().unwrap();
        id
    };
    assert_eq!(store.revision().as_u64(), before + 1);
    let snap = store.snapshot();
    assert_eq!(snap.get::<Tag>(committed).unwrap().0, 3);
}

/// 裁决 2 + 映射预览行 3：`snapshot()` 捕获当前 Revision，与 `store.revision()`
/// 取得时刻相等且跨查询稳定；写入后新锚点看到最新值（旧锚点无法存活过源 Store
/// 的变更——借用规则使陈旧不可表示）。
#[test]
fn snapshot_revision_matches_store_and_stays_stable_across_queries() {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    store
        .register_schema(
            "arb.link",
            [("r", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    let a = store.insert(Tag(1), Provenance::Declared).unwrap();
    let b = store.insert(Tag(2), Provenance::Declared).unwrap();
    let scope = store
        .create_scope([a, b], Provenance::Declared)
        .unwrap()
        .object_id();
    let link = store
        .insert_relation("arb.link", &[("r", a)], Provenance::Declared)
        .unwrap()
        .object_id();

    let captured = store.revision();
    let snap = store.snapshot();
    assert_eq!(snap.revision(), captured);
    // Stable across many queries through Deref — observation never advances.
    for _ in 0..3 {
        assert_eq!(snap.members(scope).unwrap().collect::<Vec<_>>(), vec![a, b]);
        assert_eq!(
            snap.involving("arb.link", a).unwrap().collect::<Vec<_>>(),
            vec![link]
        );
        assert_eq!(snap.relations_of("arb.link").unwrap().count(), 1);
    }
    assert_eq!(snap.revision(), captured);

    // A write advances the source; a fresh anchor captures the new value.
    let c = store.insert(Tag(3), Provenance::Declared).unwrap();
    let fresh = store.snapshot();
    assert_eq!(fresh.revision().as_u64(), captured.as_u64() + 1);
    assert_eq!(fresh.revision(), store.revision());
    assert_eq!(fresh.view(scope).unwrap().len(), 2); // c not yet a member
    assert!(fresh.exists(c));
}

/// 裁决 5（快照相等性）+ 映射预览行 4：同一 Store 上同时存活的快照必然观测相同
/// 内容；「同版本」检查是显式裸 revision 比较——`StoreSnapshot` 不实现 Eq 属结构
/// 事实（trait impl 缺席，按规划方裁定以审查性验证替代 compile-fail 设施）。
#[test]
fn coexisting_snapshots_observe_identical_content_without_equality_machinery() {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    let a = store.insert(Tag(1), Provenance::Declared).unwrap();
    let scope = store
        .create_scope([a], Provenance::Declared)
        .unwrap()
        .object_id();

    let s1 = store.snapshot();
    let s2 = store.snapshot();
    // The explicit bare comparison the frozen text prescribes in place of Eq.
    assert_eq!(s1.revision(), s2.revision());
    assert!(
        s1.view(scope)
            .unwrap()
            .same_members(&s2.view(scope).unwrap())
    );
    // The hand-written Debug (Store has no Display contract) prints the anchor's
    // whole observable identity: the captured revision.
    assert!(format!("{s1:?}").starts_with("StoreSnapshot"));
}

/// 裁决 1 规则 2 / 裁决 5 衔接点 1 + 映射预览行 2：惰性链中观察 Dynamic Scope
/// 走既有 resolve 路径——同 Revision 热缓存命中（谓词计数不变），提交侧变更推进
/// Revision 后统一失效，重新锚定见新状态。Dynamic Scope 自身契约的证据仍是
/// `dynamic_scopes.rs`（本表面不新增、不修改其条款）。
#[test]
fn lazy_chain_dynamic_observation_follows_existing_cache_contract() {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    let a = store.insert(Tag(1), Provenance::Declared).unwrap();
    let b = store.insert(Tag(2), Provenance::Declared).unwrap();

    // Counting predicate: every live object is a candidate; the counter is the
    // observable separating cache hits from re-evaluations (dynamic_scopes.rs 模式).
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    let dyn_id = store
        .create_dynamic_scope(move |store, id| {
            counter.fetch_add(1, Ordering::Relaxed);
            store.get::<Tag>(id).is_ok()
        })
        .object_id();

    // First anchor: cold evaluation through the lazy surface. The chain's
    // Selection observes only through the anchor (纯只读谓词边界).
    let snap = store.snapshot();
    let first: Vec<ObjectId> = snap
        .members(dyn_id)
        .unwrap()
        .filter(|id| snap.get::<Tag>(*id).is_ok_and(|t| t.0 >= 2))
        .collect();
    assert_eq!(first, vec![b]);
    let hits_cold = hits.load(Ordering::Relaxed);

    // A second chain within the same revision: hot cache — predicate count
    // unchanged (既有冻结契约逐字适用于这些观察，裁决 4 边界规则 2).
    let snap2 = store.snapshot();
    let second: Vec<ObjectId> = snap2
        .members(dyn_id)
        .unwrap()
        .filter(|id| snap2.get::<Tag>(*id).is_ok_and(|t| t.0 >= 2))
        .collect();
    assert_eq!(second, first);
    assert_eq!(hits.load(Ordering::Relaxed), hits_cold);

    // A commit-side change advances the revision → uniform invalidation; a
    // fresh anchor re-evaluates once and sees the new state.
    let c = store.insert(Tag(3), Provenance::Declared).unwrap();
    let snap3 = store.snapshot();
    let third: Vec<ObjectId> = snap3
        .members(dyn_id)
        .unwrap()
        .filter(|id| snap3.get::<Tag>(*id).is_ok_and(|t| t.0 >= 2))
        .collect();
    assert!(hits.load(Ordering::Relaxed) > hits_cold);
    assert_eq!(third, vec![b, c]);
    // The re-evaluation still excludes the below-threshold payload.
    assert!(!third.contains(&a));
}

/// 裁决 3（求值时机与副作用边界）+ 映射预览行 5：消费长 filter/map/join 链后
/// Revision 不变、注册表无新对象、不发 ObjectId（id 发放只存在于需要 &mut Store
/// 的写路径——单步写成功必推进 Revision，故 Revision 恒等即无写入）；drop 锚点与
/// 链后 Store 完好。Selection 谓词逐元素求值可计数证明「仅在消费者拉取时计算」。
#[test]
fn lazy_chain_consumption_has_no_store_side_effects() {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    store
        .register_schema(
            "arb.pair",
            [
                ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("right", RoleTarget::Any, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();
    let x1 = store.insert(Tag(2), Provenance::Declared).unwrap(); // even: passes Selection
    let x2 = store.insert(Tag(3), Provenance::Declared).unwrap(); // odd: filtered out before the join
    let y1 = store.insert(Tag(4), Provenance::Declared).unwrap();
    store
        .insert_relation(
            "arb.pair",
            &[("left", x1), ("right", y1)],
            Provenance::Declared,
        )
        .unwrap();
    let inner = store
        .create_scope([], Provenance::Declared)
        .unwrap()
        .object_id();
    let all = store
        .create_scope([x1, x2, y1, inner], Provenance::Declared)
        .unwrap()
        .object_id();

    let rev_before = store.revision().as_u64();
    let objects_before: Vec<ObjectId> = store.objects_of_type("t.tag").collect();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);

    {
        let snap = store.snapshot();
        // Long chain: base stream → Selection (counting, anchor-observing) →
        // Join → collect. The join anchors on the snapshot via deref coercion.
        let pairs: Vec<(ObjectId, ObjectId)> = snap
            .objects_of_type("t.tag")
            .filter(|id| {
                counter.fetch_add(1, Ordering::Relaxed);
                snap.get::<Tag>(*id).is_ok_and(|t| t.0 % 2 == 0)
            })
            .role_join(&snap, "arb.pair", "left", "right")
            .unwrap()
            .collect();
        assert_eq!(pairs, vec![(x1, y1)]);

        // Projection chain: typed payload views with per-element error浮现 —
        // the scope member yields NotADataObject as an item, never a panic.
        let payloads: Vec<Result<u32, MerosError>> = snap
            .members(all)
            .unwrap()
            .map(|id| snap.get::<Tag>(id).map(|tag| tag.0))
            .collect();
        assert_eq!(payloads.len(), 4);
        assert!(matches!(
            payloads[3],
            Err(MerosError::NotADataObject(id)) if id == inner
        ));
    } // anchors and chains dropped

    // Selection evaluated exactly once per pulled element: elements are computed
    // only when the consumer pulls (裁决 3).
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    // No write, no advance, no new identity: revision and registry untouched.
    assert_eq!(store.revision().as_u64(), rev_before);
    let objects_after: Vec<ObjectId> = store.objects_of_type("t.tag").collect();
    assert_eq!(objects_after, objects_before);
    // Store intact after drop: direct queries answer and writes work normally.
    assert_eq!(store.members(all).unwrap().count(), 4);
    assert!(store.insert(Tag(0), Provenance::Declared).is_ok());
}

/// 裁决 3（Join 冻结语义）+ 映射预览行 6：快照锚上的流与直接 Store 锚结果一致；
/// 多实例/多值角色配对集合正确；顺序 = 左流顺序 × 实例 id 升序 × 存储插入顺序；
/// 跨实例不去重；死左元素零配对；构造期 SchemaNotFound/UnknownRole。
#[test]
fn role_join_acceptance_on_snapshot_anchored_streams() {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    store
        .register_schema(
            "arb.pair",
            [
                ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("right", RoleTarget::Any, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();
    let l1 = store.insert(Tag(1), Provenance::Declared).unwrap();
    let l2 = store.insert(Tag(2), Provenance::Declared).unwrap();
    // An item never bound under "left" flows through the left stream and
    // contributes zero pairs — covered by the exact `expected` sequence below.
    store.insert(Tag(3), Provenance::Declared).unwrap();
    let r1 = store.insert(Tag(4), Provenance::Declared).unwrap();
    let r2 = store.insert(Tag(5), Provenance::Declared).unwrap();
    let r3 = store.insert(Tag(6), Provenance::Declared).unwrap();

    // Instance ids ascend with insertion: j1 < j2 < j3 < j4. j4 repeats j1's
    // (l1, r1) pair under a later identity — relations are never merged.
    let j1 = store
        .insert_relation(
            "arb.pair",
            &[("left", l1), ("right", r1), ("right", r2)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();
    let j2 = store
        .insert_relation(
            "arb.pair",
            &[("left", l1), ("right", r3)],
            Provenance::Observed,
        )
        .unwrap()
        .object_id();
    let j3 = store
        .insert_relation(
            "arb.pair",
            &[("left", l2), ("right", r1)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();
    let j4 = store
        .insert_relation(
            "arb.pair",
            &[("left", l1), ("right", r1)],
            Provenance::Derived,
        )
        .unwrap()
        .object_id();
    assert!(j1 < j2 && j2 < j3 && j3 < j4);

    // Frozen expectation: grouped by left-stream (id-ascending) order; within
    // the l1 group instances ascend j1, j2, j4 — j1's multi-valued role yields
    // r1 then r2 in storage insertion order; (l1, r1) survives twice because
    // cross-instance duplicates are never collapsed (裁决 3).
    let expected = vec![(l1, r1), (l1, r2), (l1, r3), (l1, r1), (l2, r1)];
    let snap = store.snapshot();
    let via_snap: Vec<(ObjectId, ObjectId)> = snap
        .objects_of_type("t.tag")
        .role_join(&snap, "arb.pair", "left", "right")
        .unwrap()
        .collect();
    assert_eq!(via_snap, expected);

    // The snapshot anchor and a plain &Store anchor agree — Deref forwarding
    // adds no read logic of its own (裁决 2).
    let via_store: Vec<(ObjectId, ObjectId)> = store
        .objects_of_type("t.tag")
        .role_join(&store, "arb.pair", "left", "right")
        .unwrap()
        .collect();
    assert_eq!(via_store, expected);

    // Dead left elements contribute zero pairs; iteration stays infallible.
    let ghost = ObjectId::from_raw(99).unwrap();
    let with_dead: Vec<(ObjectId, ObjectId)> = vec![l1, ghost]
        .into_iter()
        .role_join(&store, "arb.pair", "left", "right")
        .unwrap()
        .collect();
    assert_eq!(with_dead.len(), 4);
    assert!(with_dead.iter().all(|&(a, _)| a == l1));

    // Construction-time validation through the snapshot anchor reuses the
    // existing error contract with involving_role's priority (schema → role).
    assert!(matches!(
        std::iter::once(l1)
            .role_join(&snap, "arb.absent", "left", "right")
            .err(),
        Some(MerosError::SchemaNotFound(_))
    ));
    assert!(matches!(
        std::iter::once(l1)
            .role_join(&snap, "arb.pair", "nope", "right")
            .err(),
        Some(MerosError::UnknownRole { .. })
    ));
}

/// 裁决 3（SetOps 经转换桥）+ 映射预览行 7：FromIterator 天然去重并升序收集；
/// 转换产物满足既有集合定律——复用 set_laws.rs 的穷举模式（4 对象全集、16 子集、
/// 全对/全三元组），只是每个视图改经 FromIterator 桥构造；materialize 仍是唯一
/// 身份出口，惰性消费与 collect 本身不发 id。
#[test]
fn from_iter_bridge_dedups_and_preserves_the_frozen_set_laws() {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    let objects: Vec<ObjectId> = (0..4)
        .map(|_| store.insert(Tag(0), Provenance::Declared).unwrap())
        .collect();

    // Dedup and ascending order at the conversion boundary.
    let collected = vec![objects[2], objects[0], objects[2], objects[1]]
        .into_iter()
        .collect::<ScopeView>();
    assert_eq!(
        collected.iter().collect::<Vec<_>>(),
        vec![objects[0], objects[1], objects[2]]
    );

    // The exhaustive universe: all 16 subsets, every view built through the
    // bridge instead of create_scope + view (set_laws.rs 穷举模式).
    let views: Vec<ScopeView> = (0u8..16u8)
        .map(|mask| {
            objects
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, object)| *object)
                .collect::<ScopeView>()
        })
        .collect();
    let universe = views[15].clone();

    for a in &views {
        // Idempotence.
        assert!(a.union(a).same_members(a));
        assert!(a.intersection(a).same_members(a));
        assert!(a.difference(a).is_empty());
        for b in &views {
            // Commutativity of ∪ and ∩; absorption.
            assert!(a.union(b).same_members(&b.union(a)));
            assert!(a.intersection(b).same_members(&b.intersection(a)));
            assert!(a.union(&b.intersection(a)).same_members(a));
            assert!(a.intersection(&b.union(a)).same_members(a));
            // De Morgan with the universe complement (complement via difference).
            let compl_a = universe.difference(a);
            let compl_b = universe.difference(b);
            assert!(
                universe
                    .difference(&a.union(b))
                    .same_members(&compl_a.intersection(&compl_b))
            );
            assert!(
                universe
                    .difference(&a.intersection(b))
                    .same_members(&compl_a.union(&compl_b))
            );
            for c in &views {
                // Associativity of ∪ and ∩ over all triples.
                assert!(a.union(b).union(c).same_members(&a.union(&b.union(c))));
                assert!(
                    a.intersection(b)
                        .intersection(c)
                        .same_members(&a.intersection(&b.intersection(c)))
                );
                // Distributivity of ∩ over ∪ and difference decomposition.
                assert!(
                    a.intersection(&b.union(c))
                        .same_members(&a.intersection(b).union(&a.intersection(c)))
                );
                assert!(
                    a.difference(b)
                        .difference(c)
                        .same_members(&a.difference(&b.union(c)))
                );
            }
        }
    }

    // materialize remains the only identity exit: conversion wrote nothing,
    // materialization issues exactly one scope carrying the collected members.
    let rev_before = store.revision().as_u64();
    let bridged = store
        .objects_of_type("t.tag")
        .filter(|id| *id != objects[0])
        .collect::<ScopeView>();
    assert_eq!(store.revision().as_u64(), rev_before); // collect issued nothing
    let materialized = bridged
        .materialize(&mut store, Provenance::Declared)
        .unwrap();
    assert!(store.is_scope(materialized.object_id()));
    assert_eq!(store.revision().as_u64(), rev_before + 1);
    assert_eq!(store.members(materialized.object_id()).unwrap().count(), 3);
}

/// 裁决 3（临时 vs 存储分工）+ 映射预览行 8：惰性链是临时查询行为——无状态、每次
/// 消费重求值（可计数 Selection 谓词在重建链后再次触发）；对照 Dynamic Scope 同
/// Revision memoize 命中。需要跨查询记忆化时用 create_dynamic_scope；惰性链永不
/// 充当缓存替代品。
#[test]
fn lazy_chains_reevaluate_while_dynamic_scopes_memoize() {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    let a = store.insert(Tag(1), Provenance::Declared).unwrap();
    let b = store.insert(Tag(2), Provenance::Declared).unwrap();
    let scope = store
        .create_scope([a, b], Provenance::Declared)
        .unwrap()
        .object_id();

    // The stored side: same condition as the lazy Selection below — the contrast
    // is where memoization lives (per revision).
    let dyn_calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&dyn_calls);
    let dyn_id = store
        .create_dynamic_scope(move |store, id| {
            counter.fetch_add(1, Ordering::Relaxed);
            store.get::<Tag>(id).is_ok_and(|t| t.0 >= 2)
        })
        .object_id();

    // One anchor for both sides: everything below happens within one revision.
    let snap = store.snapshot();
    let lazy_calls = Arc::new(AtomicUsize::new(0));

    // Ephemeral consumption #1 and #2: chains are rebuilt per consumption (std
    // single-pass convention), so the counting Selection predicate fires again
    // each time — it observes only through the anchor (纯只读谓词边界).
    let first = snap
        .members(scope)
        .unwrap()
        .filter(|id| {
            lazy_calls.fetch_add(1, Ordering::Relaxed);
            snap.get::<Tag>(*id).is_ok_and(|t| t.0 >= 2)
        })
        .count();
    let second = snap
        .members(scope)
        .unwrap()
        .filter(|id| {
            lazy_calls.fetch_add(1, Ordering::Relaxed);
            snap.get::<Tag>(*id).is_ok_and(|t| t.0 >= 2)
        })
        .count();
    assert_eq!((first, second), (1, 1));
    // 2 candidates × 2 consumptions: re-evaluated per consumption, never cached.
    assert_eq!(lazy_calls.load(Ordering::Relaxed), 4);

    // Stored side at the same revision: cold evaluation once, then a hot cache
    // hit — the predicate count is unchanged by the second query (既有契约).
    let cold = store.members(dyn_id).unwrap().count();
    let hits_cold = dyn_calls.load(Ordering::Relaxed);
    assert_eq!(cold, 1);
    let hot = store.members(dyn_id).unwrap().count();
    assert_eq!(hot, 1);
    assert_eq!(dyn_calls.load(Ordering::Relaxed), hits_cold);

    // The division of labor (裁决 3): lazy chains are transient query behavior;
    // Dynamic Scopes are stored identities memoized per Revision. Cross-query
    // memory belongs to create_dynamic_scope, never to the lazy surface.
}
