//! Restricted declarative derivation — Stage B acceptance tests for
//! `specs/provenance-and-derivation.md` 裁决 3–5 (the `derive()` execution
//! entry, 工作包 M-007). Every test maps onto a row of the spec's
//! 「条款 → Stage B 验收测试映射预览」 table; the maintainer's three M-007
//! focus points are covered explicitly:
//!
//! - `produced_at` names the *actual commit boundary* a product enters at —
//!   mid-transaction it is already the boundary this transaction's commit will
//!   produce, and equals the live revision once committed (test 12).
//! - The closure is monotone over stored facts: no retraction, no truth
//!   maintenance — `derive()` means "close now", not "keep current" (tests 4/5
//!   pin the dedup and manual-Derived boundaries; the staleness stance is the
//!   spec's frozen clause 4, documented on `Store::derive`).
//! - The engine computes closure first and applies in bulk through the existing
//!   validate-and-apply path with the undo log (tests 8/9: rollback erases
//!   products and lineage together; commit advances exactly once).
//!
//! Deliberately arbitrary, non-domain names throughout (AC-10): payload `Node`,
//! schema `t.link` with roles `src`/`dst`.

use std::collections::{BTreeMap, BTreeSet};

use meros_core::{
    AlgebraicAnnotation, DeriveExt, DeriveTransactionExt, Lineage, MerosError, Multiplicity,
    ObjectId, Provenance, RoleTarget, Store,
};

#[derive(Debug)]
struct Node(u32);

const SCHEMA: &str = "t.link";
const SRC: &str = "src";
const DST: &str = "dst";

fn annotation() -> AlgebraicAnnotation {
    AlgebraicAnnotation::Transitive {
        r_from: SRC.into(),
        r_to: DST.into(),
    }
}

/// Store with the payload type registered; schemas are added per test.
fn base_store() -> Store {
    let mut store = Store::new();
    store.register_type::<Node>("t.node").unwrap();
    store
}

fn exactly_one_roles() -> [(&'static str, RoleTarget, Multiplicity); 2] {
    [
        (SRC, RoleTarget::Any, Multiplicity::ExactlyOne),
        (DST, RoleTarget::Any, Multiplicity::ExactlyOne),
    ]
}

fn annotated_schema(store: &mut Store) {
    store.register_schema(SCHEMA, exactly_one_roles()).unwrap();
    store.declare_algebra(SCHEMA, annotation()).unwrap();
}

fn node(store: &mut Store, value: u32) -> ObjectId {
    store.insert(Node(value), Provenance::Declared).unwrap()
}

/// A Declared edge x→y of the annotated schema; returns the instance id.
fn edge(store: &mut Store, x: ObjectId, y: ObjectId) -> ObjectId {
    store
        .insert_relation(SCHEMA, &[(SRC, x), (DST, y)], Provenance::Declared)
        .unwrap()
        .object_id()
}

/// A committed chain 1→2→…→k over fresh nodes; returns the node ids in value
/// order. Edge instances are not returned — tests that need them build edges
/// directly or re-query.
fn chain(store: &mut Store, k: u32) -> Vec<ObjectId> {
    let nodes: Vec<ObjectId> = (1..=k).map(|v| node(store, v)).collect();
    for pair in nodes.windows(2) {
        edge(store, pair[0], pair[1]);
    }
    nodes
}

/// An instance's two bindings as bound objects: (src, dst).
fn bound_objects(store: &Store, id: ObjectId) -> (ObjectId, ObjectId) {
    let mut src = None;
    let mut dst = None;
    for (role, object) in store.bindings_of(id).unwrap() {
        if role == SRC {
            src = Some(object);
        } else if role == DST {
            dst = Some(object);
        }
    }
    (src.expect("src binding"), dst.expect("dst binding"))
}

fn node_value(store: &Store, id: ObjectId) -> u32 {
    store.get::<Node>(id).unwrap().0
}

/// An instance's endpoints as node values: (src value, dst value).
fn endpoints(store: &Store, id: ObjectId) -> (u32, u32) {
    let (s, d) = bound_objects(store, id);
    (node_value(store, s), node_value(store, d))
}

/// Lineage completeness check for one product: its two trigger instances must
/// compose through exactly one shared middle object — under one (and only one
/// needed) reading, I₁ binds the product's src and some mid under dst while
/// I₂ binds that same mid under src and the product's dst. Order-independent:
/// `inputs()` is a BTreeSet ordered by ObjectId, which does not preserve the
/// (I₁, I₂) trigger order — when a later-created product re-triggers an earlier
/// base edge the set can hand back [I₂, I₁].
fn assert_lineage_composes(store: &Store, p: ObjectId) {
    let lineage = store.lineage_of(p).expect("product carries lineage");
    assert_eq!(
        lineage.inputs().len(),
        2,
        "Transitive lineage has exactly two inputs"
    );
    let inputs: Vec<ObjectId> = lineage.inputs().iter().copied().collect();
    let (s_a, d_a) = bound_objects(store, inputs[0]);
    let (s_b, d_b) = bound_objects(store, inputs[1]);
    let (x, z) = endpoints(store, p);
    let forward = d_a == s_b && node_value(store, s_a) == x && node_value(store, d_b) == z;
    let backward = d_b == s_a && node_value(store, s_b) == x && node_value(store, d_a) == z;
    assert!(
        forward || backward,
        "the trigger instances compose through one shared middle object \
         (product {p:?}: inputs {inputs:?} bind ({s_a:?}->{d_a:?}) and ({s_b:?}->{d_b:?}), \
         product endpoints ({x}, {z}))"
    );
}

/// The Derived instances of the schema, ascending.
fn derived_ids(store: &Store) -> Vec<ObjectId> {
    store
        .relations_of(SCHEMA)
        .unwrap()
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect()
}

/// The product set as endpoint-value pairs — the closure, observed.
fn products(store: &Store) -> BTreeSet<(u32, u32)> {
    derived_ids(store)
        .into_iter()
        .map(|id| endpoints(store, id))
        .collect()
}

// -- 裁决 4 flagship rows ------------------------------------------------------

/// 旗舰行：(a,b)、(b,c) Declared → derive() 产 1 个产品 (a,c)，provenance=Derived、
/// lineage 三要素齐备且 produced_at 等于单次推进后的 live revision。
#[test]
fn transitive_product_carries_derived_provenance_and_full_lineage() {
    let mut store = base_store();
    annotated_schema(&mut store);
    let a = node(&mut store, 1);
    let b = node(&mut store, 2);
    let c = node(&mut store, 3);
    let i1 = edge(&mut store, a, b);
    let i2 = edge(&mut store, b, c);

    let before = store.revision();
    assert_eq!(store.derive().unwrap(), 1);
    // One logical write: the single advance through the one invalidation boundary.
    assert_eq!(store.revision().as_u64(), before.as_u64() + 1);

    let produced = derived_ids(&store);
    assert_eq!(produced.len(), 1);
    let p = produced[0];
    assert_eq!(store.provenance_of(p), Some(Provenance::Derived));
    assert_eq!(endpoints(&store, p), (1, 3));

    let lineage = store.lineage_of(p).expect("Core-recorded lineage");
    // 输入实例集合恰为首次产生组 {I₁, I₂}，可经既有原语反查。
    assert_eq!(*lineage.inputs(), [i1, i2].into_iter().collect());
    // 规则标识 = 触发的注记本身。
    assert_eq!(lineage.rule(), &annotation());
    // produced_at：产品进入提交态的版本边界——独立 derive 单次推进后等于 live revision。
    assert_eq!(lineage.produced_at(), store.revision());
}

/// 不动点深度行：5 节点链单次 derive() 全闭合，产品数穷举；每个产品的谱系输入
/// 经一个共享中间对象复合（谱系完整性），且只依赖既有原语即可反查。
#[test]
fn five_node_chain_closes_in_one_pass_with_composing_lineage() {
    let mut store = base_store();
    annotated_schema(&mut store);
    chain(&mut store, 5);
    let before = store.revision();

    // Every distance-≥2 pair of the path: C(5,2) − 4 direct edges = 6 products.
    assert_eq!(store.derive().unwrap(), 6);
    assert_eq!(store.revision().as_u64(), before.as_u64() + 1);
    let expected: BTreeSet<(u32, u32)> = [(1, 3), (1, 4), (1, 5), (2, 4), (2, 5), (3, 5)]
        .into_iter()
        .collect();
    assert_eq!(products(&store), expected);

    for p in derived_ids(&store) {
        assert_lineage_composes(&store, p);
    }
}

/// 幂等行：已闭合状态上第二次 derive() == Ok(0)，Revision 不推进、无新实例。
#[test]
fn second_pass_on_closed_state_is_zero_and_advances_nothing() {
    let mut store = base_store();
    annotated_schema(&mut store);
    chain(&mut store, 5);
    assert_eq!(store.derive().unwrap(), 6);
    let rev = store.revision();
    let instances = store.relations_of(SCHEMA).unwrap().count();

    assert_eq!(store.derive().unwrap(), 0);
    assert_eq!(store.revision(), rev); // 幂等无变化不推进（P1-1 冻结规则）
    assert_eq!(store.relations_of(SCHEMA).unwrap().count(), instances);
}

/// 去重行：预先以 Declared 插入等价实例 → 不重复产生、不记谱系；移除后同一状态
/// 立即产生——证明跳过来自内容等价（find_equivalent 去重键），而非其他原因。
#[test]
fn pre_existing_equivalent_instance_suppresses_the_product() {
    let mut store = base_store();
    annotated_schema(&mut store);
    let nodes = chain(&mut store, 3); // a→b, b→c；唯一候选对 (a,c)
    let existing = edge(&mut store, nodes[0], nodes[2]);

    assert_eq!(store.derive().unwrap(), 0);
    assert_eq!(store.lineage_of(existing), None);

    // Control: with the equivalent instance gone the same state produces.
    store.remove(existing).unwrap();
    assert_eq!(store.derive().unwrap(), 1);
}

/// 手动 Derived 无谱系行：上层自行推导并写入的实例 lineage_of == None——None 诚实
/// 表示「无 Core 记录谱系」，不表示该实例无来源（P0 先例契约不变）。
#[test]
fn manually_inserted_derived_instances_carry_no_core_lineage() {
    let mut store = base_store();
    annotated_schema(&mut store);
    let nodes = chain(&mut store, 3);

    // Control that the engine itself records lineage when it runs.
    assert_eq!(store.derive().unwrap(), 1);
    let produced = derived_ids(&store)[0];
    assert!(store.lineage_of(produced).is_some());

    let manual = store
        .insert_relation(
            SCHEMA,
            &[(SRC, nodes[0]), (DST, nodes[2])],
            Provenance::Derived,
        )
        .unwrap()
        .object_id();
    assert_eq!(store.lineage_of(manual), None);
}

/// 多值行：多绑定实例既不参与触发，产品也恒为每角色恰一绑定——不健全交叉积不出现。
#[test]
fn multi_valued_instances_neither_trigger_nor_get_produced() {
    let mut store = base_store();
    // The annotation's precondition is exactly two distinct roles — the
    // multiplicities are free, so permissive roles are legal here.
    store
        .register_schema(
            SCHEMA,
            [
                (SRC, RoleTarget::Any, Multiplicity::ZeroOrMore),
                (DST, RoleTarget::Any, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();
    store.declare_algebra(SCHEMA, annotation()).unwrap();

    // A clean single-valued chain 1→2→3: the only sound product is (1,3).
    let p = node(&mut store, 1);
    let q = node(&mut store, 2);
    let r = node(&mut store, 3);
    edge(&mut store, p, q);
    edge(&mut store, q, r);
    // A multi-valued instance: x@src with {y,z}@dst — two bindings under one
    // annotated role. Were it allowed to trigger, unsound cross products over
    // 4/5/6 would appear; the frozen clause excludes it entirely.
    let x = node(&mut store, 4);
    let y = node(&mut store, 5);
    let z = node(&mut store, 6);
    let multi = store
        .insert_relation(
            SCHEMA,
            &[(SRC, x), (DST, y), (DST, z)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();

    assert_eq!(store.derive().unwrap(), 1);
    assert_eq!(products(&store), [(1, 3)].into_iter().collect());
    // The multi-valued instance is untouched by derivation.
    assert!(store.exists(multi));
    assert_eq!(store.bindings_of(multi).unwrap().count(), 3);
    // Products always bind exactly one object per annotated role.
    for id in derived_ids(&store) {
        let mut counts = [0usize; 2];
        for (role, _) in store.bindings_of(id).unwrap() {
            match role {
                SRC => counts[0] += 1,
                DST => counts[1] += 1,
                _ => unreachable!("the schema declares exactly two roles"),
            }
        }
        assert_eq!(counts, [1, 1]);
    }
}

/// 默认关闭行：未注记 Schema 注入链状实例 → Ok(0)、无产品、Revision 不变；同一
/// store 上补注记后立即产生——跳过来自注记缺席（裁决 3 默认关闭条款）。
#[test]
fn unannotated_schemas_are_never_derived_from() {
    let mut store = base_store();
    // Same two-role structure and chain data — but no annotation.
    store.register_schema(SCHEMA, exactly_one_roles()).unwrap();
    chain(&mut store, 5);
    let before = store.revision();

    assert_eq!(store.derive().unwrap(), 0);
    assert_eq!(store.revision(), before); // zero products advance nothing
    assert!(products(&store).is_empty());

    // Control: annotating the very same schema now derives over the same data.
    store.declare_algebra(SCHEMA, annotation()).unwrap();
    assert_eq!(store.derive().unwrap(), 6);
    assert_eq!(products(&store).len(), 6);
}

// -- 裁决 4 transaction-interaction rows ---------------------------------------

/// 事务回滚行：tx{ derive; rollback } → 产品与谱系一起 100% 消失、Revision 不变；
/// 已分配 id 不回退复用由既有 ABA 条款覆盖（此处验证存在性与谱系同灭）。
#[test]
fn transaction_rollback_erases_products_and_lineage_together() {
    let mut store = base_store();
    annotated_schema(&mut store);
    chain(&mut store, 4); // committed inputs; the closure would add (1,3),(1,4),(2,4)
    let rev = store.revision();

    let produced;
    {
        let mut t = store.begin_transaction();
        assert_eq!(t.derive().unwrap(), 3);
        // RYOW: the transaction sees its own products and their lineage.
        produced = derived_ids(&t);
        assert_eq!(produced.len(), 3);
        for id in &produced {
            assert!(t.lineage_of(*id).is_some());
        }
    } // drop → rollback

    for id in &produced {
        assert!(!store.exists(*id), "product erased with the transaction");
        assert_eq!(
            store.lineage_of(*id),
            None,
            "lineage erased together with its product"
        );
    }
    assert_eq!(store.revision(), rev); // rollback never advanced
    assert!(products(&store).is_empty());
}

/// 提交行：无论产品数多少，commit 整笔只推进一次（undo log 非空 → +1 冻结规则）；
/// 提交后全部产品与谱系在场。
#[test]
fn transaction_commit_advances_exactly_once_regardless_of_product_count() {
    let mut store = base_store();
    annotated_schema(&mut store);
    chain(&mut store, 5); // one pass would produce 6 products
    let before = store.revision();

    let mut t = store.begin_transaction();
    assert_eq!(t.derive().unwrap(), 6);
    t.commit().unwrap();

    assert_eq!(store.revision().as_u64(), before.as_u64() + 1); // whole batch, one advance
    assert_eq!(products(&store).len(), 6);
    for id in derived_ids(&store) {
        assert!(store.lineage_of(id).is_some());
    }
}

/// RYOW 行：事务内未提交的 Declared 输入是 derive 的合法触发输入——已提交 (1,2)
/// 加暂态 (2,3) 在事务内闭合出产品 (1,3)，与既有读模型一致。
#[test]
fn transaction_derivation_sees_uncommitted_inputs() {
    let mut store = base_store();
    annotated_schema(&mut store);
    let nodes = chain(&mut store, 2); // committed edge 1→2 only; nothing to close yet
    assert_eq!(store.derive().unwrap(), 0);

    let produced;
    {
        let mut t = store.begin_transaction();
        let c = t.insert(Node(3), Provenance::Declared).unwrap();
        t.insert_relation(SCHEMA, &[(SRC, nodes[1]), (DST, c)], Provenance::Declared)
            .unwrap();
        // The uncommitted edge 2→3 is a legitimate trigger input.
        assert_eq!(t.derive().unwrap(), 1);
        produced = derived_ids(&t);
        assert_eq!(endpoints(&t, produced[0]), (1, 3));
        t.commit().unwrap();
    }
    assert_eq!(products(&store), [(1, 3)].into_iter().collect());
}

/// 中止行：首错后 derive 步骤被拒并回放首错，什么都不应用。
#[test]
fn aborted_transaction_rejects_derivation_with_the_first_error() {
    let mut store = base_store();
    annotated_schema(&mut store);
    chain(&mut store, 3);
    let ghost = ObjectId::from_raw(99).unwrap();

    let mut t = store.begin_transaction();
    assert!(matches!(
        t.insert_relation(SCHEMA, &[(SRC, ghost), (DST, ghost)], Provenance::Declared),
        Err(MerosError::NotFound(_))
    ));
    // The abort state replays the first error instead of running the step.
    assert!(matches!(t.derive(), Err(MerosError::NotFound(_))));
    drop(t);
    // Only the two declared chain edges exist; nothing was applied.
    assert_eq!(store.relations_of(SCHEMA).unwrap().count(), 2);
}

// -- Maintainer M-007 point 5.1: produced_at is the commit boundary -----------

/// 版本对应行：事务内产品的谱系 already names the boundary this transaction's
/// commit will produce (current revision + 1)——该版本尚未提交；commit 后该边界
/// 成为 live revision，produced_at 与之相等。回滚路径的「产物及谱系一起消失」
/// 由 rollback 行覆盖。
#[test]
fn produced_at_names_the_commit_boundary_and_is_transient_until_then() {
    let mut store = base_store();
    annotated_schema(&mut store);
    let nodes = chain(&mut store, 3); // committed edges 1→2, 2→3; closure not run yet
    let rev = store.revision();

    let produced;
    {
        let mut t = store.begin_transaction();
        let d = t.insert(Node(4), Provenance::Declared).unwrap();
        t.insert_relation(SCHEMA, &[(SRC, nodes[2]), (DST, d)], Provenance::Declared)
            .unwrap();
        // RYOW: committed edges plus the uncommitted 3→4 close three pairs.
        assert_eq!(t.derive().unwrap(), 3);
        produced = derived_ids(&t);
        // Mid-transaction the revision still reads the last committed value…
        assert_eq!(t.revision().as_u64(), rev.as_u64());
        // …while every product's lineage already names the boundary this
        // transaction's commit will produce — strictly beyond it, i.e. not yet
        // committed (M-007 point 5.1: produced_at is the actual commit
        // boundary, never the query-time revision).
        let stamps: Vec<u64> = produced
            .iter()
            .map(|id| t.lineage_of(*id).unwrap().produced_at().as_u64())
            .collect();
        assert!(stamps.iter().all(|s| *s == rev.as_u64() + 1));
        t.commit().unwrap();
    }
    // After the commit the named boundary is the live revision: from the moment
    // the products exist as committed state, produced_at equals it.
    assert_eq!(store.revision().as_u64(), rev.as_u64() + 1);
    for id in &produced {
        assert_eq!(
            store.lineage_of(*id).unwrap().produced_at().as_u64(),
            store.revision().as_u64()
        );
    }
}

// -- Determinism and closure completeness --------------------------------------

/// 确定性行：同一操作序列在两个全新 store 上产生相同产品集与完全相同的谱系记录
/// （含输入实例 id 与 produced_at）——「同操作序列 → 同谱系值」冻结约束。
#[test]
fn identical_operation_sequences_yield_identical_lineage() {
    let build = || {
        let mut store = base_store();
        annotated_schema(&mut store);
        chain(&mut store, 5);
        assert_eq!(store.derive().unwrap(), 6);
        let mut map: BTreeMap<(u32, u32), Lineage> = BTreeMap::new();
        for id in derived_ids(&store) {
            map.insert(endpoints(&store, id), store.lineage_of(id).unwrap());
        }
        map
    };
    let first = build();
    let second = build();
    assert_eq!(first.len(), 6); // non-empty control: the closure really ran
    assert_eq!(first, second);
}

/// 环完备性行（冻结规则语义的推论，超出验收矩阵的完备性证据）：二元环
/// {(x,y),(y,x)} 经共享中间对象触发闭合出 (x,x) 与 (y,y)——环的自反产品；
/// 谱系复合结构在自反产品上同样成立。终止性由有限候选集无条件保证（裁决 4）。
#[test]
fn a_two_cycle_closes_to_reflexive_products() {
    let mut store = base_store();
    annotated_schema(&mut store);
    let x = node(&mut store, 1);
    let y = node(&mut store, 2);
    edge(&mut store, x, y);
    edge(&mut store, y, x);

    assert_eq!(store.derive().unwrap(), 2);
    assert_eq!(products(&store), [(1, 1), (2, 2)].into_iter().collect());
    for id in derived_ids(&store) {
        assert_lineage_composes(&store, id);
    }
}

/// 空态行：无 schema 的 store 与「已注记但零实例」的 schema 都 derive == Ok(0)，
/// 后者 Revision 不变——「性质未声明/无输入」不是错误路径（默认关闭条款）。
#[test]
fn empty_and_instance_less_states_derive_nothing() {
    let mut store = Store::new();
    assert_eq!(store.derive().unwrap(), 0); // no schemas at all

    store.register_type::<Node>("t.node").unwrap();
    store.register_schema(SCHEMA, exactly_one_roles()).unwrap();
    store.declare_algebra(SCHEMA, annotation()).unwrap();
    let before = store.revision();
    assert_eq!(store.derive().unwrap(), 0); // annotated but instance-less
    assert_eq!(store.revision(), before); // zero products advance nothing
}
