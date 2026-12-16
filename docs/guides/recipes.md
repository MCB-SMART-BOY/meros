# 配方集：同一个 Store 上的六个真实模式

> **Status**: Current — 组合模式与配方；当前冻结范围与方向见 [Meros Roadmap](../roadmap.md)。

> **导读**：Core 只提供原语，不提供引擎——「怎么用」的知识活在组合模式里。这份文档把 [`crates/meros-core/examples/poc.rs`](../../crates/meros-core/examples/poc.rs) 的六个领域场景改写成六篇配方：每篇先讲它回答的真实问题，再给建模选择与关键查询，最后标注它印证了哪条设计前提。运行 `cargo run -p meros-core --example poc` 可复现全部断言；六个场景共享同一个 Store 与同一套身份空间，没有任何场景需要修改 Core（AC-10：核心零领域知识）。变量名沿用 `poc.rs`，代码块为节选示意——完整可编译程序以该文件为准。教程用「校园事务」领域把十节原语走了一遍（见 [Getting Started](getting-started.md)）；这份配方集换到六个更贴近真实系统的场景，展示同一套原语在嵌套结构、多元关系与证据图上的表达力。

```text
poc 1-3/6: 10 objects in and below the workspace scope, all queries consistent
poc 4/6 workflow: release has 4 transitive prerequisites, 2 steps ready
poc 5/6 agent contexts: 1 document shared between two agents
poc 6/6 knowledge: 2 claims supported by one source, contradictions stored unresolved
poc: all six Phase 7 scenarios consistent
```

## 配方 1：嵌套且相交的异构集合——「哪些东西共享？」

**真实问题**：两个团队各自包含实验、数据集与设备；同一个 GPU 对象同时属于两队。怎么不复制数据地发现共享？整个工作区递归包含什么？

**建模选择**：Scope 成员可以混装任意种类的对象（包括 Relation 实例和其他 Scope）；聚合不复制——两队引用的是同一个 `ObjectId`。

```rust
let team_a = store.create_scope([exp_a, corpus, gpu], Provenance::Declared)?.object_id();
let team_b = store.create_scope([exp_b, gpu], Provenance::Declared)?.object_id();
let overlap = store.view(team_a)?.intersection(&store.view(team_b)?);  // → [gpu]

let workspace = store.create_scope([team_a, team_b, req_a, req_b, constraint], Provenance::Declared)?;
assert_eq!(store.reachable(workspace.object_id())?.len(), 9);  // workspace 之下全部对象
```

**关键模式**：交集视图是只读计算，不落库；`reachable` 沿成员边做包含闭包（绝不进入 Relation 绑定——包含与关联正交）。**印证前提**：统一身份空间（1）、集合代数默认只读（7）。

## 配方 2：n 元资源需求——「一个消费者要多种资源怎么表达？」

**真实问题**：实验 `exp-b` 同时需要 CPU 和 GPU。二元边表要拆成两条记录再想办法关联；Meros 的关系天然多元。

**建模选择**：Schema 用基数表达结构约束——`consumer` 恰好一个、`resource` 至少一个（`OneOrMore`），写入时校验。

```rust
store.register_schema("poc.requires", [
    ("consumer", RoleTarget::Data("poc.experiment".into()), Multiplicity::ExactlyOne),
    ("resource", RoleTarget::Data("poc.device".into()), Multiplicity::OneOrMore),
])?;
let req_b = store.insert_relation("poc.requires",
    &[("consumer", exp_b), ("resource", cpu), ("resource", gpu)],
    Provenance::Declared)?.object_id();   // 关系也是对象：句柄退化为 ObjectId 后可被再次绑定

// 按资源反查需求，再投影出消费者：
for demand in store.involving("poc.requires", gpu)? {
    for (role, object) in store.bindings_of(demand)? {
        if role == "consumer" { /* ... */ }
    }
}
```

**关键模式**：`involving` 找参与实例 + `bindings_of` 按角色投影——这是「关系查询 → 结构提取」的基本两连。**印证前提**：Schema 先行（2）、只声明无法推导的信息（3，基数是声明不是推断）。

## 配方 3：引用关系的 Relation——「关于『关联』的声明放哪？」

**真实问题**：你想断言「需求 req_a 与需求 req_b 等价」。这个断言的对象本身是一条关系——普通的一元/二元模型到这里就断了。

**建模选择**：关系是一等对象。`poc.equivalent` 的两个角色都限定 `RoleTarget::AnyRelation`，实例把 `req_a`、`req_b` **作为对象**绑定进去；于是这条断言可以用与普通参与完全相同的查询原语查到。

```rust
store.register_schema("poc.equivalent", [
    ("left",  RoleTarget::AnyRelation, Multiplicity::ExactlyOne),
    ("right", RoleTarget::AnyRelation, Multiplicity::ExactlyOne),
])?;
let constraint = store.insert_relation("poc.equivalent",
    &[("left", req_a), ("right", req_b)], Provenance::Observed)?;

assert_eq!(store.involving("poc.equivalent", req_a)?.collect::<Vec<_>>(), vec![constraint.object_id()]);
```

**关键模式**：元建模不需要新机制——统一身份空间让「关系的关系」只是又一次普通绑定。注意等价**没有**被 Core 自动落实（两个需求实例依然存在、不合并）；`poc.equivalent` 只是一条被声明的断言，是否据此复用由上层决定。**印证前提**：关系即对象（1）、最小声明（3）。

## 配方 4：工作流依赖投影——「没有调度器，怎么算『哪些步骤就绪』？」

**真实问题**：五个步骤构成 DAG；`design` 完成后，哪些步骤的全部直接前置都已完成？多数框架会在这里塞进一个 Workflow Engine——Meros 的答案是：这就是几次原语组合。

**建模选择**：依赖是普通的 `poc.depends_on` 关系实例（`step` / `prerequisite` 两个角色）；Core 里没有 Workflow 类型、没有调度器（Bootstrap §13 明确排除）。

```rust
// 直接前置：角色感知投影，目标对象占据 "step" 角色才命中。
fn direct_prerequisites(store: &Store, step: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
    let mut out = Vec::new();
    for instance in store.involving_role("poc.depends_on", "step", step)? {
        for (role, object) in store.bindings_of(instance)? {
            if role == "prerequisite" { out.push(object); }
        }
    }
    Ok(out)
}

// 传递前置：visited-set 不动点——与 reachable 相同的模式，作用在关系边上。
// 就绪投影：design 完成后，直接前置全部落在 done 集合里的步骤恰好 2 个（api、ui）。
```

**关键模式**：`involving_role` + `bindings_of` 提取 + 调用方不动点遍历。**「就绪」是投影出来的观察结果，不是被触发的执行**——没有任何机制因它而运行。**印证前提**：成员与关联不触发执行（4）、需求驱动抽象（8，Core 拒绝内置引擎）。

## 配方 5：Agent 上下文组织——「共享知识靠复制还是靠身份？」

**真实问题**：两个 Agent 各有上下文；它们共享同一份规格文档。复制文档会产生两份身份、两处真相；Meros 的答案是共享同一个对象。

**建模选择**：`poc.has_context` 的 `context` 角色限定 `RoleTarget::AnyScope`——上下文就是普通 Scope，由普通关系挂到 Agent 上；Core 里没有专用上下文结构。

```rust
let alice_ctx = store.create_scope([spec, api_doc], Provenance::Declared)?.object_id();
let bob_ctx   = store.create_scope([spec, runbook], Provenance::Declared)?.object_id();
store.insert_relation("poc.has_context", &[("agent", alice), ("context", alice_ctx)], Provenance::Declared)?;

// 取某 Agent 的上下文：关系投影 + members 查询，两步。
let shared = store.view(alice_ctx)?.intersection(&store.view(bob_ctx)?);
assert_eq!(shared.iter().collect::<Vec<_>>(), vec![spec]);   // 同一身份，非复制
```

**关键模式**：「Agent 的上下文」= `involving` → `bindings_of` 取 `context` 角色 → `members`。种类约束（`AnyScope`）保证只有集合能挂上去。**印证前提**：统一身份空间与身份共享（1）、Schema 目标约束表达结构合法性（2）。

## 配方 6：知识与证据图——「矛盾的说法怎么处理？」

**真实问题**：一篇论文支持假设 A；一个观察笔记本通过假设 A 引出结论 B；另一条记录 contradicting A。谁对谁错？

**建模选择**：全部如实存储，Core **不裁决**。三个 Schema（`supports` / `contradicts` / `evidence_for`）并存；`evidence_for` 的可选角色 `via`（`AtMostOne` + `AnyRelation`）把证据指向另一条关系实例——又是「关系即对象」。每个实例带显式来源标记：假设是 `Declared`、观察是 `Observed`、结论是 `Derived`（由上层真实推导后写入——手动 `Derived` 没有 Core 记录的谱系，`lineage_of` 返回 `None`）。

```rust
// 假设先立：一条 supports 实例（来源标记 Declared）。
let hypothesis = store.insert_relation("poc.supports",
    &[("source", paper), ("claim", claim_a)],
    Provenance::Declared)?.object_id();

// 观察经可选角色 via 指向这条关系实例——关系即对象。
let observation = store.insert_relation("poc.evidence_for",
    &[("source", notebook), ("claim", claim_b), ("via", hypothesis)],
    Provenance::Observed)?;

// 支持关系与矛盾关系同时存在，互不干扰：
assert_eq!(store.involving("poc.supports", claim_a)?.count(), 1);
assert_eq!(store.involving("poc.contradicts", claim_a)?.count(), 1);
```

**关键模式**：n 元绑定按插入顺序往返；来源标记如实保留、永不混淆。**「实例的存在不代表其命题被验证为真」**——裁决真伪是上层（或人类）的事。**印证前提**：最小声明/Provenance 显式（3）、查询封闭世界不裁决（4）。

## 组合模式速查

六个配方反复使用同一小撮模式，值得单独记住：

| 模式 | 构成 | 出处 |
| --- | --- | --- |
| 关系查询 → 结构提取 | `involving` / `involving_role` + `bindings_of` 按角色过滤 | 配方 2、4、5 |
| 不动点遍历 | visited-set + 队列，作用在关系边或成员边上（`reachable` 是成员边版本） | 配方 1、4 |
| 共享发现 | 两个视图 `intersection`，只读不落库 | 配方 1、5 |
| 元建模 | 角色限定 `AnyRelation` / `RelationOf`，把关系当对象绑定 | 配方 3、6 |
| 就绪/派生投影 | 纯函数组合原语结果，输出是观察不是执行 | 配方 4、6 |
| 角色连接 | 迭代器流 + `role_join`（见 Getting Started §10） | tour.rs |

这些组合全部活在**调用方代码**里。Core 刻意不提供遍历引擎、规则引擎或调度器：一旦内置，行为就可预测性换来了灵活性；Meros 选择把灵活性留给上层（concepts.md 前提 4、8）。
