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
    AlgebraicAnnotation, DerivationInput, DerivationPlan, DerivationProduct, DerivationReason,
    DerivationStage, DeriveExt, DeriveTransactionExt, Lineage, MerosError, Multiplicity, ObjectId,
    Provenance, RoleTarget, Store,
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
fn aborted_transaction_rejects_even_empty_derivation() {
    let mut store = base_store();
    let mut tx = store.begin_transaction();
    let missing = ObjectId::from_raw(99).unwrap();
    let error = tx.remove(missing).unwrap_err();
    assert_eq!(tx.derive(), Err(error.clone()));
    assert_eq!(
        meros_core::apply_derivation_plan(&mut tx, &DerivationPlan::default()),
        Err(error.clone())
    );
    assert_eq!(tx.commit(), Err(error));
}

fn four_node_chain() -> (Store, [ObjectId; 4], [ObjectId; 3]) {
    let mut store = base_store();
    annotated_schema(&mut store);
    let nodes @ [a, b, c, d] = [1, 2, 3, 4].map(|v| node(&mut store, v));
    let edges = [(a, b), (b, c), (c, d)].map(|(x, y)| edge(&mut store, x, y));
    (store, nodes, edges)
}

fn proposed(endpoints: [ObjectId; 2], inputs: [DerivationInput; 2]) -> DerivationProduct {
    DerivationProduct {
        schema_key: SCHEMA.into(),
        rule: annotation(),
        endpoints,
        inputs,
    }
}

#[test]
fn aborted_transaction_rejects_derivation_with_the_first_error() {
    use DerivationInput::{Existing, Planned};

    let (mut store, [a, _, c, d], [ab, bc, cd]) = four_node_chain();
    let before = store.revision();

    // Partial application writes a→c first. Its new ID and c→d cannot prove d→a.
    let ac = ObjectId::from_raw(cd.as_raw() + 1).unwrap();
    let plan = DerivationPlan::try_new(vec![
        proposed([a, c], [Existing(ab), Existing(bc)]),
        proposed([d, a], [Planned(0), Existing(cd)]),
    ])
    .unwrap();
    let error = MerosError::InvalidDerivationPlan {
        stage: DerivationStage::Write,
        product_index: Some(1),
        reason: DerivationReason::InvalidWitness {
            inputs: [cd, ac],
            endpoints: [d, a],
        },
    };
    let mut tx = store.begin_transaction();
    assert_eq!(
        meros_core::apply_derivation_plan(&mut tx, &plan),
        Err(error.clone())
    );
    assert_eq!(tx.derive(), Err(error.clone()));
    assert_eq!(tx.commit(), Err(error));
    assert_eq!(store.revision(), before);
    assert_eq!(
        store.relations_of(SCHEMA).unwrap().collect::<Vec<_>>(),
        [ab, bc, cd]
    );
    assert_eq!(store.lineage_of(ac), None);
    assert_eq!(node(&mut store, 5).as_raw(), ac.as_raw() + 1);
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

mod transitive_plan {
    use std::cell::{Cell, RefCell};

    use meros_core::{
        Capability, CapabilityProvider, DerivationRead, Deriver, MerosCore, SchemaDef,
        TransitiveDeriver,
    };

    use super::*;

    // A component written against libmeros plugs directly into the meros-core host.
    struct Proposal(Vec<DerivationProduct>);

    impl CapabilityProvider for Proposal {
        fn capability() -> Capability {
            TransitiveDeriver::capability()
        }
    }

    impl libmeros::composition::Deriver for Proposal {
        fn plan<R: DerivationRead + ?Sized>(
            &self,
            _: &R,
        ) -> Result<DerivationPlan, libmeros::MerosError> {
            DerivationPlan::try_new(self.0.clone())
        }
    }

    #[test]
    fn rejects_bad_triggers_before_any_plan_can_be_applied() {
        use DerivationInput::{Existing, Planned};
        use DerivationReason::*;
        use DerivationStage::{Closure, Plan};

        let (mut store, [a, b, c, d], edges) = four_node_chain();
        let [ab, bc, cd] = edges.map(Existing);
        let ac = proposed([a, c], [ab, bc]);
        let bd = proposed([b, d], [bc, cd]);
        let ad = proposed([a, d], [Planned(0), cd]);
        let before = store.revision();

        // Reuse the same store so the first valid write detects any IDs consumed
        // during planning. All expected products are independent of the planner.
        let mut reject = |proposal, stage, product_index, reason| {
            let mut core = MerosCore::builder()
                .store(std::mem::take(&mut store))
                .derivation(Proposal(proposal))
                .build()
                .unwrap();
            assert_eq!(
                core.derive(),
                Err(MerosError::InvalidDerivationPlan {
                    stage,
                    product_index,
                    reason,
                })
            );
            assert_eq!(core.revision(), before);
            assert!(derived_ids(core.store()).is_empty());
            store = core.into_parts().0;
        };
        for index in [1, 2, usize::MAX] {
            reject(
                vec![ac.clone(), proposed([b, d], [bc, Planned(index)])],
                Plan,
                Some(1),
                ForwardReference { index },
            );
        }
        let mut cross = ad.clone();
        cross.schema_key = "t.other".into();
        reject(
            vec![ac.clone(), cross],
            Plan,
            Some(1),
            CrossSchemaReference { index: 0 },
        );
        reject(
            vec![proposed([a, c], [ab, ab])],
            Plan,
            Some(0),
            ReusedInput { input: ab },
        );
        for (items, endpoints) in [(vec![], [a, c]), (vec![ac.clone(), bd.clone()], [a, d])] {
            reject(
                items,
                Closure,
                None,
                MissingEdge {
                    schema: SCHEMA.into(),
                    endpoints,
                },
            );
        }
        reject(
            vec![ac.clone(), ac.clone()],
            Closure,
            Some(1),
            DuplicateProduct { endpoints: [a, c] },
        );
        reject(
            vec![ac.clone(), proposed([d, a], [Planned(0), cd])],
            Closure,
            Some(1),
            EndpointMismatch {
                expected: [a, d],
                actual: [d, a],
            },
        );

        let mut core = MerosCore::builder()
            .store(store)
            .derivation(Proposal(vec![ac, bd, ad]))
            .build()
            .unwrap();
        assert_eq!(core.derive(), Ok(3));
        assert_eq!(core.revision().as_u64(), before.as_u64() + 1);
        assert_eq!(derived_ids(core.store())[0].as_raw(), edges[2].as_raw() + 1);
        assert_eq!(
            products(core.store()),
            BTreeSet::from([(1, 3), (2, 4), (1, 4)])
        );
    }

    #[test]
    fn diamond_keeps_the_first_trigger_with_reversed_roles_and_equivalent_instances() {
        let mut store = base_store();
        annotated_schema(&mut store);
        let [a, b, c, d] = [1, 2, 3, 4].map(|value| node(&mut store, value));

        // a→c has the earliest instance ID even though b sorts before c.
        let ac = store
            .insert_relation(SCHEMA, &[(DST, c), (SRC, a)], Provenance::Observed)
            .unwrap()
            .object_id();
        edge(&mut store, a, b);
        edge(&mut store, b, d);
        edge(&mut store, a, c);
        let cd = edge(&mut store, c, d);
        edge(&mut store, c, d);

        assert_eq!(store.derive().unwrap(), 1);
        let product = derived_ids(&store)[0];
        assert_eq!(bound_objects(&store, product), (a, d));
        assert_eq!(
            store.lineage_of(product).unwrap().inputs(),
            &BTreeSet::from([ac, cd])
        );
        assert_eq!(store.derive().unwrap(), 0);
    }

    #[test]
    fn planned_inputs_use_global_indices_across_schemas() {
        const SECOND: &str = "t.other";
        let mut store = base_store();
        store.register_schema(SECOND, exactly_one_roles()).unwrap();
        store.declare_algebra(SECOND, annotation()).unwrap();
        annotated_schema(&mut store);
        let [a, b, c, d] = [1, 2, 3, 4].map(|value| node(&mut store, value));
        edge(&mut store, a, b);
        edge(&mut store, b, c);
        let [_, _, cd] = [(a, b), (b, c), (c, d)].map(|(x, y)| {
            store
                .insert_relation(SECOND, &[(SRC, x), (DST, y)], Provenance::Declared)
                .unwrap()
                .object_id()
        });

        // Both schemas produce a→c. Only the second one's product can trigger a→d.
        let plan = TransitiveDeriver.plan(&store).unwrap();
        assert_eq!(plan.len(), 4);
        assert_eq!(
            plan.products()[3].inputs,
            [DerivationInput::Planned(1), DerivationInput::Existing(cd)]
        );
        assert_eq!(store.derive().unwrap(), 4);
        let product = |to| {
            store
                .find_equivalent(SECOND, &[(SRC, a), (DST, to)])
                .unwrap()
                .unwrap()
        };
        let lineage = store.lineage_of(product(d)).unwrap();
        assert_eq!(lineage.inputs(), &BTreeSet::from([product(c), cd]));
    }

    struct ReadProbe {
        store: Store,
        enumerations: Cell<usize>,
        bindings: RefCell<Vec<ObjectId>>,
        fail_enumeration: bool,
        fail_binding: Option<ObjectId>,
    }

    impl ReadProbe {
        fn new() -> Self {
            let mut store = base_store();
            annotated_schema(&mut store);
            chain(&mut store, 5);
            Self {
                store,
                enumerations: Cell::new(0),
                bindings: RefCell::default(),
                fail_enumeration: false,
                fail_binding: None,
            }
        }
    }

    impl DerivationRead for ReadProbe {
        fn derivation_schema_names(&self) -> Vec<String> {
            self.store.derivation_schema_names()
        }

        fn derivation_schema(&self, key: &str) -> Option<&SchemaDef> {
            self.store.derivation_schema(key)
        }

        fn derivation_relations_of(&self, key: &str) -> Result<Vec<ObjectId>, MerosError> {
            self.enumerations.set(self.enumerations.get() + 1);
            if self.fail_enumeration {
                return Err(MerosError::SchemaNotFound(key.to_owned()));
            }
            self.store.derivation_relations_of(key)
        }

        fn derivation_bindings_of(
            &self,
            id: ObjectId,
        ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
            self.bindings.borrow_mut().push(id);
            if self.fail_binding == Some(id) {
                return Err(MerosError::NotFound(id));
            }
            self.store.derivation_bindings_of(id)
        }
    }

    #[test]
    fn reads_each_input_once_for_the_entire_closure() {
        let view = ReadProbe::new();
        let ids = view.store.derivation_relations_of(SCHEMA).unwrap();
        assert_eq!(TransitiveDeriver.plan(&view).unwrap().len(), 6);
        let reads = view.bindings.into_inner();
        assert_eq!((view.enumerations.get(), reads.len()), (1, ids.len()));
        assert_eq!(reads, ids);
    }

    #[test]
    fn propagates_relation_enumeration_error() {
        let view = ReadProbe {
            fail_enumeration: true,
            ..ReadProbe::new()
        };
        assert_eq!(
            TransitiveDeriver.plan(&view),
            Err(MerosError::SchemaNotFound(SCHEMA.to_owned()))
        );
    }

    #[test]
    fn propagates_binding_error_instead_of_planning_a_partial_closure() {
        let mut view = ReadProbe::new();
        let missing = view.store.relations_of(SCHEMA).unwrap().last().unwrap();
        view.fail_binding = Some(missing);
        assert_eq!(
            TransitiveDeriver.plan(&view),
            Err(MerosError::NotFound(missing))
        );
    }
}

mod session_tests {
    use super::*;
    use meros_core::{Deriver, TransitiveDeriver, TransitiveSession};

    fn insert(session: &mut TransitiveSession<'_, Store>, a: ObjectId, b: ObjectId) -> ObjectId {
        session
            .insert_relation(SCHEMA, &[(DST, b), (SRC, a)], Provenance::Observed)
            .unwrap()
            .object_id()
    }

    fn check_and_derive(session: &mut TransitiveSession<'_, Store>) -> usize {
        let before = session.view().revision().as_u64();
        let expected = TransitiveDeriver.plan(session.view()).unwrap();
        assert_eq!(session.plan().unwrap(), expected);
        assert_eq!(session.view().revision().as_u64(), before);
        assert_eq!(session.derive().unwrap(), expected.len());
        assert_eq!(
            session.view().revision().as_u64(),
            before + u64::from(!expected.is_empty())
        );
        assert!(TransitiveDeriver.plan(session.view()).unwrap().is_empty());
        expected.len()
    }

    #[test]
    fn later_queued_edges_see_new_products_and_lineage_survives_removal() {
        let mut store = base_store();
        annotated_schema(&mut store);
        let [a, b, c, d] = [1, 2, 3, 4].map(|v| node(&mut store, v));
        let bc = edge(&mut store, b, c);
        let ab = edge(&mut store, a, b);
        edge(&mut store, a, c);
        let mut session = TransitiveSession::new(&mut store);
        assert_eq!(check_and_derive(&mut session), 0);

        // FIFO visits a→b after b→c creates b→d, before a→c can use c→d.
        insert(&mut session, c, d);
        assert_eq!(check_and_derive(&mut session), 2);
        let ids = derived_ids(session.view());
        let (bd, ad) = (ids[0], ids[1]);
        assert_eq!(bound_objects(session.view(), bd), (b, d));
        assert_eq!(bound_objects(session.view(), ad), (a, d));
        let lineage = session.view().lineage_of(ad).unwrap();
        assert_eq!(lineage.inputs(), &BTreeSet::from([ab, bd]));

        session.remove(bd).unwrap();
        let revision = session.view().revision();
        assert_eq!(session.remove(bd), Err(MerosError::NotFound(bd)));
        assert_eq!(
            session.insert_relation(SCHEMA, &[(SRC, a)], Provenance::Declared),
            Err(MerosError::MissingRole {
                schema: SCHEMA.into(),
                role: DST.into()
            })
        );
        assert_eq!(session.view().revision(), revision);
        assert_eq!(check_and_derive(&mut session), 1);
        assert!(!session.view().exists(bd));
        session.remove(bc).unwrap();
        assert_eq!(check_and_derive(&mut session), 0);
        assert_eq!(session.view().lineage_of(ad), Some(lineage));
        assert_eq!(products(session.view()), BTreeSet::from([(1, 4), (2, 4)]));
    }

    #[test]
    fn duplicate_left_does_not_get_a_second_turn_after_a_new_trigger() {
        let mut store = base_store();
        annotated_schema(&mut store);
        let [x, y, a, b] = [1, 2, 3, 4].map(|v| node(&mut store, v));
        edge(&mut store, x, y);
        edge(&mut store, y, a);
        edge(&mut store, x, y);
        let xa = edge(&mut store, x, a);
        let mut session = TransitiveSession::new(&mut store);
        check_and_derive(&mut session);
        let ab = insert(&mut session, a, b);
        assert_eq!(check_and_derive(&mut session), 2);
        let xb = derived_ids(session.view())[1];
        assert_eq!(
            session.view().lineage_of(xb).unwrap().inputs(),
            &BTreeSet::from([xa, ab])
        );
    }

    #[test]
    fn sparse_words_keep_destination_order_and_the_matching_trigger() {
        use meros_core::DerivationInput::Existing;
        let mut store = base_store();
        annotated_schema(&mut store);
        let nodes: Vec<_> = (1..=257).map(|i| node(&mut store, i)).collect();
        let [a, b] = [nodes[0], nodes[1]];
        let ab = edge(&mut store, a, b);
        let mut edges = BTreeMap::new();
        for raw in [257, 128, 65, 127, 64, 63, 3] {
            let c = nodes[raw - 1];
            edges.insert(c, edge(&mut store, b, c));
        }
        edge(&mut store, a, nodes[63]);
        edges.remove(&nodes[63]);
        let plan = TransitiveDeriver.plan(&store).unwrap();
        assert_eq!(plan.len(), edges.len());
        for (product, (c, bc)) in plan.products().iter().zip(edges) {
            assert_eq!(product.endpoints, [a, c]);
            assert_eq!(product.inputs, [Existing(ab), Existing(bc)]);
        }
    }

    #[test]
    fn pending_removal_can_lose_either_endpoint() {
        for index in 0..2 {
            let mut store = base_store();
            annotated_schema(&mut store);
            let nodes = chain(&mut store, 2);
            let id = store.relations_of(SCHEMA).unwrap().next().unwrap();
            let mut session = TransitiveSession::new(&mut store);
            check_and_derive(&mut session);
            session.remove(id).unwrap();
            session.remove(nodes[index]).unwrap();
            assert_eq!(check_and_derive(&mut session), 0);
        }
    }

    #[test]
    fn all_three_node_graphs_match_full_plans_across_single_and_batched_edits() {
        for mask in 0_u16..512 {
            let mut store = base_store();
            annotated_schema(&mut store);
            let nodes = [1, 2, 3].map(|v| node(&mut store, v));
            let [a, b, c] = nodes;
            for i in 0..9 {
                if mask & (1 << i) != 0 {
                    edge(&mut store, nodes[i / 3], nodes[i % 3]);
                }
            }
            let mut session = TransitiveSession::new(&mut store);
            check_and_derive(&mut session);
            insert(&mut session, a, b);
            check_and_derive(&mut session);
            // If a→b was already present, removing its first instance changes the trigger.
            let first_ab = session
                .view()
                .find_equivalent(SCHEMA, &[(SRC, a), (DST, b)])
                .unwrap()
                .unwrap();
            session.remove(first_ab).unwrap();
            check_and_derive(&mut session);
            insert(&mut session, a, a);
            check_and_derive(&mut session);

            insert(&mut session, b, c);
            assert_eq!(
                session.plan().unwrap(),
                TransitiveDeriver.plan(session.view()).unwrap()
            );
            insert(&mut session, c, a);
            check_and_derive(&mut session);
        }
    }
}
