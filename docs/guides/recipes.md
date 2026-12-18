# 同一个 Store 上的六个配方

从「两组实验共享哪台设备」到「一条结论有哪些相反证据」，六个问题用同一个程序回答。先在仓库根目录运行 [poc.rs](../../crates/meros-core/examples/poc.rs)。它在内存里构造数据并逐步断言结果，无需外部文件。

```sh
cargo run --locked -p meros-core --example poc
```

```text
poc 1-3/6: 10 objects in and below the workspace scope, all queries consistent
poc 4/6 workflow: release has 4 transitive prerequisites, 2 steps ready
poc 5/6 agent contexts: 1 document shared between two agents
poc 6/6 knowledge: 2 claims supported by one source, contradictions stored unresolved
poc: all six Phase 7 scenarios consistent
```

## 配方 1：嵌套且相交的异构集合——「哪些东西共享？」

[实验分组](../../crates/meros-core/examples/poc.rs#L119)把实验 A、语料库和 GPU 放进第一组，实验 B 和同一台 GPU 放进第二组。用两个 `ScopeView` 求交，结果只有 GPU。若分别插入两份同名设备，就没有共同成员。

顶层工作区包含两组实验以及关系实例。`reachable` 递归沿成员关系访问，每个身份只计一次。示例找到 9 个成员，输出中的 10 包含工作区自身。

## 配方 2：n 元资源需求——「一个消费者要多种资源怎么表达？」

[资源需求](../../crates/meros-core/examples/poc.rs#L60)把 `consumer` 约束为一个实验，把 `resource` 约束为至少一台设备。实验 B 同时要 CPU 和 GPU，在一个实例里绑定两个 `resource`。按 GPU 反查能找到两条需求，逐条取出 `consumer` 即可列出竞争者。

若需要单独追踪每台设备的占用时段和使用量，请给分配记录独立身份。基数只能约束参与对象的数量，不能判断设备是否还有空闲时段。

## 配方 3：引用关系的 Relation——「关于『关联』的声明放哪？」

[关系之间的关联](../../crates/meros-core/examples/poc.rs#L78)让 `poc.equivalent` 的 `left` 和 `right` 指向两条需求实例。角色约束为 `AnyRelation`。查询时以第一条需求的 ID 反查，能找到这条带 `Observed` 来源的声明。

此声明不会合并两条需求。若关联只能指向需求，可以进一步用 `RelationOf` 限定 Schema。替换被引用的需求时，要先处理引用它的声明。

## 配方 4：工作流依赖投影——「没有调度器，怎么算『哪些步骤就绪』？」

[工作流](../../crates/meros-core/examples/poc.rs#L172)里，设计完成后可以同时开始 API 和界面开发。两者都做完才能集成，集成后才能发布。将「现在能做什么」与「发布依赖什么」拆成两个查询。

1. **找就绪项。** 遍历还未完成的步骤，取出[直接前置项](../../crates/meros-core/examples/poc.rs#L487)，检查它们是否都在已完成集合中。没有前置项也会通过。这里有两项就绪。
2. **解释依赖。** 从发布开始，把发现的前置项依次放进待访问栈，用已访问集合避免重复展开。[遍历函数](../../crates/meros-core/examples/poc.rs#L501)找到四个前置项。遇环时访问集合可以终止遍历，是否应拒绝该图还须另外判断。

若只更新了一个步骤的完成状态，在此规则下只需重新检查该步骤及其直接后继。反复查询传递依赖时，再比较[按需查询、缓存和物化](../../tools/projection-prototype/README.md)的成本。

## 配方 5：Agent 上下文组织——「共享知识靠复制还是靠身份？」

[上下文示例](../../crates/meros-core/examples/poc.rs#L261)把规范文档写入一次，Alice 与 Bob 的上下文 Scope 都引用它。`poc.has_context` 把各自的 Agent 绑定到上下文。先取出 Scope，再对成员求交，唯一结果是规范文档。

如果两个 Agent 必须看到不同时间的版本，应显式保留各自版本。共享同一 ID 读到的是当前内容。访问控制、发送给模型的文本和预算由应用决定。

## 配方 6：知识与证据图——「矛盾的说法怎么处理？」

[证据图](../../crates/meros-core/examples/poc.rs#L341)中，一份论文支持两条主张，实验笔记又反驳了其中一条。`poc.evidence_for` 通过可选的 `via` 角色引用早先的假说，便于沿证据回查。

分别反查 `poc.supports` 和 `poc.contradicts`，保留两组来源给读者。这里的 `Derived` 是应用写入的结论标记，不能据此推定 Core 执行过推导或验证过结论。

## 组合模式速查

| 最先要回答的问题 | 第一选择 | 进一步阅读 |
| --- | --- | --- |
| 哪些对象共同出现？ | Scope 交集 | [入门第 4 步](getting-started.md) |
| 谁以什么角色参与？ | `involving_role` 与 `bindings_of` | [关系建模](relation-modeling.md) |
| 怎样维护一组会变的链接？ | 比较旧目标和新目标，只增删差异 | [Markdown 证据索引](../../tools/evidence-index/README.md) |
| 怎样重复计算并恢复？ | 先确定真值来源和删除语义，再选择物化与快照 | [操作边界](operating-boundaries.md) · [设计前提](concepts.md) |
