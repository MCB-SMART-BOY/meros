# M-009 Common Mechanism Review（跨领域 PoC 共性机制审查）

> **Status**: Historical — M-009 共性机制审查证据记录；当前范围与方向见 [Meros Roadmap](../roadmap.md)。
> **历史路径与证据注记**：本文保留裁定/验证时点的原始记录；其中 `crates/meros-core/src/*.rs`、`src/*.rs` 等路径属于 M6 前的单 Crate 布局，当前路径映射见 [specs/README.md](../../specs/README.md#historical-source-path-mapping)；测试数量等时点数字以当时记录为准，当前验证摘要见 [docs/engineering/architecture.md](../engineering/architecture.md)。


> **状态**：审查记录（2026-12-14，真实文件接入 + Codec 保存/恢复改造之后）。**结论：证据不足以新增 Core 通用抽象或新 crate；不修改 `specs/` 冻结语义契约，不扩大公共 API。** 本文件只记录实测代码成本、重复模式与与普通 Rust 对照的结论，供后续真实消费者驱动演进。

## 1. 审查口径与测量方法

对象是三个已改为**运行时读取真实仓库文件 + 拥有型载荷 + Codec 保存/新进程恢复**的 PoC：

- [poc_knowledge.rs](../archive/pocs/poc_knowledge.rs)：读取 `specs/*.md` 与 `crates/meros-core/tests/*.rs`，真实文档链接/章节/测试证据；`cites` 直接引用与 `citation_reachable` 传递可达分离；Codec `--save/--load`。
- [poc_collab.rs](../archive/pocs/poc_collab.rs)：解析 `.agents/protocols/examples/*.json`、`xtask/tasks.toml`、`.agents/knowledge/README.md`；人类/Agent 对等协作、历史分配/当前责任、离线恢复；Codec `--save/--load`。
- [poc_analysis.rs](../archive/pocs/poc_analysis.rs)：解析 `crates/meros-core/src/*.rs`、`specs/*.md`、`crates/meros-core/tests/*.rs`、`xtask/tasks.toml`、`crates/meros-core/Cargo.toml`、`examples/*.rs`；依赖闭包、显式有效性、双 Store 确定性；Codec `--save/--load`。
- 对照：[plain_baseline.rs](../archive/pocs/plain_baseline.rs)（普通 std Rust，409 行，读取同类真实文件，仅做等价当前状态计算）。

测量方式（可重复的静态/运行检查，不使用主观估算）：

- 行数：`wc -l` 总行；分类按各文件显式节标记/函数边界统计，含该区间注释与空行（因此分类之和等于文件总行数）。
- API 调用次数：对源码做正则计数（`register_type/register_schema/declare_algebra`；查询类 `relations_of/involving*/find_equivalent/bindings_of/members/view/role_join/reachable/contains_member/objects_of_type/lineage_of/provenance_of/type_key/relation_schema/exists/schema`；状态变更类 `insert/insert_relation/create_scope/transaction/update_payload/add_member/remove_member/remove/delete_batch/derive`）。
- 断言量：`assert*!` / `check*!` 宏出现次数。
- 重复逻辑比例：去空行/整行注释、归一化空白后，统计跨三个 PoC 的规范化代码行在全体代码行中出现 ≥2 次的比例；并统计跨文件唯一规范化行集合的 Jaccard 相似度。
- 运行验证：`cargo run --locked -q -p meros-core --example poc_{knowledge,collab,analysis}` 与各自的 `-- --save <path>` / `-- --load <path>` 分别在独立进程运行通过（输出见 [M-009 验证计划](m-009-cross-domain-validation.md) 与 [v0.1 Release Gate](v0.1-release-gate.md)）。

## 2. 代码成本实测（分类行数）

| PoC | 总行数 | 业务文件解析/数据接入 | 领域建模与 Schema 注册 | 场景/查询/状态/验收 | Codec 与 CLI 接入样板 | 文件头/注释块 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| A Knowledge & Evidence | 1998 | 209 | 176 | 1314 | 254 | 45 |
| B Collaborative World | 3155 | 693 | 158 | 1836 | 389 | 79 |
| C Semantic Analysis | 3269 | 789 | 343 | 1816 | 280 | 41 |
| **合计** | **8422** | **1691 (20.1%)** | **677 (8.0%)** | **4966 (59.0%)** | **923 (11.0%)** | **165 (2.0%)** |

分类说明：

- **业务数据/文件解析** 是真实输入接入成本（JSON/Markdown/Rust/TOML 子集解析、文件定位、owned 数据提取），不是通用机制需求；三个 PoC 的输入格式不同，解析器不可直接共享。
- **场景/查询/状态/验收** 占 59.0%，包含场景步骤、显式断言、独立参考闭包、恢复比对与失败回滚验证；三个 PoC 断言宏出现次数分别为 **203 / 257 / 261**（合计 721 次）。这部分主要是每次验证的验收代码与样本场景，不是框架核心复杂度。
- **Codec 与 CLI 接入样板** 占 11.0%（923 行）：三个示例各自手写 owned payload 编解码、`CodecRegistry` 注册与 `--save/--load` 参数/文件 IO（因为 `meros-core` 零外部依赖、示例不共享 crate）。这是本轮最明显的重复模板，但它位于示例/测试接入层，不足以证明需要改 Core 或新增 crate。

## 3. 领域建模、查询组合与状态变更成本

| PoC | 注册调用次数（type/schema/algebra） | 查询组合 API 调用次数 | 状态变更 API 调用次数 | 断言宏次数 | L2 建模特征 |
| --- | ---: | ---: | ---: | ---: | --- |
| A Knowledge | 9 | 135 | 61 | 203 | 3 个 owned payload 类型 + 5 个 Schema（cites/citation_reachable/asserts/supports/rebuts），仅 citation_reachable 注记 Transitive |
| B Collaboration | 27 | 149 | 99 | 257 | 12 个 owned payload 类型 + 多角色关系 Schema（含 RelationOf），Actor 单一类型 Human/Agent 对等 |
| C Analysis | 9 | 141 | 94 | 261 | 2 个 owned payload 类型 + 6 个分析 Schema，仅 depends_on 注记 Transitive |

观察：

- **领域建模成本**较低且以显式类型/Schema 为主：核心只要求注册稳定键与角色/基数，三个领域模型没有向 `meros-core` 增加领域枚举；不同领域自然需要不同 Schema（无强行统一）。
- **查询组合成本**主要来自验收断言与调用方组合辅助函数（如历史链、当前有效事实、独立参考闭包），不是缺少查询原语：现有 `involving*`/`bindings_of`/`relations_of`/`role_join`/`view`/`lineage_of`/`provenance_of` 已覆盖三个领域，未见必须新增通用查询原语才能表达的重复缺口。
- **状态变更成本**主要来自事务提交、回滚验证与派生，三个 PoC 均成功使用同一套 `Transaction`、撤销/回滚、`derive()`/`lineage_of` 模式；重复的是测试编排，不是缺少 Core 机制。
- 三个 PoC 均区分历史与当前：A 用历史 Derived vs 当前 Declared 可达闭包，B 用历史 Assignment 链 vs 显式 `current_assignment`，C 用历史 Derived vs 显式 `invalidated_by` 有效性规则。这验证了「单调推导不是当前有效」的语义边界，也表明「历史/当前区分」目前可留在 L2 模式层，不需要 Core 内建 TMS/有效性 API。

## 4. 重复逻辑比例与分布

- 全部规范化代码行中，出现 ≥2 次的行占比：**2122 / 5844 = 36.3%**。这包含单文件内重复的断言/模式行与跨文件重复样板。
- 跨文件唯一规范化行集合的重合度很低：
  - A ∩ B：60 行（Jaccard 2.1%）
  - A ∩ C：88 行（Jaccard 3.3%）
  - B ∩ C：59 行（Jaccard 1.8%）
- 重复主要集中在通用接入/验证模板：owned payload 编解码与注册（Codec 样板约 923 行）、断言与恢复比对、独立参考闭包/状态比较、Scope/事务/回滚编排；**没有出现跨三个领域相同的领域模型或需要提升为 Core 的业务概念**。
- 结论：重复率 36.3% 不等于「应新增抽象」的充分证据；按设计哲学原则 6 与新抽象准入检查，当前应先保留为示例/文档模式，不修改 Core 或新增通用 crate。

## 5. 与普通 Rust 实现对照

`plain_baseline.rs`（409 行，纯 std，零 `meros_core` 依赖）实现三个等价的**当前状态计算**：

| 对照项 | 普通 Rust 基线 | Meros PoC（三例合计） |
| --- | --- | --- |
| 代码规模 | 409 行（共享文件读取/解析小工具 + 3 个场景函数） | 8422 行（含真实文件解析、owned Codec、Codec/CLI、独立验收与恢复比对；其中 PoC B 移除 rustfmt::skip 后格式化展开显著增加行数） |
| 身份 | 以文件名/字符串或 Vec 下标作为标识；删除后索引偏移实验直接暴露不稳定 | 统一 `ObjectId` 不复用 + `StoreId`/`BoundStore` 持久化身份 |
| Schema/类型校验 | 无；字段/边为自由 `BTreeMap`/`Vec` | TypeKey/Schema/角色/基数/引用完整性校验与错误分类 |
| 事务/回滚 | 直接修改内存；无原子事务、无 Revision、无回滚 | `Transaction` 原子提交/回滚、Revision 单调推进、事务内 RYOW |
| Provenance/Lineage | 仅手工计数/版本 map；无来源与推导谱系 | 四态 Provenance、`derive()` 两阶段不动点、谱系与 `produced_at` |
| 历史/当前有效性 | 仅保留当前计算，无历史产品/旧事实与显式有效性 | 保留历史与谱系，显式当前有效规则与历史 Derived 分离 |
| Codec/持久化 | 无序列化恢复/身份绑定/恢复校验 | 显式有版本 CSR、`CodecRegistry`、`BoundStore` 保存/新进程恢复与全量校验 |
| 查询组合 | 手工遍历/重建集合 | `ScopeView`、`role_join`、`snapshot`、`lineage_of` 等统一组合 |

普通 Rust 基线说明：对**单一、隔离、当前状态**的小计算，普通 Rust 可以更短；但一旦需要稳定身份、跨进程持久化、事务回滚、类型/Schema 约束、来源与推导谱系、历史/当前区分，普通 Rust 必须自行重建这些保证，且没有统一的语义契约或可审计的恢复校验。Meros 的额外代码量主要买到的是一致语义、错误边界与可重复验收，而不是无意义的封装层。

**对照局限（复审修正）**：当前 `plain_baseline.rs` 与 Meros PoC 的功能**并不等价**——基线没有实现稳定身份、Schema 校验、事务回滚、Provenance、Lineage、Codec 持久化恢复，也没有同等数量的验收断言；用普通 Vec 下标删除的元素也不能代表普通 Rust 无法用单调 ID/BTreeMap/generational arena 解决该问题。因此本对照**只说明 Meros 当前提供了哪些额外语义保证与相应接入成本，不构成 Meros 复杂度更低或性能优于普通 Rust 的证明**。要证明工程价值，后续必须构造功能与正确性要求等价的对照组（相同身份、事务、持久化、谱系与验收覆盖）再比较代码量与运行成本。

基线运行输出（实测）：`knowledge_baseline` 读取 8 specs/24 直接引用/49 可达对；`collaboration_baseline` 读取真实 task/result/evidence/handoff（assignment 链 3 级、4 条双向请求、3 条证据）；`analysis_baseline` 读取 14 模块/61 直接依赖/97 闭包对；并演示普通 Vec 删除导致旧索引指向错误项（`stale_lookup_lost=true`）。

## 6. 结论与后续约束

1. **不新增 Core 抽象、不改既有冻结规范、不建新 crate**：证据显示跨领域重复主要是示例接入/验收样板，领域模型与查询/状态语义没有需要提升为 Core 的共性缺口；`v0.1` 封版前遵守不预建空上层 crate 的工程约束。
2. **保留在 L2 模式/文档层的观察项**：
   - 历史/当前有效性模式（历史记录 + 显式当前有效事实/指针/失效关系）；
   - Scope 组织与领域查询辅助；
   - owned payload Codec/CLI 样板若未来成为真实消费者痛点，可先在测试/工具层提供非 Core helper，再按新抽象准入检查与 Stage A 决定是否正式化。
3. **重新评估触发条件**：出现至少两个真实独立消费者需要同一种当前无法简单组合的机制，且有可测量复杂度问题/真实语义缺口时，再提出提案；在此之前保持 Core 最小正交。
4. 三个 PoC 的真实数据接入、Codec 保存与新进程恢复验收、性能基线与变更观测范围裁决记录见 [v0.1 Release Gate](v0.1-release-gate.md)。
5. **v0.1-R1 等价对照补充**：审查指出 `plain_baseline.rs` 功能不等价；新增 [`meros-equivalent-control`](../../benchmarks/meros-equivalent-control/) 与 [功能等价工程成本对照](meros-equivalent-cost-comparison.md)，在稳定身份、Schema 校验、事务回滚、持久化恢复、推导谱系与相同断言数量下对照 plain std Rust 实现与 meros-core 驱动。该数据支持“Meros 应用侧驱动更薄、本次负载性能可接受”，不等同于证明 Core 总成本更低或普遍性能更优；`plain_baseline.rs` 仅保留为早期探索，不再作为等价对照依据。
