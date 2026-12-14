//! PoC C — Semantic Analysis：确定性程序与关系分析的内存版原型。
//!
//! 本示例是 M-009 的 L2 领域原型：`ProgramEntity`、`SemanticFact` 与
//! `analysis.*` 关系 Schema 都只在本文件内定义，`meros-core` 保持领域无关
//! （AC-10），不引入源码解析器、编译器、真值维护系统或外部依赖。
//!
//! 数据源是仓库基线 `9ebe36c` 中可逐条核对的事实（固定嵌入，不读文件、
//! 不依赖 cwd、时间、随机数或外部服务）：
//!
//! 1. `crates/meros-core/src/*.rs`（不含 `lib.rs` 的 `mod` 声明）非测试区的
//!    `use crate::...` 语句给出的模块直接依赖，共 42 条；
//! 2. `specs/*.md` 的「实现对应」与验收测试映射，以及
//!    `crates/meros-core/tests/*.rs` 文件头说明；
//! 3. `.agents/checks/registry.toml` 的检查命令与 `--test`/`--example` 目标；
//! 4. `crates/meros-core/examples/{poc,tour}.rs` 的 `use meros_core::{...}`
//!    与 `crates/meros-core/src/lib.rs` 的 `pub use` 重导出映射；
//! 5. `crates/meros-core/Cargo.toml` 的空 `[dependencies]`/`[dev-dependencies]`
//!    与 `specs/` 的七份契约数量。
//!
//! 场景：建模与查询 → 类型约束拒绝 → 显式 `Transitive` 注记与 `derive()`
//! 谱系 → 事实版本替换 → 事务内依赖重组（撤销 store→index、新增 id→error、
//! 重新 derive）→ 历史 Derived 与当前有效事实分离 → 失败事务零残留 →
//! 两个独立 Store 的确定性对照。
//!
//! 运行：
//! ```sh
//! cargo run --locked -q -p meros-core --example poc_analysis
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use meros_core::{
    AlgebraicAnnotation, MerosError, Multiplicity, ObjectId, Provenance, Revision, RoleJoinExt,
    RoleTarget, Store,
};

// -- L2 领域示例类型：Core 只保存载荷，不解释这些字段 -----------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum EntityKind {
    Module,
    Spec,
    Test,
    Check,
    Example,
    Change,
}

struct ProgramEntity {
    kind: EntityKind,
    name: &'static str,
    location: &'static str,
}

struct SemanticFact {
    statement: &'static str,
    version: u32,
}

const ENTITY: &str = "analysis.program_entity";
const FACT: &str = "analysis.semantic_fact";
const DEPENDS_ON: &str = "analysis.depends_on";
const IMPLEMENTS: &str = "analysis.implements";
const VALIDATED_BY: &str = "analysis.validated_by";
const CHECKED_BY: &str = "analysis.checked_by";
const USES_API: &str = "analysis.uses_api";
const INVALIDATED_BY: &str = "analysis.invalidated_by";

// -- 真实仓库事实（固定快照，基线 9ebe36c） --------------------------------

struct ModuleFact {
    name: &'static str,
    location: &'static str,
    /// `use crate::{...}` 指向的内部模块（仅非测试区）。
    imports: &'static [&'static str],
}

// 来源：crates/meros-core/src/*.rs 生产代码中的 `use crate::...`。
// 每个模块的 imports 按源文件 `use` 语句逐条核对（去重、只取模块名）。
const MODULE_FACTS: &[ModuleFact] = &[
    ModuleFact {
        name: "derivation",
        location: "crates/meros-core/src/derivation.rs",
        imports: &["error", "id", "object", "relation", "schema", "store"],
    },
    ModuleFact {
        name: "dynamic",
        location: "crates/meros-core/src/dynamic.rs",
        imports: &["error", "id", "object", "store"],
    },
    ModuleFact {
        name: "error",
        location: "crates/meros-core/src/error.rs",
        imports: &["id"],
    },
    ModuleFact {
        name: "id",
        location: "crates/meros-core/src/id.rs",
        imports: &[],
    },
    ModuleFact {
        name: "index",
        location: "crates/meros-core/src/index.rs",
        imports: &["id"],
    },
    ModuleFact {
        name: "object",
        location: "crates/meros-core/src/object.rs",
        imports: &["dynamic", "id", "types"],
    },
    ModuleFact {
        name: "relation",
        location: "crates/meros-core/src/relation.rs",
        imports: &["error", "id", "object", "schema", "store"],
    },
    ModuleFact {
        name: "schema",
        location: "crates/meros-core/src/schema.rs",
        imports: &["error", "id", "object", "types"],
    },
    ModuleFact {
        name: "scope",
        location: "crates/meros-core/src/scope.rs",
        imports: &["error", "id", "object", "store"],
    },
    ModuleFact {
        name: "store",
        location: "crates/meros-core/src/store.rs",
        imports: &[
            "dynamic", "error", "id", "index", "object", "relation", "schema", "types",
        ],
    },
    ModuleFact {
        name: "transaction",
        location: "crates/meros-core/src/transaction.rs",
        imports: &["error", "id", "object", "relation", "store"],
    },
    ModuleFact {
        name: "types",
        location: "crates/meros-core/src/types.rs",
        imports: &["error"],
    },
];

const SPEC_FACTS: &[(&str, &str)] = &[
    ("object-model", "specs/object-model.md"),
    ("scope-semantics", "specs/scope-semantics.md"),
    ("relation-semantics", "specs/relation-semantics.md"),
    ("query-and-invariants", "specs/query-and-invariants.md"),
    ("snapshot-semantics", "specs/snapshot-semantics.md"),
    (
        "provenance-and-derivation",
        "specs/provenance-and-derivation.md",
    ),
    (
        "transaction-read-consistency",
        "specs/transaction-read-consistency.md",
    ),
];

const TEST_FACTS: &[(&str, &str)] = &[
    ("contracts", "crates/meros-core/tests/contracts.rs"),
    ("derivation", "crates/meros-core/tests/derivation.rs"),
    (
        "dynamic_scopes",
        "crates/meros-core/tests/dynamic_scopes.rs",
    ),
    ("provenance", "crates/meros-core/tests/provenance.rs"),
    (
        "read_consistency",
        "crates/meros-core/tests/read_consistency.rs",
    ),
    ("scaling", "crates/meros-core/tests/scaling.rs"),
    ("set_laws", "crates/meros-core/tests/set_laws.rs"),
    (
        "snapshot_composition",
        "crates/meros-core/tests/snapshot_composition.rs",
    ),
    ("state_machine", "crates/meros-core/tests/state_machine.rs"),
    ("transaction", "crates/meros-core/tests/transaction.rs"),
];

// 来源：.agents/checks/registry.toml 的 11 个 [checks.<id>] 条目。
const CHECK_FACTS: &[(&str, &str)] = &[
    ("format", ".agents/checks/registry.toml#checks.format"),
    (
        "check-core",
        ".agents/checks/registry.toml#checks.check-core",
    ),
    ("lint-core", ".agents/checks/registry.toml#checks.lint-core"),
    ("test-core", ".agents/checks/registry.toml#checks.test-core"),
    (
        "example-poc",
        ".agents/checks/registry.toml#checks.example-poc",
    ),
    ("harness", ".agents/checks/registry.toml#checks.harness"),
    (
        "harness-tests",
        ".agents/checks/registry.toml#checks.harness-tests",
    ),
    (
        "fmt-harness",
        ".agents/checks/registry.toml#checks.fmt-harness",
    ),
    (
        "lint-harness",
        ".agents/checks/registry.toml#checks.lint-harness",
    ),
    (
        "example-tour",
        ".agents/checks/registry.toml#checks.example-tour",
    ),
    (
        "scaling-bench",
        ".agents/checks/registry.toml#checks.scaling-bench",
    ),
];

const EXAMPLE_FACTS: &[(&str, &str)] = &[
    ("poc", "crates/meros-core/examples/poc.rs"),
    ("tour", "crates/meros-core/examples/tour.rs"),
];

// 来源：各 spec 文首「实现对应 `crates/meros-core/src/...`」或实现载体说明。
const IMPLEMENTS_FACTS: &[(&str, &[&str])] = &[
    // specs/object-model.md:5
    ("object-model", &["id", "types", "object", "store"]),
    // specs/relation-semantics.md:5
    ("relation-semantics", &["relation", "schema"]),
    // specs/scope-semantics.md:5
    ("scope-semantics", &["scope"]),
    // specs/snapshot-semantics.md:3
    ("snapshot-semantics", &["store", "relation", "scope"]),
    // specs/provenance-and-derivation.md:3,5（派生引擎在 src/derivation.rs）
    (
        "provenance-and-derivation",
        &["store", "transaction", "scope", "relation", "derivation"],
    ),
    // specs/transaction-read-consistency.md:3
    (
        "transaction-read-consistency",
        &["store", "transaction", "dynamic", "types"],
    ),
];

// 来源：specs 正文的验收测试指针与 tests/*.rs 文件头说明。
const VALIDATED_BY_FACTS: &[(&str, &[&str])] = &[
    // specs/query-and-invariants.md:39-43；tests/transaction.rs:1-2
    ("object-model", &["contracts", "transaction"]),
    // specs/scope-semantics.md:3,5,44,47
    (
        "scope-semantics",
        &["set_laws", "dynamic_scopes", "read_consistency"],
    ),
    // specs/relation-semantics.md:46；tests/transaction.rs:1-2
    ("relation-semantics", &["provenance", "transaction"]),
    // specs/query-and-invariants.md:18,39-48
    (
        "query-and-invariants",
        &[
            "contracts",
            "set_laws",
            "provenance",
            "read_consistency",
            "snapshot_composition",
        ],
    ),
    // specs/snapshot-semantics.md:3,24
    (
        "snapshot-semantics",
        &["snapshot_composition", "read_consistency"],
    ),
    // specs/provenance-and-derivation.md:3,5,137
    (
        "provenance-and-derivation",
        &["derivation", "provenance", "contracts"],
    ),
    // specs/transaction-read-consistency.md:3,54-59
    (
        "transaction-read-consistency",
        &["read_consistency", "dynamic_scopes", "snapshot_composition"],
    ),
];

// 来源：examples/poc.rs:19、examples/tour.rs:13-15 的 `use meros_core::{...}`
// 对应 src/lib.rs:59-68 的 `pub use crate::<module>::...`。每个例子指向其使用
// 的公开 API 来源模块。
const USES_API_FACTS: &[(&str, &[&str])] = &[
    ("poc", &["error", "id", "object", "schema", "store"]),
    (
        "tour",
        &[
            "error", "id", "object", "relation", "schema", "scope", "store",
        ],
    ),
];

// 来源：crates/meros-core/Cargo.toml:6-8（两个依赖段均为空）；specs/ 七份契约。
const FACT_ZERO_DEPS: &str =
    "meros-core 零外部依赖：Cargo.toml [dependencies]/[dev-dependencies] 为空";
const FACT_SPEC_COUNT: &str = "specs/ 下共 7 份冻结 Core 语义契约";
const FACT_SNAPSHOT_S0: &str =
    "分析快照 S0（基线 9ebe36c）：42 条 Declared 模块依赖，derive 新增 34 条 Derived，闭包 76 对";
const FACT_LABEL_V1: &str = "当前分析快照标签：S0-baseline";
const FACT_LABEL_V2: &str = "当前分析快照标签：S0-baseline（复核 v2）";
const FACT_SNAPSHOT_S1: &str =
    "分析快照 S1（场景重组）：撤销 store→index、新增 id→error；当前 Declared 闭包 72 对";

// -- 可对照的确定性结果记录 --------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct DerivedRecord {
    product: ObjectId,
    from: &'static str,
    to: &'static str,
    provenance: Provenance,
    rule: AlgebraicAnnotation,
    inputs: BTreeSet<ObjectId>,
    produced_at: Revision,
}

struct RunOutcome {
    initial_direct_count: usize,
    initial_closure_count: usize,
    initial_derived_count: usize,
    initial_depends_total: usize,
    final_direct_count: usize,
    final_derived_count: usize,
    final_depends_total: usize,
    current_closure_count: usize,
    new_derived_count: usize,
    effective_fact_count: usize,
    updated_fact_version: u32,
    sample_from: &'static str,
    sample_to: &'static str,
    sample_inputs: usize,
    sample_produced_at: Revision,
    final_revision: Revision,
    revision_trace: Vec<u64>,
    derived_records: Vec<DerivedRecord>,
    entity_count: usize,
    scope_reachable: usize,
}

static ASSERTIONS: AtomicUsize = AtomicUsize::new(0);

macro_rules! check {
    ($cond:expr $(, $($arg:tt)+)?) => {{
        assert!($cond $(, $($arg)+)?);
        ASSERTIONS.fetch_add(1, Ordering::Relaxed);
    }};
}

macro_rules! check_eq {
    ($left:expr, $right:expr $(, $($arg:tt)+)?) => {{
        assert_eq!($left, $right $(, $($arg)+)?);
        ASSERTIONS.fetch_add(1, Ordering::Relaxed);
    }};
}

fn main() -> Result<(), MerosError> {
    let mut store_a = Store::new();
    let outcome_a = execute(&mut store_a)?;
    let checks_a = ASSERTIONS.load(Ordering::Relaxed);
    let mut store_b = Store::new();
    let outcome_b = execute(&mut store_b)?;
    let checks_b = ASSERTIONS.load(Ordering::Relaxed) - checks_a;

    // -- 确定性回归：两个独立 Store 的完整序列逐项一致 -----------------------
    let det_start = ASSERTIONS.load(Ordering::Relaxed);
    check_eq!(checks_a, checks_b);
    check_eq!(outcome_a.derived_records, outcome_b.derived_records);
    check_eq!(outcome_a.revision_trace, outcome_b.revision_trace);
    check_eq!(outcome_a.final_revision, outcome_b.final_revision);
    check_eq!(
        outcome_a.initial_derived_count,
        outcome_b.initial_derived_count
    );
    check_eq!(outcome_a.final_derived_count, outcome_b.final_derived_count);
    check_eq!(
        outcome_a.current_closure_count,
        outcome_b.current_closure_count
    );
    check_eq!(
        outcome_a.effective_fact_count,
        outcome_b.effective_fact_count
    );
    check_eq!(outcome_a.final_depends_total, outcome_b.final_depends_total);
    let det_checks = ASSERTIONS.load(Ordering::Relaxed) - det_start;

    let o = &outcome_a;
    println!("── PoC C Semantic Analysis（内存版，仓库基线 9ebe36c）");
    println!(
        "   仓库事实：12 个源码模块 / {} 条直接依赖（闭包 {} 对）/ 7 份 specs / 10 个测试文件 / 11 个注册检查 / 2 个示例公开 API 使用",
        o.initial_direct_count, o.initial_closure_count
    );
    println!(
        "   初始 derive：新增 {} 条 Derived depends_on（关系 {} 条），provenance=derived，规则 Transitive(dependent→dependency)，样本 {}→{} 谱系输入 {} 条，produced_at={}",
        o.initial_derived_count,
        o.initial_depends_total,
        o.sample_from,
        o.sample_to,
        o.sample_inputs,
        o.sample_produced_at.as_u64()
    );
    println!(
        "   依赖重组事务：撤销 store→index、新增 id→error，事务内 derive 新增 {} 条；整笔 Revision +1；当前 Declared 直接边 {} 条 / 调用方当前闭包 {} 对；历史 Derived 仍 {} 条（总关系 {}），重跑 derive=0",
        o.new_derived_count,
        o.final_direct_count,
        o.current_closure_count,
        o.final_derived_count,
        o.final_depends_total
    );
    println!(
        "   有效性/确定性：旧快照事实被 invalidated_by 取代（有效事实 {} 条；标签事实 v{} 保留身份）；历史 Derived ≠ 当前有效；失败事务零残留；双 Store 确定性一致（Revision {}，可达成员 {}，实体 {}）",
        o.effective_fact_count,
        o.updated_fact_version,
        o.final_revision.as_u64(),
        o.scope_reachable,
        o.entity_count
    );
    println!(
        "   断言：{} 项（双 Store 场景各 {} 项 + 确定性对照 {} 项）",
        checks_a + checks_b + det_checks,
        checks_a,
        det_checks
    );
    println!("poc_analysis: all assertions passed");
    Ok(())
}

fn execute(store: &mut Store) -> Result<RunOutcome, MerosError> {
    register_analysis(store)?;
    let rule = transitive_rule();
    check_eq!(store.schemas().count(), 6);
    check_eq!(store.revision().as_u64(), 9);
    check_eq!(
        store.schema(DEPENDS_ON).and_then(|schema| schema.algebra()),
        Some(&rule)
    );
    check!(
        store
            .schema(IMPLEMENTS)
            .and_then(|schema| schema.algebra())
            .is_none()
    );

    // -- 1. 程序实体与确定性仓库关系 ----------------------------------------
    let mut module_ids = BTreeMap::new();
    for fact in MODULE_FACTS {
        let id = store.insert(
            ProgramEntity {
                kind: EntityKind::Module,
                name: fact.name,
                location: fact.location,
            },
            Provenance::Declared,
        )?;
        module_ids.insert(fact.name, id);
    }
    let spec_ids = insert_entity_table(store, EntityKind::Spec, SPEC_FACTS)?;
    let test_ids = insert_entity_table(store, EntityKind::Test, TEST_FACTS)?;
    let check_ids = insert_entity_table(store, EntityKind::Check, CHECK_FACTS)?;
    let example_ids = insert_entity_table(store, EntityKind::Example, EXAMPLE_FACTS)?;
    let module_names: BTreeMap<ObjectId, &'static str> =
        module_ids.iter().map(|(&name, &id)| (id, name)).collect();

    check_eq!(module_ids.len(), 12);
    check_eq!(spec_ids.len(), 7);
    check_eq!(test_ids.len(), 10);
    check_eq!(check_ids.len(), 11);
    check_eq!(example_ids.len(), 2);
    check_eq!(store.objects_of_type(ENTITY).count(), 42);
    let store_entity = store.get::<ProgramEntity>(entity_id(&module_ids, "store"))?;
    check_eq!(store_entity.kind, EntityKind::Module);
    check_eq!(store_entity.name, "store");
    check_eq!(store_entity.location, "crates/meros-core/src/store.rs");

    // 模块直接依赖边：Provenance::Declared 表示分析模型中的声明边，
    // 与 derive() 产生的 Derived 闭包产品区分。
    let mut direct_edges: BTreeMap<(&'static str, &'static str), ObjectId> = BTreeMap::new();
    for fact in MODULE_FACTS {
        let dependent = entity_id(&module_ids, fact.name);
        for &dependency in fact.imports {
            let dependency_id = entity_id(&module_ids, dependency);
            let relation_id = store
                .insert_relation(
                    DEPENDS_ON,
                    &[("dependent", dependent), ("dependency", dependency_id)],
                    Provenance::Declared,
                )?
                .object_id();
            let previous = direct_edges.insert((fact.name, dependency), relation_id);
            check!(previous.is_none(), "fixture direct edge repeated");
        }
    }
    check_eq!(direct_edges.len(), 42);

    for &(spec, modules) in IMPLEMENTS_FACTS {
        let spec_id = entity_id(&spec_ids, spec);
        for &module in modules {
            let module_id = entity_id(&module_ids, module);
            store.insert_relation(
                IMPLEMENTS,
                &[("spec", spec_id), ("module", module_id)],
                Provenance::Observed,
            )?;
        }
    }
    for &(spec, tests) in VALIDATED_BY_FACTS {
        let spec_id = entity_id(&spec_ids, spec);
        for &test in tests {
            let test_id = entity_id(&test_ids, test);
            store.insert_relation(
                VALIDATED_BY,
                &[("spec", spec_id), ("test", test_id)],
                Provenance::Observed,
            )?;
        }
    }
    // registry.toml: test-core = `cargo test -p meros-core`（调用全部 tests/*
    // 目标）；scaling-bench 显式 `--test scaling`；example-poc/example-tour
    // 显式运行对应示例。
    let test_core = entity_id(&check_ids, "test-core");
    for &test_id in test_ids.values() {
        store.insert_relation(
            CHECKED_BY,
            &[("target", test_id), ("check", test_core)],
            Provenance::Observed,
        )?;
    }
    let scaling_bench = entity_id(&check_ids, "scaling-bench");
    store.insert_relation(
        CHECKED_BY,
        &[
            ("target", entity_id(&test_ids, "scaling")),
            ("check", scaling_bench),
        ],
        Provenance::Observed,
    )?;
    let example_poc = entity_id(&check_ids, "example-poc");
    store.insert_relation(
        CHECKED_BY,
        &[
            ("target", entity_id(&example_ids, "poc")),
            ("check", example_poc),
        ],
        Provenance::Observed,
    )?;
    let example_tour = entity_id(&check_ids, "example-tour");
    store.insert_relation(
        CHECKED_BY,
        &[
            ("target", entity_id(&example_ids, "tour")),
            ("check", example_tour),
        ],
        Provenance::Observed,
    )?;
    for &(example, modules) in USES_API_FACTS {
        let example_id = entity_id(&example_ids, example);
        for &module in modules {
            let module_id = entity_id(&module_ids, module);
            store.insert_relation(
                USES_API,
                &[("example", example_id), ("module", module_id)],
                Provenance::Observed,
            )?;
        }
    }

    check_eq!(store.relations_of(IMPLEMENTS)?.count(), 19);
    check_eq!(store.relations_of(VALIDATED_BY)?.count(), 20);
    check_eq!(store.relations_of(CHECKED_BY)?.count(), 13);
    check_eq!(store.relations_of(USES_API)?.count(), 12);
    check_eq!(store.relations_of(INVALIDATED_BY)?.count(), 0);
    check_eq!(store.relations_of(DEPENDS_ON)?.count(), 42);

    // -- 2. 带来源的语义事实与 Scope 组织 ------------------------------------
    let fact_zero_deps = store.insert(
        SemanticFact {
            statement: FACT_ZERO_DEPS,
            version: 1,
        },
        Provenance::Observed,
    )?;
    let fact_spec_count = store.insert(
        SemanticFact {
            statement: FACT_SPEC_COUNT,
            version: 1,
        },
        Provenance::Observed,
    )?;
    let fact_snapshot_s0 = store.insert(
        SemanticFact {
            statement: FACT_SNAPSHOT_S0,
            version: 1,
        },
        Provenance::Observed,
    )?;
    let fact_label = store.insert(
        SemanticFact {
            statement: FACT_LABEL_V1,
            version: 1,
        },
        Provenance::Observed,
    )?;
    check_eq!(store.objects_of_type(FACT).count(), 4);
    check_eq!(
        store.get::<SemanticFact>(fact_zero_deps)?.statement,
        FACT_ZERO_DEPS
    );
    check_eq!(
        store.get::<SemanticFact>(fact_spec_count)?.statement,
        FACT_SPEC_COUNT
    );

    let scope_src = store
        .create_scope(module_ids.values().copied(), Provenance::Declared)?
        .object_id();
    let scope_specs = store
        .create_scope(spec_ids.values().copied(), Provenance::Declared)?
        .object_id();
    let scope_tests = store
        .create_scope(test_ids.values().copied(), Provenance::Declared)?
        .object_id();
    let scope_checks = store
        .create_scope(check_ids.values().copied(), Provenance::Declared)?
        .object_id();
    let scope_examples = store
        .create_scope(example_ids.values().copied(), Provenance::Declared)?
        .object_id();
    let scope_facts = store
        .create_scope(
            [
                fact_zero_deps,
                fact_spec_count,
                fact_snapshot_s0,
                fact_label,
            ],
            Provenance::Declared,
        )?
        .object_id();
    let scope_root = store
        .create_scope(
            [
                scope_src,
                scope_specs,
                scope_tests,
                scope_checks,
                scope_examples,
                scope_facts,
            ],
            Provenance::Declared,
        )?
        .object_id();

    check_eq!(store.reachable(scope_root)?.len(), 52);
    check_eq!(store.view(scope_src)?.len(), 12);
    let overlap = store
        .view(scope_src)?
        .intersection(&store.view(scope_specs)?);
    check_eq!(overlap.len(), 0);
    let combined = store.view(scope_examples)?.union(&store.view(scope_specs)?);
    check_eq!(combined.len(), 9);
    let example_members: Vec<ObjectId> = store
        .view(scope_examples)?
        .filter(|id| {
            store
                .get::<ProgramEntity>(id)
                .map(|entity| entity.kind == EntityKind::Example)
                .unwrap_or(false)
        })
        .iter()
        .collect();
    check_eq!(example_members.len(), 2);
    let spec_list: Vec<ObjectId> = store.view(scope_specs)?.iter().collect();
    let joined: BTreeSet<(ObjectId, ObjectId)> = spec_list
        .into_iter()
        .role_join(&*store, VALIDATED_BY, "spec", "test")?
        .collect();
    check_eq!(joined.len(), 20);

    // Schema 目标约束拒绝类型不符的事实：SemanticFact 绑到 ProgramEntity 角色。
    let rev_before_bad = store.revision();
    let depends_before_bad = store.relations_of(DEPENDS_ON)?.count();
    let bad = store.insert_relation(
        DEPENDS_ON,
        &[
            ("dependent", fact_zero_deps),
            ("dependency", entity_id(&module_ids, "store")),
        ],
        Provenance::Declared,
    );
    match bad {
        Err(MerosError::TypeMismatch { object, role, .. }) => {
            check_eq!(object, fact_zero_deps);
            check_eq!(role.as_deref(), Some("dependent"));
        }
        _ => check!(false, "expected TypeMismatch for fact bound as module"),
    }
    check_eq!(store.revision(), rev_before_bad);
    check_eq!(store.relations_of(DEPENDS_ON)?.count(), depends_before_bad);

    // -- 3. 显式 Transitive 注记 + derive()：传递依赖闭包与谱系 --------------
    let rev_before_derive = store.revision();
    let initial_added = store.derive()?;
    let rev_after_initial = store.revision();
    check_eq!(initial_added, 34);
    check_eq!(rev_after_initial.as_u64(), rev_before_derive.as_u64() + 1);
    // 未注记 Schema 不推导：映射关系数量保持不变。
    check_eq!(store.relations_of(IMPLEMENTS)?.count(), 19);
    check_eq!(store.relations_of(VALIDATED_BY)?.count(), 20);
    check_eq!(store.relations_of(CHECKED_BY)?.count(), 13);
    check_eq!(store.relations_of(USES_API)?.count(), 12);

    let baseline_edges = baseline_edges();
    let baseline_base_pairs = edge_pairs(&baseline_edges);
    let baseline_closure = closure_pairs(&baseline_edges);
    check_eq!(baseline_base_pairs.len(), 42);
    check_eq!(baseline_closure.len(), 76);
    let declared_initial = declared_pair_set(store, &module_names)?;
    check_eq!(declared_initial, baseline_base_pairs);

    let initial_derived = derived_records(store, &module_names)?;
    check_eq!(initial_derived.len(), 34);
    check_eq!(store.relations_of(DEPENDS_ON)?.count(), 76);
    let initial_pairs: BTreeSet<(&'static str, &'static str)> = initial_derived
        .iter()
        .map(|record| (record.from, record.to))
        .collect();
    let expected_initial_pairs: BTreeSet<(&'static str, &'static str)> = baseline_closure
        .difference(&baseline_base_pairs)
        .copied()
        .collect();
    check_eq!(initial_pairs, expected_initial_pairs);

    for record in &initial_derived {
        check!(
            record.provenance == Provenance::Derived
                && record.rule == rule
                && record.inputs.len() == 2
                && record.produced_at == rev_after_initial
                && lineage_composes(store, record.product)?,
            "initial derived {}->{} must be Derived with Transitive rule, 2 composing inputs, produced_at={}",
            record.from,
            record.to,
            rev_after_initial.as_u64()
        );
    }

    let old_edge_id = match direct_edges.get(&("store", "index")) {
        Some(&id) => id,
        None => return Err(MerosError::NotFound(entity_id(&module_ids, "store"))),
    };
    // 选取一条依赖被撤销基础边的历史 Derived 产品（谱系输入含 store→index）。
    let historical_record = match initial_derived
        .iter()
        .find(|record| record.inputs.contains(&old_edge_id))
    {
        Some(record) => record.clone(),
        None => return Err(MerosError::NotFound(old_edge_id)),
    };
    check!(historical_record.inputs.contains(&old_edge_id));

    // -- 4. update_payload：事实版本替换，身份与外部引用保持 -----------------
    let rev_before_update = store.revision();
    store.update_payload(
        fact_label,
        SemanticFact {
            statement: FACT_LABEL_V2,
            version: 2,
        },
        Provenance::Observed,
    )?;
    let rev_after_update = store.revision();
    check_eq!(rev_after_update.as_u64(), rev_before_update.as_u64() + 1);
    let updated_fact_version = store.get::<SemanticFact>(fact_label)?.version;
    let updated_statement = store.get::<SemanticFact>(fact_label)?.statement;
    check_eq!(updated_fact_version, 2);
    check_eq!(updated_statement, FACT_LABEL_V2);
    check_eq!(store.provenance_of(fact_label), Some(Provenance::Observed));
    check_eq!(store.type_key(fact_label), Some(FACT));
    check!(store.contains_member(scope_facts, fact_label)?);

    // 快照借用观察重组前状态：不推进 Revision，借出期间不可变更。
    {
        let snapshot = store.snapshot();
        check_eq!(snapshot.revision(), store.revision());
        check_eq!(
            declared_pair_set(&snapshot, &module_names)?,
            baseline_base_pairs
        );
        check_eq!(derived_records(&snapshot, &module_names)?.len(), 34);
        check_eq!(snapshot.reachable(scope_root)?.len(), 52);
    }

    // -- 5. 事务内依赖重组：撤销一条边、增加新边、重新 derive ----------------
    let module_id = entity_id(&module_ids, "id");
    let module_error = entity_id(&module_ids, "error");
    let module_store = entity_id(&module_ids, "store");
    let module_index = entity_id(&module_ids, "index");
    let rev_before_reorg = store.revision();
    let (new_edge_id, change_id, new_fact_id, scope_changes) = store.transaction(
        |t| -> Result<(ObjectId, ObjectId, ObjectId, ObjectId), MerosError> {
            // 依赖边不可变：变更 = 同一事务内删除旧实例并建立新实例。
            t.remove(old_edge_id)?;
            let new_edge = t
                .insert_relation(
                    DEPENDS_ON,
                    &[("dependent", module_id), ("dependency", module_error)],
                    Provenance::Declared,
                )?
                .object_id();
            let change = t.insert(
                ProgramEntity {
                    kind: EntityKind::Change,
                    name: "analysis-reorg-1",
                    location: "scenario: dependency reorganization (analysis graph)",
                },
                Provenance::Declared,
            )?;
            let new_fact = t.insert(
                SemanticFact {
                    statement: FACT_SNAPSHOT_S1,
                    version: 2,
                },
                Provenance::Declared,
            )?;
            t.insert_relation(
                INVALIDATED_BY,
                &[("fact", fact_snapshot_s0), ("change", change)],
                Provenance::Declared,
            )?;
            let scope_changes = t.create_scope([change], Provenance::Declared)?.object_id();
            t.add_member(scope_facts, new_fact)?;
            t.add_member(scope_root, scope_changes)?;

            // 事务内 derive 看见 RYOW 状态；提交前 Revision 不变。
            let added = t.derive()?;
            check_eq!(added, 4);
            check_eq!(t.revision(), rev_before_reorg);
            check_eq!(declared_pair_set(t, &module_names)?.len(), 42);
            check_eq!(derived_records(t, &module_names)?.len(), 38);
            check!(t.exists(new_edge));
            Ok((new_edge, change, new_fact, scope_changes))
        },
    )?;
    let rev_after_reorg = store.revision();
    check_eq!(rev_after_reorg.as_u64(), rev_before_reorg.as_u64() + 1);
    check!(!store.exists(old_edge_id));
    check!(store.exists(new_edge_id));
    check_eq!(store.provenance_of(new_edge_id), Some(Provenance::Declared));
    check!(store.exists(change_id));
    check!(store.exists(new_fact_id));
    check!(store.exists(scope_changes));
    check_eq!(store.objects_of_type(ENTITY).count(), 43);
    check_eq!(store.objects_of_type(FACT).count(), 5);
    check_eq!(store.reachable(scope_root)?.len(), 55);
    check_eq!(store.relations_of(DEPENDS_ON)?.count(), 80);
    check_eq!(store.relations_of(INVALIDATED_BY)?.count(), 1);

    // -- 6. 历史 Derived 与当前有效判断分离 ----------------------------------
    let reorg_edges = reorg_edges();
    let reorg_base_pairs = edge_pairs(&reorg_edges);
    let declared_after = declared_pair_set(store, &module_names)?;
    check_eq!(declared_after, reorg_base_pairs);
    check_eq!(declared_after.len(), 42);
    let current_closure = closure_pairs(&reorg_edges);
    check_eq!(current_closure.len(), 72);
    check_eq!(closure_from_direct_pairs(&declared_after), current_closure);
    check!(!declared_after.contains(&("store", "index")));
    check!(!current_closure.contains(&("store", "index")));

    // 历史 Derived 产品仍在，即便其谱系输入（旧基础边）已删除。
    check!(store.exists(historical_record.product));
    check_eq!(
        store.provenance_of(historical_record.product),
        Some(Provenance::Derived)
    );
    let historical_lineage = match store.lineage_of(historical_record.product) {
        Some(lineage) => lineage,
        None => return Err(MerosError::NotFound(historical_record.product)),
    };
    check!(historical_lineage.inputs().contains(&old_edge_id));
    check_eq!(historical_lineage.rule(), &rule);
    check_eq!(historical_lineage.produced_at(), rev_after_initial);

    // 历史 Derived 甚至可在无 Declared 基础边时经旧闭包重新复合出同内容产品：
    // find_equivalent 命中 Derived 产品，但当前 Declared 边与当前闭包均不含它。
    let equivalent = store.find_equivalent(
        DEPENDS_ON,
        &[("dependent", module_store), ("dependency", module_index)],
    )?;
    let equivalent_id = match equivalent {
        Some(id) => id,
        None => return Err(MerosError::NotFound(module_store)),
    };
    check!(equivalent_id != old_edge_id);
    check_eq!(
        store.provenance_of(equivalent_id),
        Some(Provenance::Derived)
    );

    let final_derived = derived_records(store, &module_names)?;
    check_eq!(final_derived.len(), 38);
    let final_pairs: BTreeSet<(&'static str, &'static str)> = final_derived
        .iter()
        .map(|record| (record.from, record.to))
        .collect();
    let newly_added: BTreeSet<(&'static str, &'static str)> =
        final_pairs.difference(&initial_pairs).copied().collect();
    let expected_new: BTreeSet<(&'static str, &'static str)> = [
        ("error", "error"),
        ("id", "id"),
        ("index", "error"),
        ("store", "index"),
    ]
    .into_iter()
    .collect();
    check_eq!(newly_added, expected_new);
    // derivation→index 是历史 Derived 产品，但当前 Declared 闭包已不可达 index。
    check!(final_pairs.contains(&("derivation", "index")));
    check!(!current_closure.contains(&("derivation", "index")));

    for record in &final_derived {
        let produced_at_ok =
            record.produced_at == rev_after_initial || record.produced_at == rev_after_reorg;
        check!(
            record.provenance == Provenance::Derived
                && record.rule == rule
                && record.inputs.len() == 2
                && produced_at_ok,
            "final derived {}->{} must retain Derived provenance, rule, 2 inputs and valid produced_at",
            record.from,
            record.to
        );
        if newly_added.contains(&(record.from, record.to)) {
            check_eq!(record.produced_at, rev_after_reorg);
            check!(
                lineage_composes(store, record.product)?,
                "newly derived {}->{} lineage must compose",
                record.from,
                record.to
            );
        }
    }

    // 当前有效语义事实由调用方规则判定：Declared/Observed 事实且未被
    // analysis.invalidated_by 的 fact 角色指向；Core 无内建有效性语义。
    let effective = current_effective_facts(store)?;
    check_eq!(effective.len(), 4);
    check!(!effective.contains(&fact_snapshot_s0));
    check!(effective.contains(&new_fact_id));
    check!(effective.contains(&fact_label));
    check_eq!(
        store.get::<SemanticFact>(fact_snapshot_s0)?.statement,
        FACT_SNAPSHOT_S0
    );
    check_eq!(
        store.provenance_of(fact_snapshot_s0),
        Some(Provenance::Observed)
    );
    check_eq!(store.get::<SemanticFact>(new_fact_id)?.version, 2);
    check_eq!(
        store.get::<SemanticFact>(new_fact_id)?.statement,
        FACT_SNAPSHOT_S1
    );
    check_eq!(
        store
            .involving_role(INVALIDATED_BY, "fact", fact_snapshot_s0)?
            .count(),
        1
    );

    // 已闭合状态重跑 derive：返回 0、Revision 不变（单调闭包无撤回/TMS）。
    let rev_before_rederive = store.revision();
    check_eq!(store.derive()?, 0);
    let rev_after_rederive = store.revision();
    check_eq!(rev_after_rederive, rev_before_rederive);
    check_eq!(store.relations_of(DEPENDS_ON)?.count(), 80);
    check_eq!(
        derived_records(store, &module_names)?.len(),
        final_derived.len()
    );

    {
        let snapshot = store.snapshot();
        check_eq!(snapshot.revision(), store.revision());
        check_eq!(
            declared_pair_set(&snapshot, &module_names)?,
            reorg_base_pairs
        );
        check_eq!(derived_records(&snapshot, &module_names)?.len(), 38);
        check_eq!(snapshot.reachable(scope_root)?.len(), 55);
        check_eq!(current_effective_facts(&snapshot)?.len(), 4);
    }

    // -- 7. 失败事务回滚零残留（含 derive 产品与谱系） -----------------------
    let rev_before_failed = store.revision();
    let records_before_failed = derived_records(store, &module_names)?;
    let depends_before_failed = store.relations_of(DEPENDS_ON)?.count();
    let entities_before_failed = store.objects_of_type(ENTITY).count();
    let facts_before_failed = store.objects_of_type(FACT).count();
    let ghost = ObjectId::from_raw(9_000_000)
        .ok_or(MerosError::NotFound(entity_id(&module_ids, "store")))?;
    let failed = store.transaction(|t| -> Result<(), MerosError> {
        let probe = t.insert(
            ProgramEntity {
                kind: EntityKind::Module,
                name: "rollback_probe",
                location: "scenario: rolled-back probe",
            },
            Provenance::Declared,
        )?;
        t.insert_relation(
            DEPENDS_ON,
            &[("dependent", module_index), ("dependency", probe)],
            Provenance::Declared,
        )?;
        t.insert_relation(
            DEPENDS_ON,
            &[("dependent", probe), ("dependency", module_error)],
            Provenance::Declared,
        )?;
        let added = t.derive()?;
        check!(
            added > 0,
            "rollback probe must derive at least one product before failing"
        );
        // 引用不存在的对象：整笔事务失败并自动回滚之前的写入与 derive。
        t.insert_relation(
            DEPENDS_ON,
            &[("dependent", module_id), ("dependency", ghost)],
            Provenance::Declared,
        )?;
        Ok(())
    });
    check!(matches!(failed, Err(MerosError::NotFound(id)) if id == ghost));
    let rev_after_failed = store.revision();
    check_eq!(rev_after_failed, rev_before_failed);
    check_eq!(
        store.relations_of(DEPENDS_ON)?.count(),
        depends_before_failed
    );
    check_eq!(
        store.objects_of_type(ENTITY).count(),
        entities_before_failed
    );
    check_eq!(store.objects_of_type(FACT).count(), facts_before_failed);
    check_eq!(
        derived_records(store, &module_names)?,
        records_before_failed
    );

    let outcome = RunOutcome {
        initial_direct_count: direct_edges.len(),
        initial_closure_count: baseline_closure.len(),
        initial_derived_count: initial_derived.len(),
        initial_depends_total: initial_derived.len() + direct_edges.len(),
        final_direct_count: declared_after.len(),
        final_derived_count: final_derived.len(),
        final_depends_total: depends_before_failed,
        current_closure_count: current_closure.len(),
        new_derived_count: newly_added.len(),
        effective_fact_count: effective.len(),
        updated_fact_version,
        sample_from: historical_record.from,
        sample_to: historical_record.to,
        sample_inputs: historical_record.inputs.len(),
        sample_produced_at: historical_record.produced_at,
        final_revision: store.revision(),
        revision_trace: vec![
            rev_after_initial.as_u64(),
            rev_after_update.as_u64(),
            rev_after_reorg.as_u64(),
            rev_after_rederive.as_u64(),
            rev_after_failed.as_u64(),
        ],
        derived_records: derived_records(store, &module_names)?,
        entity_count: entities_before_failed,
        scope_reachable: store.reachable(scope_root)?.len(),
    };
    Ok(outcome)
}

fn transitive_rule() -> AlgebraicAnnotation {
    AlgebraicAnnotation::Transitive {
        r_from: "dependent".into(),
        r_to: "dependency".into(),
    }
}

fn register_analysis(store: &mut Store) -> Result<(), MerosError> {
    store.register_type::<ProgramEntity>(ENTITY)?;
    store.register_type::<SemanticFact>(FACT)?;

    store.register_schema(
        DEPENDS_ON,
        [
            (
                "dependent",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "dependency",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    // 仅对该 Schema 显式注记 Transitive；其他 analysis.* Schema 不注记、不推导。
    store.declare_algebra(DEPENDS_ON, transitive_rule())?;

    store.register_schema(
        IMPLEMENTS,
        [
            (
                "spec",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "module",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        VALIDATED_BY,
        [
            (
                "spec",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "test",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        CHECKED_BY,
        [
            (
                "target",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "check",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        USES_API,
        [
            (
                "example",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "module",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        INVALIDATED_BY,
        [
            (
                "fact",
                RoleTarget::Data(FACT.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "change",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    Ok(())
}

fn insert_entity_table(
    store: &mut Store,
    kind: EntityKind,
    entries: &[(&'static str, &'static str)],
) -> Result<BTreeMap<&'static str, ObjectId>, MerosError> {
    let mut ids = BTreeMap::new();
    for &(name, location) in entries {
        let id = store.insert(
            ProgramEntity {
                kind,
                name,
                location,
            },
            Provenance::Declared,
        )?;
        ids.insert(name, id);
    }
    Ok(ids)
}

fn entity_id(ids: &BTreeMap<&'static str, ObjectId>, name: &'static str) -> ObjectId {
    *ids.get(name).expect("fixture entity must be inserted")
}

fn baseline_edges() -> BTreeMap<&'static str, BTreeSet<&'static str>> {
    MODULE_FACTS
        .iter()
        .map(|fact| (fact.name, fact.imports.iter().copied().collect()))
        .collect()
}

fn reorg_edges() -> BTreeMap<&'static str, BTreeSet<&'static str>> {
    let mut edges = baseline_edges();
    let store_deps = edges.get_mut("store").expect("store module must exist");
    assert!(
        store_deps.remove("index"),
        "baseline store -> index edge must exist"
    );
    edges
        .get_mut("id")
        .expect("id module must exist")
        .insert("error");
    edges
}

fn edge_pairs(
    edges: &BTreeMap<&'static str, BTreeSet<&'static str>>,
) -> BTreeSet<(&'static str, &'static str)> {
    let mut pairs = BTreeSet::new();
    for (&from, dependencies) in edges {
        for &to in dependencies {
            pairs.insert((from, to));
        }
    }
    pairs
}

fn closure_pairs(
    edges: &BTreeMap<&'static str, BTreeSet<&'static str>>,
) -> BTreeSet<(&'static str, &'static str)> {
    let mut closure = BTreeSet::new();
    for &start in edges.keys() {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<&'static str> = edges
            .get(start)
            .into_iter()
            .flat_map(|dependencies| dependencies.iter().copied())
            .collect();
        while let Some(current) = stack.pop() {
            if !seen.insert(current) {
                continue;
            }
            if let Some(next) = edges.get(current) {
                stack.extend(next.iter().copied());
            }
        }
        for target in seen {
            closure.insert((start, target));
        }
    }
    closure
}

fn closure_from_direct_pairs(
    direct: &BTreeSet<(&'static str, &'static str)>,
) -> BTreeSet<(&'static str, &'static str)> {
    let mut edges: BTreeMap<&'static str, BTreeSet<&'static str>> = BTreeMap::new();
    for &(from, to) in direct {
        edges.entry(from).or_default().insert(to);
    }
    closure_pairs(&edges)
}

fn relation_endpoint(
    store: &Store,
    relation: ObjectId,
    role: &str,
) -> Result<ObjectId, MerosError> {
    for (name, object) in store.bindings_of(relation)? {
        if name == role {
            return Ok(object);
        }
    }
    Err(MerosError::NotFound(relation))
}

fn relation_endpoints(
    store: &Store,
    relation: ObjectId,
) -> Result<(ObjectId, ObjectId), MerosError> {
    let from = relation_endpoint(store, relation, "dependent")?;
    let to = relation_endpoint(store, relation, "dependency")?;
    Ok((from, to))
}

fn module_name(
    names: &BTreeMap<ObjectId, &'static str>,
    id: ObjectId,
) -> Result<&'static str, MerosError> {
    names.get(&id).copied().ok_or(MerosError::NotFound(id))
}

fn declared_pair_set(
    store: &Store,
    module_names: &BTreeMap<ObjectId, &'static str>,
) -> Result<BTreeSet<(&'static str, &'static str)>, MerosError> {
    let mut pairs = BTreeSet::new();
    for id in store.relations_of(DEPENDS_ON)? {
        if store.provenance_of(id) != Some(Provenance::Declared) {
            continue;
        }
        let (from, to) = relation_endpoints(store, id)?;
        pairs.insert((
            module_name(module_names, from)?,
            module_name(module_names, to)?,
        ));
    }
    Ok(pairs)
}

fn derived_records(
    store: &Store,
    module_names: &BTreeMap<ObjectId, &'static str>,
) -> Result<Vec<DerivedRecord>, MerosError> {
    let mut products: Vec<ObjectId> = store
        .relations_of(DEPENDS_ON)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect();
    products.sort();
    let mut records = Vec::with_capacity(products.len());
    for product in products {
        let (from, to) = relation_endpoints(store, product)?;
        let provenance = match store.provenance_of(product) {
            Some(provenance) => provenance,
            None => return Err(MerosError::NotFound(product)),
        };
        let lineage = match store.lineage_of(product) {
            Some(lineage) => lineage,
            None => return Err(MerosError::NotFound(product)),
        };
        records.push(DerivedRecord {
            product,
            from: module_name(module_names, from)?,
            to: module_name(module_names, to)?,
            provenance,
            rule: lineage.rule().clone(),
            inputs: lineage.inputs().clone(),
            produced_at: lineage.produced_at(),
        });
    }
    Ok(records)
}

/// 顺序无关地验证 Transitive 谱系：两条输入实例经同一中间模块复合出产品端点。
fn lineage_composes(store: &Store, product: ObjectId) -> Result<bool, MerosError> {
    let lineage = match store.lineage_of(product) {
        Some(lineage) => lineage,
        None => return Ok(false),
    };
    if lineage.inputs().len() != 2 {
        return Ok(false);
    }
    let mut inputs = lineage.inputs().iter().copied();
    let first = match inputs.next() {
        Some(id) => id,
        None => return Ok(false),
    };
    let second = match inputs.next() {
        Some(id) => id,
        None => return Ok(false),
    };
    let (a1, b1) = relation_endpoints(store, first)?;
    let (a2, b2) = relation_endpoints(store, second)?;
    let (from, to) = relation_endpoints(store, product)?;
    Ok((b1 == a2 && a1 == from && b2 == to) || (b2 == a1 && a2 == from && b1 == to))
}

/// 调用方当前有效性规则：Declared/Observed 的 SemanticFact 中，未被任何
/// `analysis.invalidated_by` 关系的 `fact` 角色指向者。不是 Core 内建语义。
fn current_effective_facts(store: &Store) -> Result<BTreeSet<ObjectId>, MerosError> {
    let mut invalidated = BTreeSet::new();
    for relation in store.relations_of(INVALIDATED_BY)? {
        invalidated.insert(relation_endpoint(store, relation, "fact")?);
    }
    let mut effective = BTreeSet::new();
    for id in store.objects_of_type(FACT) {
        let provenance = store.provenance_of(id);
        if matches!(
            provenance,
            Some(Provenance::Declared) | Some(Provenance::Observed)
        ) && !invalidated.contains(&id)
        {
            effective.insert(id);
        }
    }
    Ok(effective)
}
