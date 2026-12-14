//! PoC A — Knowledge & Evidence：跨领域语义验证的内存版原型。
//!
//! 本示例完全不依赖 Workflow、Task、Actor、Scheduler 或 Agent Loop：论文、观点、
//! 证据、主题与项目全部是调用方在本文件里定义的 L2 领域示例类型（AC-10）；对
//! `meros-core` 的调用只有 Core 公开原语——类型/Schema 注册、Data 对象插入与
//! `update_payload`、显式 Scope、Relation 查询与组合、全域 Provenance、显式
//! `Transitive` 注记与 `derive()`/`lineage_of`、以及 Transaction 原子变更。
//!
//! 场景刻意覆盖真实的工作流而非只验证 API 可调用：论文/观点/证据的版本更新、
//! 引用可达闭包推导与谱系、事务内多对象变更和回滚、以及删除一条基础引用后「历史
//! Derived 可达产品仍在，但当前基础引用查询不再含该边」的契约边界——历史 Derived
//! 不是当前有效事实，当前有效性须另行显式判定。
//!
//! 语义要点：论文 A 直接引用 B、B 直接引用 C，并不意味着 A 直接引用 C。因此
//! 「直接引用」`knowledge.cites` 保持为普通关系、不加 `Transitive` 注记；传递
//! 可达/祖先另立显式关系 `knowledge.citation_reachable` 并注记 `Transitive`。
//! 每条直接引用同时写成 `cites` 事实与 `citation_reachable` 的 Declared 基础边
//! （直接可达是可达性的基础情形），`derive()` 只在 `citation_reachable` 上补出
//! 间接可达闭包。这一区分正是 Meros 严格数学语义的体现：不把直接事实与传递
//! 闭包混为一个关系，Derived 可达产品也绝不称作直接引用。
//!
//! 运行：
//! ```sh
//! cargo run --locked -q -p meros-core --example poc_knowledge
//! ```

use std::collections::BTreeSet;

use meros_core::{
    AlgebraicAnnotation, MerosError, Multiplicity, ObjectId, Provenance, RoleJoinExt, RoleTarget,
    Store,
};

// -- L2 领域示例类型：只作为 Data 载荷，Core 不解释这些字段 ----------------

struct Paper {
    title: &'static str,
    year: u16,
}

struct Claim {
    text: &'static str,
    version: u8,
}

struct Evidence {
    label: &'static str,
}

const CITES: &str = "knowledge.cites";
const CITATION_REACHABLE: &str = "knowledge.citation_reachable";
const ASSERTS: &str = "knowledge.asserts";
const SUPPORTS: &str = "knowledge.supports";
const REBUTS: &str = "knowledge.rebuts";

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    register_schema(&mut store)?;

    // -- L2 领域数据：真实感的论文/观点/证据 --------------------------------
    let eve = store.insert(
        Paper {
            title: "Stale Derivations in Rule Systems",
            year: 2018,
        },
        Provenance::Declared,
    )?;
    let bob = store.insert(
        Paper {
            title: "Causal Provenance in Open Hypergraphs",
            year: 2019,
        },
        Provenance::Declared,
    )?;
    let alice = store.insert(
        Paper {
            title: "Consistency Models for Collaborative Knowledge Graphs",
            year: 2020,
        },
        Provenance::Declared,
    )?;
    let carol = store.insert(
        Paper {
            title: "Bounded Transitive Closure for Evidence Graphs",
            year: 2021,
        },
        Provenance::Declared,
    )?;
    let dave = store.insert(
        Paper {
            title: "Replica Recovery with Immutable Identity",
            year: 2022,
        },
        Provenance::Declared,
    )?;

    let c_prov = store.insert(
        Claim {
            text: "显式来源标记必须区分声明、观察与推导",
            version: 1,
        },
        Provenance::Declared,
    )?;
    let c_closure = store.insert(
        Claim {
            text: "显式规则下的受限传递闭包只保证历史闭合",
            version: 1,
        },
        Provenance::Declared,
    )?;
    let c_stale = store.insert(
        Claim {
            text: "历史 Derived 关系可直接充当当前有效授权",
            version: 1,
        },
        Provenance::Declared,
    )?;
    let c_identity = store.insert(
        Claim {
            text: "对象身份在版本替换与事务回滚后保持稳定",
            version: 1,
        },
        Provenance::Declared,
    )?;

    let e_bench = store.insert(
        Evidence {
            label: "benchmark artifact: provenance-tag separation",
        },
        Provenance::Observed,
    )?;
    let e_repl = store.insert(
        Evidence {
            label: "replication study: explicit-rule closure",
        },
        Provenance::Observed,
    )?;
    let e_counter = store.insert(
        Evidence {
            label: "counterexample log: stale derived edge after base deletion",
        },
        Provenance::Observed,
    )?;
    let e_identity = store.insert(
        Evidence {
            label: "transaction trace: identity survives rollback",
        },
        Provenance::Observed,
    )?;

    // -- Core Relation 写入：直接引用、可达基础边、断言、支持、反驳 ----------
    // 直接引用写入 `cites`；同一事实也作为 `citation_reachable` 的 Declared
    // 基础边（直接可达），后续间接可达闭包只由 derive() 在该 Schema 上推导。
    let _bob_eve = direct_citation(&mut store, bob, eve)?;
    // 这两条 alice→bob 基础边将在推导后被同一事务删除，用于区分历史 Derived
    // 产品与当前 Declared 基础事实。
    let (alice_bob, alice_bob_reachable) = direct_citation(&mut store, alice, bob)?;
    let _carol_alice = direct_citation(&mut store, carol, alice)?;
    let _dave_carol = direct_citation(&mut store, dave, carol)?;

    for (paper, claim) in [
        (bob, c_prov),
        (alice, c_prov),
        (carol, c_closure),
        (eve, c_stale),
        (dave, c_identity),
    ] {
        rel(
            &mut store,
            ASSERTS,
            &[("paper", paper), ("claim", claim)],
            Provenance::Declared,
        )?;
    }
    for (evidence, claim) in [
        (e_bench, c_prov),
        (e_repl, c_closure),
        (e_identity, c_identity),
    ] {
        rel(
            &mut store,
            SUPPORTS,
            &[("evidence", evidence), ("claim", claim)],
            Provenance::Observed,
        )?;
    }
    rel(
        &mut store,
        REBUTS,
        &[("evidence", e_counter), ("claim", c_stale)],
        Provenance::Observed,
    )?;

    assert_eq!(store.relations_of(CITES)?.count(), 4);
    assert_eq!(store.relations_of(CITATION_REACHABLE)?.count(), 4);
    assert_eq!(store.relations_of(ASSERTS)?.count(), 5);
    assert_eq!(store.relations_of(SUPPORTS)?.count(), 3);
    assert_eq!(store.relations_of(REBUTS)?.count(), 1);

    // -- Scope 组织主题与项目，并用 Core 原语组合查询 ------------------------
    let topic_closure = store
        .create_scope(
            [carol, alice, bob, c_closure, c_prov, e_repl, e_bench],
            Provenance::Declared,
        )?
        .object_id();
    let topic_provenance = store
        .create_scope(
            [eve, bob, c_prov, c_stale, e_counter, e_bench],
            Provenance::Declared,
        )?
        .object_id();
    let project_root = store
        .create_scope(
            [
                topic_closure,
                topic_provenance,
                dave,
                c_identity,
                e_identity,
            ],
            Provenance::Declared,
        )?
        .object_id();

    // 递归可达包含中间 Scope 与全部初始 Data 对象：2 个子主题 + 13 个对象。
    assert_eq!(store.reachable(project_root)?.len(), 15);
    let overlap = store
        .view(topic_closure)?
        .intersection(&store.view(topic_provenance)?);
    assert_eq!(
        overlap.iter().collect::<BTreeSet<_>>(),
        [bob, c_prov, e_bench].into_iter().collect()
    );

    // 惰性组合：先按类型筛选主题内论文，再用 RoleJoin 连接其断言的观点。
    let topic_papers: Vec<ObjectId> = store
        .view(topic_closure)?
        .filter(|id| store.type_key(id) == Some("knowledge.paper"))
        .iter()
        .collect();
    assert_eq!(topic_papers.len(), 3);
    let asserted_pairs: Vec<(ObjectId, ObjectId)> = topic_papers
        .into_iter()
        .role_join(&store, ASSERTS, "paper", "claim")?
        .collect();
    assert_eq!(asserted_pairs.len(), 3);
    assert!(asserted_pairs.contains(&(bob, c_prov)));
    assert!(asserted_pairs.contains(&(alice, c_prov)));
    assert!(asserted_pairs.contains(&(carol, c_closure)));

    // -- 版本更新：update_payload 保留身份与外部引用，来源标记随载荷替换 -----
    let rev_before_update = store.revision();
    store.update_payload(
        c_closure,
        Claim {
            text: "受限传递闭包只保证历史闭合；当前有效性须另行判定",
            version: 2,
        },
        Provenance::Observed,
    )?;
    assert_eq!(store.revision().as_u64(), rev_before_update.as_u64() + 1);
    let updated_claim = store.get::<Claim>(c_closure)?;
    assert_eq!(updated_claim.version, 2);
    assert_eq!(
        updated_claim.text,
        "受限传递闭包只保证历史闭合；当前有效性须另行判定"
    );
    assert_eq!(store.provenance_of(c_closure), Some(Provenance::Observed));
    let assertions_for_closure: Vec<ObjectId> =
        store.involving_role(ASSERTS, "claim", c_closure)?.collect();
    assert_eq!(assertions_for_closure.len(), 1);
    assert_eq!(
        bound_object(&store, assertions_for_closure[0], "paper")?,
        Some(carol)
    );

    // -- 显式 Transitive 注记 + derive()：可达闭包与谱系 ----------------------
    // `cites` 是直接引用，没有注记、不产生任何新实例；只有
    // `citation_reachable` 被注记为传递关系，derive() 补出间接可达产品。
    let rev_before_derive = store.revision();
    assert_eq!(store.derive()?, 6);
    assert_eq!(store.revision().as_u64(), rev_before_derive.as_u64() + 1);
    assert_eq!(declared_cites(&store)?.len(), 4);
    assert_eq!(derived_cites(&store)?.len(), 0);
    assert_eq!(store.relations_of(CITES)?.count(), 4);
    assert_eq!(declared_citation_reachable(&store)?.len(), 4);
    assert_eq!(derived_citation_reachable(&store)?.len(), 6);
    assert_eq!(store.relations_of(CITATION_REACHABLE)?.count(), 10);

    let expected_years: BTreeSet<(u16, u16)> = [
        (2020, 2018), // alice reaches eve
        (2021, 2019), // carol reaches bob
        (2021, 2018), // carol reaches eve
        (2022, 2020), // dave reaches alice
        (2022, 2019), // dave reaches bob
        (2022, 2018), // dave reaches eve
    ]
    .into_iter()
    .collect();
    assert_eq!(derived_endpoint_years(&store)?, expected_years);

    for product in derived_citation_reachable(&store)? {
        assert_eq!(store.provenance_of(product), Some(Provenance::Derived));
        let lineage = match store.lineage_of(product) {
            Some(lineage) => lineage,
            None => return Err(MerosError::NotFound(product)),
        };
        assert_eq!(
            lineage.rule(),
            &AlgebraicAnnotation::Transitive {
                r_from: "from".into(),
                r_to: "to".into(),
            }
        );
        assert_eq!(lineage.produced_at(), store.revision());
        assert_lineage_composes(&store, product)?;
    }
    let carol_bob_product = match find_derived_reachable_product(&store, carol, bob)? {
        Some(product) => product,
        None => return Err(MerosError::NotFound(carol)),
    };
    let sample_lineage = match store.lineage_of(carol_bob_product) {
        Some(lineage) => lineage,
        None => return Err(MerosError::NotFound(carol_bob_product)),
    };
    let sample_paper_title = store.get::<Paper>(carol)?.title;
    let alice_closure_before = declared_reachability_closure(&store, alice)?;
    assert_eq!(alice_closure_before, [bob, eve].into_iter().collect());

    // -- Transaction：多对象原子变更（含事务内 derive 与 RYOW） --------------
    let rev_before_tx = store.revision();
    let (frank, c_current, e_deletion) = store.transaction(|t| {
        let frank = t.insert(
            Paper {
                title: "Current-Effective Views over Monotone Derivations",
                year: 2023,
            },
            Provenance::Declared,
        )?;
        let c_current = t.insert(
            Claim {
                text: "当前有效性必须由当前事实与显式有效性关系判定",
                version: 1,
            },
            Provenance::Declared,
        )?;
        let e_deletion = t.insert(
            Evidence {
                label: "deletion trace: base edge removed, Derived product persists",
            },
            Provenance::Observed,
        )?;
        t.update_payload(
            c_identity,
            Claim {
                text: "对象身份在版本替换与事务回滚后保持稳定（复核版）",
                version: 2,
            },
            Provenance::Observed,
        )?;
        t.insert_relation(
            CITES,
            &[("citing", frank), ("cited", dave)],
            Provenance::Declared,
        )?;
        t.insert_relation(
            CITATION_REACHABLE,
            &[("from", frank), ("to", dave)],
            Provenance::Declared,
        )?;
        t.insert_relation(
            ASSERTS,
            &[("paper", frank), ("claim", c_current)],
            Provenance::Declared,
        )?;
        t.insert_relation(
            SUPPORTS,
            &[("evidence", e_deletion), ("claim", c_current)],
            Provenance::Observed,
        )?;
        t.insert_relation(
            REBUTS,
            &[("evidence", e_deletion), ("claim", c_stale)],
            Provenance::Observed,
        )?;
        t.add_member(topic_closure, frank)?;
        t.add_member(topic_closure, c_current)?;
        t.add_member(topic_provenance, e_deletion)?;

        // 事务内 derive 看见未提交输入（RYOW），但提交前 Revision 不变。
        assert_eq!(t.derive()?, 4);
        assert_eq!(t.revision(), rev_before_tx);
        assert_eq!(derived_citation_reachable(t)?.len(), 10);
        Ok((frank, c_current, e_deletion))
    })?;
    assert_eq!(store.revision().as_u64(), rev_before_tx.as_u64() + 1);
    assert!(store.exists(frank) && store.exists(c_current) && store.exists(e_deletion));
    assert_eq!(store.get::<Claim>(c_identity)?.version, 2);
    assert_eq!(store.provenance_of(c_identity), Some(Provenance::Observed));
    assert_eq!(
        store.involving_role(ASSERTS, "claim", c_identity)?.count(),
        1
    );
    assert_eq!(
        store.get::<Evidence>(e_deletion)?.label,
        "deletion trace: base edge removed, Derived product persists"
    );
    assert_eq!(store.reachable(project_root)?.len(), 18);
    assert_eq!(declared_cites(&store)?.len(), 5);
    assert_eq!(derived_cites(&store)?.len(), 0);
    assert_eq!(store.relations_of(CITES)?.count(), 5);
    assert_eq!(declared_citation_reachable(&store)?.len(), 5);
    assert_eq!(derived_citation_reachable(&store)?.len(), 10);
    assert_eq!(store.relations_of(CITATION_REACHABLE)?.count(), 15);
    assert_eq!(store.relations_of(ASSERTS)?.count(), 6);
    assert_eq!(store.relations_of(SUPPORTS)?.count(), 4);
    assert_eq!(store.relations_of(REBUTS)?.count(), 2);

    // 失败事务整笔回滚：新对象、关系与推导均不留痕，Revision 不推进。
    let ghost = match ObjectId::from_raw(9_000_000) {
        Some(id) => id,
        None => return Err(MerosError::NotFound(c_current)),
    };
    let papers_before_failed = store.objects_of_type("knowledge.paper").count();
    let rev_before_failed = store.revision();
    let failed = store.transaction(|t| -> Result<(), MerosError> {
        t.insert(
            Paper {
                title: "Rolled Back Draft",
                year: 2024,
            },
            Provenance::Declared,
        )?;
        t.insert_relation(
            CITES,
            &[("citing", frank), ("cited", ghost)],
            Provenance::Declared,
        )?;
        Ok(())
    });
    assert!(matches!(failed, Err(MerosError::NotFound(id)) if id == ghost));
    assert_eq!(
        store.objects_of_type("knowledge.paper").count(),
        papers_before_failed
    );
    assert_eq!(store.revision(), rev_before_failed);
    assert_eq!(derived_citation_reachable(&store)?.len(), 10);
    assert_eq!(store.relations_of(CITATION_REACHABLE)?.count(), 15);

    // -- 历史/当前边界：删除基础引用后，历史 Derived 产品仍在 -----------------
    // 同一事务删除 `cites` 直接引用与 `citation_reachable` Declared 基础边，
    // 保持原子性与单次 Revision +1。
    let rev_before_delete = store.revision();
    store.transaction(|t| -> Result<(), MerosError> {
        t.remove(alice_bob)?;
        t.remove(alice_bob_reachable)?;
        Ok(())
    })?;
    assert_eq!(store.revision().as_u64(), rev_before_delete.as_u64() + 1);
    assert!(!store.exists(alice_bob));
    assert!(!store.exists(alice_bob_reachable));

    // 当前基础事实不再包含已删直接引用或其可达基础边：各 4 条 Declared。
    assert_eq!(declared_cites(&store)?.len(), 4);
    assert_eq!(derived_cites(&store)?.len(), 0);
    assert_eq!(store.relations_of(CITES)?.count(), 4);
    assert_eq!(declared_citation_reachable(&store)?.len(), 4);
    assert_eq!(
        store.find_equivalent(CITES, &[("citing", alice), ("cited", bob)])?,
        None
    );
    assert_eq!(
        store.find_equivalent(CITATION_REACHABLE, &[("from", alice), ("to", bob)])?,
        None
    );
    // 历史 Derived 可达产品与谱系仍然存在（Core 是单调闭包、无撤回/TMS）。
    assert_eq!(derived_citation_reachable(&store)?.len(), 10);
    assert_eq!(store.relations_of(CITATION_REACHABLE)?.count(), 14);
    assert!(store.exists(carol_bob_product));
    assert_eq!(
        store.provenance_of(carol_bob_product),
        Some(Provenance::Derived)
    );
    let historical_lineage = match store.lineage_of(carol_bob_product) {
        Some(lineage) => lineage,
        None => return Err(MerosError::NotFound(carol_bob_product)),
    };
    // 间接可达谱系记录的是被删的 citation_reachable 基础边，而不是 cites 直接引用。
    assert!(historical_lineage.inputs().contains(&alice_bob_reachable));
    // 依赖已删边的历史 Derived 产品仍在，但不是当前基础闭包的一部分。
    let alice_eve_product = match find_derived_reachable_product(&store, alice, eve)? {
        Some(product) => product,
        None => return Err(MerosError::NotFound(alice)),
    };
    assert!(store.exists(alice_eve_product));
    // 当前基础闭包只沿当前 Declared 可达基础边计算（不含历史 Derived）。
    assert_eq!(
        declared_reachability_closure(&store, alice)?,
        BTreeSet::new()
    );
    assert_eq!(
        declared_reachability_closure(&store, carol)?,
        [alice].into_iter().collect()
    );
    assert_eq!(
        declared_reachability_closure(&store, bob)?,
        [eve].into_iter().collect()
    );
    assert_eq!(
        declared_reachability_closure(&store, dave)?,
        [carol, alice].into_iter().collect()
    );
    // 在当前存储事实（含历史 Derived）上重跑 derive：已闭合，无新增、Revision 不变。
    let rev_before_rederive = store.revision();
    assert_eq!(store.derive()?, 0);
    assert_eq!(store.revision(), rev_before_rederive);

    // -- 实测输出 ------------------------------------------------------------
    println!("── PoC A Knowledge & Evidence（内存版）");
    println!(
        "   初始：5 篇论文 / 4 个观点 / 4 份证据；4 条直接引用（cites）并同步为 4 条 citation_reachable Declared 基础边；项目可达 15 个对象，主题交集 3 个对象"
    );
    println!(
        "   版本更新：c_closure v1→v2，provenance=observed，论文 {} 的断言关系保持",
        sample_paper_title
    );
    println!(
        "   derive：cites 仍 4 条 Declared 直接引用（不推导）；citation_reachable 新增 6 条 Derived 可达，provenance={}，lineage 输入 {} 条，规则 Transitive(from→to)，produced_at={}",
        store
            .provenance_of(carol_bob_product)
            .map(|p| p.to_string())
            .unwrap_or_else(|| "none".to_owned()),
        sample_lineage.inputs().len(),
        sample_lineage.produced_at().as_u64(),
    );
    println!(
        "   事务提交：新增 1 篇论文/1 个观点/1 份证据 + 更新 + 成员 + derive 4 条；整笔 Revision +1，项目可达 18 个对象"
    );
    println!(
        "   回滚：失败事务零残留（论文数 {}，citation_reachable Derived 仍 10 条）",
        papers_before_failed
    );
    println!(
        "   历史/当前：同一事务删除 alice→bob 的 cites 直接引用与 citation_reachable Declared 基础边；当前 Declared 直接引用 4 条、当前 Declared 可达基础边 4 条，历史 Derived 可达仍 10 条（citation_reachable 总 14）；当前 base 可达 alice=0、carol=1；重跑 derive=0；历史 Derived ≠ 当前有效"
    );
    println!("poc_knowledge: all assertions passed");
    Ok(())
}

fn register_schema(store: &mut Store) -> Result<(), MerosError> {
    // L2 类型键与 Schema 仍由调用方声明；Core 只登记并强制结构契约。
    store.register_type::<Paper>("knowledge.paper")?;
    store.register_type::<Claim>("knowledge.claim")?;
    store.register_type::<Evidence>("knowledge.evidence")?;

    store.register_schema(
        CITES,
        [
            (
                "citing",
                RoleTarget::Data("knowledge.paper".into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "cited",
                RoleTarget::Data("knowledge.paper".into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    // 直接引用 Schema：两角色各 ExactlyOne，刻意不加 Transitive ——
    // A 引用 B、B 引用 C 不意味着 A 直接引用 C。
    store.register_schema(
        CITATION_REACHABLE,
        [
            (
                "from",
                RoleTarget::Data("knowledge.paper".into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "to",
                RoleTarget::Data("knowledge.paper".into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    // 只有显式注记的传递关系 Schema 才做可达闭包推导；`cites` 以及未注记的
    // ASSERTS/SUPPORTS/REBUTS 均不推导。
    store.declare_algebra(
        CITATION_REACHABLE,
        AlgebraicAnnotation::Transitive {
            r_from: "from".into(),
            r_to: "to".into(),
        },
    )?;

    store.register_schema(
        ASSERTS,
        [
            (
                "paper",
                RoleTarget::Data("knowledge.paper".into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "claim",
                RoleTarget::Data("knowledge.claim".into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        SUPPORTS,
        [
            (
                "evidence",
                RoleTarget::Data("knowledge.evidence".into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "claim",
                RoleTarget::Data("knowledge.claim".into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        REBUTS,
        [
            (
                "evidence",
                RoleTarget::Data("knowledge.evidence".into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "claim",
                RoleTarget::Data("knowledge.claim".into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    Ok(())
}

// -- 调用方组合查询辅助：Core 不提供遍历/规则引擎 ----------------------------

fn rel(
    store: &mut Store,
    schema: &str,
    bindings: &[(&str, ObjectId)],
    provenance: Provenance,
) -> Result<ObjectId, MerosError> {
    Ok(store
        .insert_relation(schema, bindings, provenance)?
        .object_id())
}

/// 写入一条直接引用事实（`cites`）及其可达基础边（`citation_reachable` Declared）。
fn direct_citation(
    store: &mut Store,
    citing: ObjectId,
    cited: ObjectId,
) -> Result<(ObjectId, ObjectId), MerosError> {
    let cites = rel(
        store,
        CITES,
        &[("citing", citing), ("cited", cited)],
        Provenance::Declared,
    )?;
    let reachable = rel(
        store,
        CITATION_REACHABLE,
        &[("from", citing), ("to", cited)],
        Provenance::Declared,
    )?;
    Ok((cites, reachable))
}

fn bound_object(
    store: &Store,
    relation: ObjectId,
    role: &str,
) -> Result<Option<ObjectId>, MerosError> {
    for (name, object) in store.bindings_of(relation)? {
        if name == role {
            return Ok(Some(object));
        }
    }
    Ok(None)
}

fn declared_cites(store: &Store) -> Result<Vec<ObjectId>, MerosError> {
    Ok(store
        .relations_of(CITES)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Declared))
        .collect())
}

fn derived_cites(store: &Store) -> Result<Vec<ObjectId>, MerosError> {
    Ok(store
        .relations_of(CITES)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect())
}

fn reachable_endpoints(
    store: &Store,
    relation: ObjectId,
) -> Result<(ObjectId, ObjectId), MerosError> {
    let from = match bound_object(store, relation, "from")? {
        Some(id) => id,
        None => return Err(MerosError::NotFound(relation)),
    };
    let to = match bound_object(store, relation, "to")? {
        Some(id) => id,
        None => return Err(MerosError::NotFound(relation)),
    };
    Ok((from, to))
}

fn declared_citation_reachable(store: &Store) -> Result<Vec<ObjectId>, MerosError> {
    Ok(store
        .relations_of(CITATION_REACHABLE)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Declared))
        .collect())
}

fn derived_citation_reachable(store: &Store) -> Result<Vec<ObjectId>, MerosError> {
    Ok(store
        .relations_of(CITATION_REACHABLE)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect())
}

fn paper_year(store: &Store, id: ObjectId) -> Result<u16, MerosError> {
    Ok(store.get::<Paper>(id)?.year)
}

fn derived_endpoint_years(store: &Store) -> Result<BTreeSet<(u16, u16)>, MerosError> {
    let mut years = BTreeSet::new();
    for product in derived_citation_reachable(store)? {
        let (from, to) = reachable_endpoints(store, product)?;
        years.insert((paper_year(store, from)?, paper_year(store, to)?));
    }
    Ok(years)
}

fn find_derived_reachable_product(
    store: &Store,
    from: ObjectId,
    to: ObjectId,
) -> Result<Option<ObjectId>, MerosError> {
    for product in derived_citation_reachable(store)? {
        if reachable_endpoints(store, product)? == (from, to) {
            return Ok(Some(product));
        }
    }
    Ok(None)
}

/// 顺序无关地验证 Transitive 谱系：两条输入实例经同一中间论文复合出可达产品端点。
fn assert_lineage_composes(store: &Store, product: ObjectId) -> Result<(), MerosError> {
    let lineage = match store.lineage_of(product) {
        Some(lineage) => lineage,
        None => return Err(MerosError::NotFound(product)),
    };
    assert_eq!(
        lineage.inputs().len(),
        2,
        "Transitive lineage has exactly two inputs"
    );
    let mut inputs = lineage.inputs().iter().copied();
    let first = match inputs.next() {
        Some(id) => id,
        None => return Err(MerosError::NotFound(product)),
    };
    let second = match inputs.next() {
        Some(id) => id,
        None => return Err(MerosError::NotFound(product)),
    };
    let (s0, d0) = reachable_endpoints(store, first)?;
    let (s1, d1) = reachable_endpoints(store, second)?;
    let (ps, pd) = reachable_endpoints(store, product)?;
    let forward = d0 == s1 && s0 == ps && d1 == pd;
    let backward = d1 == s0 && s1 == ps && d0 == pd;
    assert!(
        forward || backward,
        "lineage inputs must compose through one shared middle object"
    );
    Ok(())
}

/// 只沿当前 Declared 可达基础边计算的调用方闭包：不把历史 Derived 当当前事实。
fn declared_reachability_closure(
    store: &Store,
    start: ObjectId,
) -> Result<BTreeSet<ObjectId>, MerosError> {
    let mut edges = Vec::new();
    for id in declared_citation_reachable(store)? {
        edges.push(reachable_endpoints(store, id)?);
    }
    let mut reached = BTreeSet::new();
    let mut stack = vec![start];
    while let Some(current) = stack.pop() {
        for &(from, to) in &edges {
            if from == current && reached.insert(to) {
                stack.push(to);
            }
        }
    }
    Ok(reached)
}
