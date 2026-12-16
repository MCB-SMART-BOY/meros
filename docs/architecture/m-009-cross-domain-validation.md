# M-009：跨领域语义验证（真实数据接入 + Codec 恢复验收）

> **Status**: Historical — M-009 跨领域验证证据记录；当前范围与方向见 [Meros Roadmap](../roadmap.md)。
> **历史路径与证据注记**：本文保留裁定/验证时点的原始记录；其中 `crates/meros-core/src/*.rs`、`src/*.rs` 等路径属于 M6 前的单 Crate 布局，当前路径映射见 [specs/README.md](../../specs/README.md#historical-source-path-mapping)；测试数量等时点数字以当时记录为准，当前验证摘要见 [docs/engineering/architecture.md](../engineering/architecture.md)。


> **状态**：**已完成内存/文件级跨领域验证与 Codec 保存/新进程恢复验收**（2026-12-14）。本文不是冻结契约，不修改、不覆盖 [`specs/`](../../specs/) 的冻结 Core 语义契约（既有七份 + `codec-and-identity.md`）。三个 PoC 均为运行时读取仓库真实文件的独立 example，使用 owned payload、显式 `CodecRegistry` 与 `BoundStore` 完成 `--save` / `--load` 新进程恢复；公共抽象新增与否见 [Common Mechanism Review](m-009-common-mechanism-review.md)，发布门禁见 [v0.1 Release Gate](v0.1-release-gate.md)。
>
> **范围**：M-009 的三个 PoC 示例（PoC 本身不改 Core、不引入外部依赖、不修改 Harness；Codec 由 M-008 独立工作包实现并登记于 [`specs/codec-and-identity.md`](../../specs/codec-and-identity.md)）。文件：
> - PoC A [`crates/meros-core/examples/poc_knowledge.rs`](../archive/pocs/poc_knowledge.rs)
> - PoC B [`crates/meros-core/examples/poc_collab.rs`](../archive/pocs/poc_collab.rs)
> - PoC C [`crates/meros-core/examples/poc_analysis.rs`](../archive/pocs/poc_analysis.rs)
> - 普通 Rust 对照 [`crates/meros-core/examples/plain_baseline.rs`](../archive/pocs/plain_baseline.rs)

## 1. 定位与目标：从「协作 PoC」到「跨领域语义验证」

Meros 的 Core 原语是否足以独立承载多个彼此不相干的领域，并且在真实修改、查询、重组、历史/当前区分与跨进程保存恢复中保持相同语义？M-009 用三个不共享统一 Task 模型/Scheduler/Agent Loop 的领域验证这一点。

| PoC | 领域 | 最小主张 | 明确不依赖 |
| --- | --- | --- | --- |
| **A · Knowledge & Evidence** | 论文、观点、证据、引用与传递可达 | 完全不依赖 Workflow、Task、Actor 的领域也能用 Core 原语组织、版本更新、推导与查询 | 固定 Task 模型、Scheduler、Agent Loop |
| **B · Collaborative World** | 人类与 Agent 对等共享协作 | 读取真实 `.agents/` Harness 记录，双向请求、责任变更、历史分配 vs 当前责任、主体离线恢复可使用同一 Core 原语 | 单一人类/Agent 特权模型、阻塞式执行器 |
| **C · Semantic Analysis** | 确定性程序与关系分析 | 运行时解析真实仓库源码/契约/测试/检查，程序实体、依赖、语义事实、推导谱系与有效性判断可基于 Core 原语 | 通用规则引擎、真值维护系统、内置编译器/分析器 |

### 1.1 成功标准（全部满足）

1. **真实数据与真实操作**：三个 PoC 运行时从仓库真实文件读取并解析（标准库 `std::fs`，不依赖 cwd，不引入外部解析 crate），经历修改 → 查询 → 重组 → 历史/当前区分；不再使用固定嵌入数据或 `&'static str`/静态切片 payload。PoC B 读取 `.agents/` 实际 task/result/evidence/handoff/负例/tasks/knowledge 文件；PoC C 读取实际源码模块/规范/测试/检查/Cargo/示例文件；PoC A 读取实际 `specs/*.md` 与 `crates/meros-core/tests/*.rs`。
2. **领域原语边界**：领域对象只使用 Core 原语；领域类型是调用方 L2 owned 类型，不向 Core 添加领域枚举或固定 Task/Actor 模型。
3. **独立可运行**：三个示例零外部 Rust 依赖、不依赖外部服务/AI/模型；支持默认/`--demo`、`--save <path>`、`--load <path>`（新进程从 CSR 文件恢复并重读真实文件核对状态）。
4. **诚实区分历史与当前**：所有 PoC 均不把 `Derived` 或历史记录当作当前有效授权/事实；当前有效性由领域显式事实/指针/查询规则判定。
5. **可重复实测证据**：每个 PoC 有默认运行、保存与新进程加载实测输出；PoC C 双 Store 确定性一致；PoC B 的 Harness 字段/argv 与真实文件逐项比对。

### 1.2 反向验收（关键判据）

- 三个 PoC **没有**共同依赖同一套 Task 模型、Scheduler 或 Agent Loop：A 无 Task/Actor，C 只有程序实体/语义事实，B 使用 Harness 领域模型但人类/Agent 对等且不依赖执行器。反向验收通过。
- 只有跨领域自然重复且领域无关的机制才考虑纳入标准；本轮审查结论为不足以新增 Core 抽象或 crate，详见 [Common Mechanism Review](m-009-common-mechanism-review.md)。
- 任何 PoC 不向 Core 增加固定领域词汇、不引入 JSON 等外部依赖；解析器均为示例内 std-only 子集解析。

## 2. 现有 Core 能力与边界基线

### 2.1 可直接复用的已落地能力

- **对象与身份**：Data / Scope / Relation 共享 `ObjectId`；`update_payload` 只替换同类型载荷与来源；不保留对象历史版本链；M-008 起 `StoreId`/`BoundStore` 提供持久化命名空间绑定。
- **Scope**：显式成员集合、嵌套、集合运算、`reachable`、显式 `materialize`；Dynamic Scope 按 Revision 缓存（事务内新鲜求值）。
- **Relation / Schema**：具名角色、目标约束（含 `RelationOf`）、基数、提交时全量校验；内容等价是显式查询；Schema/代数注记同址且不可变。
- **查询组合**：`involving*` / `find_equivalent` / `bindings_of` / `StoreSnapshot` / `RoleJoin` / `ScopeView` 集合代数。
- **Provenance 与受限推导**：四态来源；`declare_algebra` 仅 `Transitive`（默认关闭）；`Store::derive()` / `Transaction::derive()` 两阶段单调闭包 + `lineage_of`；无撤回、无 TMS、无自动 `Realized`。
- **事务与读一致性**：单 Store undo log、RYOW、`delete_batch`、失败/回滚零残留；Revision 单调；B01–B04 调用者边界。
- **严格删除阻断**：被 Scope/Relation 引用时 `Referenced`（含 `RelationOf` 历史分配阻断，L2 以历史保留 + 显式当前责任处理）。
- **Codec（M-008）**：`BoundStore`/`StoreId`/`ObjectRef`/`CodecRegistry`/CSR v1 导出恢复；恢复全量校验、Lineage 结构校验、查询顺序保留、迁移仅版本拒绝；见 [`specs/codec-and-identity.md`](../../specs/codec-and-identity.md) 与 `tests/codec.rs`、`tests/codec_file_recovery.rs`。
- **零依赖与领域无关**：`meros-core` 无外部依赖、`#![forbid(unsafe_code)]`；公开 API 不含领域词汇。

### 2.2 当前明确缺口（PoC 不假装具备）

- **无完整崩溃耐久后端**：Codec 只提供最小 CSR 语义与文件字节导出/恢复；没有原子写/日志/故障注入/耐久提交协议；PoC 的 `--save/--load` 是文件级恢复演示，不是生产数据库服务。
- **无对象版本历史**：`update_payload` 原地替换；历史内容由 L2 显式保留旧对象/版本对象表达，不靠 Revision 回溯。
- **无内建「当前有效」语义**：`derive()` 是「现在闭合」而非持续维护；当前有效性由 L2 显式事实/关系/指针判定。
- **无通用规则/跨 Schema 推导/TMS**：仅同 Schema `Transitive`；无否定、跨 Schema 连接、自动失效传播。
- **无通用源码/JSON 解析服务**：Core 不引入解析依赖；示例内的 JSON/TOML/Markdown/Rust 子集解析为示例/工具层代码，不进入 Core。
- **无调度器、Workflow、Agent Loop、权限系统**：协作只以 Data/Scope/Relation/Provenance 表达；关系不授权、不触发执行。

## 3. PoC A · Knowledge & Evidence（真实 specs/tests 文件）

### 3.1 领域对象模型（全部为 L2 owned 示例类型）

| 领域概念 | Core 表达 | 说明 |
| --- | --- | --- |
| 文档 `Paper { title: String, source_path: String, summary: String }` | Data 对象（`knowledge.paper`） | 从 `specs/*.md` 首标题/正文摘要提取，owned 字段 |
| 观点 `Claim { text: String, version: u32 }` | Data 对象（`knowledge.claim`） | 从各 spec 的 `##`/`###` 章节标题提取；可由 `update_payload` 修订 |
| 证据 `Evidence { label: String, status: String, location: String }` | Data 对象（`knowledge.evidence`） | 从 `crates/meros-core/tests/*.rs` 真实文件生成，`Observed` 来源 |
| 主题 / 项目 | 显式 Scope，可嵌套/交集/可达/角色查询 | 只表达逻辑包含，不表达权限/顺序 |
| `knowledge.cites`（citing, cited） | Relation Schema | **直接引用**，不注记 `Transitive`、不推导 |
| `knowledge.citation_reachable`（from, to） | Relation Schema | 传递可达；每条直接引用同时写入 Declared 基础边，显式 `Transitive(from,to)` 后 `derive()` 产间接/传递闭包 |
| `knowledge.asserts`（paper, claim） | Relation Schema | 文档断言自身真实章节观点，不推导 |
| `knowledge.supports` / `knowledge.rebuts`（evidence, claim） | Relation Schema | 测试文件内容实际提及 spec 时建立支持；未从真实数据伪造反驳（REBUTS 关系数 0） |

真实数据解析规则（运行时，`CARGO_MANIFEST_DIR` 定位仓库根）：

- `specs/*.md` 按文件名排序：首 `# ` 标题/首正文段落生成 Paper；`## `/`### ` 标题生成 Claims；扫描 Markdown 相对 `.md` 链接（仅同目录已知 spec、去重、非自引用）生成 `cites` 与 `citation_reachable` Declared 基础边。
- `crates/meros-core/tests/*.rs` 按文件名排序：每文件生成 Evidence（真实 `#[test]` 数与相对路径）；测试内容出现 spec 文件名时建立 `SUPPORTS` 到对应 spec 的首个真实章节 Claim。

### 3.2 场景步骤与断言

1. **建模与查询**：摄入 8 份 specs / 67 个章节 Claim / 16 个测试文件 Evidence / 10 条 SUPPORTS / 24 条直接引用；构建主题/项目 Scope，断言交集、递归可达、按类型筛选 + `RoleJoin` 覆盖全部 67 条断言、按角色反查。
2. **版本更新**：`update_payload` 将真实章节 Claim v1→v2（`Observed`），身份/外部关系保持，Revision +1。
3. **显式推导**：仅 `citation_reachable` 注记 `Transitive(from,to)`；独立 Warshall 参考闭包与 Derived 集合比对，断言产品 `Derived`、2 条输入、顺序无关复合、规则、`produced_at`、第二次 `derive()==0`；`cites` 仅 24 条 Declared、0 Derived，其他 Schema 不推导。
4. **事务与回滚**：事务内新增 Paper/Claim/Evidence/关系/4 个 Scope 成员并事务内 `derive()`（6 条），提交整笔 Revision +1；失败事务因引用不存在对象回滚，对象/关系/派生/Revision 零残留。
5. **历史/当前**：同一事务删除真实引用 `scope-semantics.md → transaction-read-consistency.md` 的 `cites` 与 `citation_reachable` Declared 基础边；历史 Derived 与含被删基础边 id 的谱系保留；当前 Declared 闭包按剩余 24 条基础边独立重算一致；历史产品不在当前 Declared 闭包；重跑 `derive()==0`；明确历史 Derived ≠ 当前有效。
6. **Codec 保存/加载**：`--save` 导出 CSR 文件；`--load` 新进程恢复后重新解析真实文件并逐项比较 StoreId、owned 载荷、关系绑定顺序、Scope 成员/可达、Provenance、Lineage、Revision、Schema、当前/历史查询，并验证 `derive()==0` 且重新导出字节一致。

### 3.3 实测证据（默认 / 保存 / 新进程加载）

文件：[`crates/meros-core/examples/poc_knowledge.rs`](../archive/pocs/poc_knowledge.rs)（owned payload + 手写确定性 Codec + 真实文件解析）。

```sh
cargo run --locked -q -p meros-core --example poc_knowledge
```

```text
── PoC A Knowledge & Evidence（真实仓库文件 + Codec）
   真实数据：8 份 specs / 67 个章节 Claim / 16 个测试文件 Evidence / 10 条 SUPPORTS / 24 条真实直接引用（REBUTS 未伪造=0）
   Scope：topic_semantics 26 成员 / topic_persistence 16 成员 / 交集 12；最终项目可达 35 对象；筛选论文+RoleJoin 覆盖全部 67 条断言
   版本更新：claim v1→v2（provenance=observed），论文 "Codec 与持久化身份契约（Codec & Persistent Identity）" 的断言关系保持，Revision +1
   derive：citation_reachable 新增 25 条 Derived 可达（provenance=derived，谱系输入 2 条，规则 Transitive(from→to)，produced_at=230）；cites 仍 24 条 Declared / 0 Derived；第二次 derive=0
   事务提交：新增 Paper/Claim/Evidence + cites/reachable/asserts/supports + 4 个 Scope 成员 + 事务内 derive 6 条；整笔 Revision +1；重跑 derive=0
   回滚：失败事务零残留（论文数保持 9，Derived citation_reachable 保持 31 条，Revision 不变）
   历史/当前：同一事务删除真实引用 scope-semantics.md→transaction-read-consistency.md 的 cites 与 citation_reachable Declared 基础边（事务内历史 Derived 重新闭合出 1 条 Derived，当前 Declared 不含该边）；当前 Declared cites=24、Declared reachable=24，Derived=32 条仍在；当前 Declared 闭包按剩余 24 条基础边重算一致；历史产品仍不在当前 Declared 闭包=true（历史上界=6）；重跑 derive=0；历史 Derived ≠ 当前有效
   Codec：StoreId=poc-knowledge，最终 Revision=232，保留被删基础边 id 历史谱系=true
poc_knowledge: all assertions passed
```

```sh
cargo run --locked -q -p meros-core --example poc_knowledge -- --save /tmp/opencode/poc_knowledge.csr
cargo run --locked -q -p meros-core --example poc_knowledge -- --load /tmp/opencode/poc_knowledge.csr
```

```text
poc_knowledge: saved 24540 bytes to /tmp/opencode/poc_knowledge.csr (StoreId=poc-knowledge)
poc_knowledge: recovered 24540 bytes (StoreId=poc-knowledge, Revision=232, specs=8, citations=24, derived_reachable=32)
poc_knowledge: recovered state verified
```

### 3.4 验收清单

- [x] 真实读取 `specs/*.md` 与 `crates/meros-core/tests/*.rs`；owned payload，无 `&'static`/静态切片数据。
- [x] 直接引用 `knowledge.cites` 不注记、不推导；`knowledge.citation_reachable` 显式 `Transitive(from,to)` 推导；独立参考闭包比对。
- [x] Scope/查询组合、`update_payload` 版本更新、事务提交/回滚零残留。
- [x] 历史 Derived 与当前 Declared 闭包分离；已删基础边历史谱系保留；重跑 derive=0。
- [x] Codec 保存、新进程加载、重新读取真实文件比对、字节级稳定导出与 `derive()==0`。

## 4. PoC B · Collaborative World（真实 `.agents/` Harness 文件）

### 4.1 实际读取的真实文件

运行时读取并解析（`std::fs` + 示例内极小确定性 JSON/TOML 文本解析器，零外部依赖；缺失/损坏显式失败）：

- `.agents/protocols/examples/task.json`
- `.agents/protocols/examples/result.json`
- `.agents/protocols/examples/evidence.json`
- `.agents/protocols/examples/handoff.json`
- `.agents/protocols/examples/invalid-evidence.json`
- `.agents/protocols/examples/invalid-not-run-evidence.json`
- `xtask/tasks.toml`
- `.agents/knowledge/README.md`（按行定位包含 `RelationOf` 的真实句子/所属标题生成 owned KnowledgeNote）

`handoff.json` 内嵌 task/result 重新解析后与独立 `task.json`/`result.json` 逐字段比对一致。非法负例在 L2 校验层拒绝，不写入 Store。

### 4.2 领域对象模型（12 个 owned payload 类型，全部通过 Codec 注册）

- **Actor**：单一 owned `Actor { handle: String, kind: Human | Agent }`，人类与 Agent 同型、同身份空间、同请求/响应协议，无类型层级。
- **Task / Result / Review / CheckSpec / CheckEvidence / Handoff**：从真实文件解析的 owned `String`/`Vec<String>`/`Option` 字段；CheckEvidence 含 check_id/status/argv/exit_code/reason。
- **RequestRecord / ResponseRecord**：任何 Actor 可发起/响应；双方各 2 次发起/响应。
- **Assignment + supersedes / handoff_from / current_assignment**：历史 Assignment 不可变；当前责任只由显式 `current_assignment` 指向；`collab.supersedes` 显式 `Transitive(new_assignment, previous_assignment)` 推导历史传递链。
- **KnowledgeNote / PresenceState / PathRef**：owned 知识摘录、离线状态、路径对象。

### 4.3 场景与断言

- 真实 task/result/evidence/review、check specs、独立 evidence 正例与两个非法负例校验；Scope 组织 read 3/write 2/pending 2 路径，项目可达 34 对象。
- worker 离线期间 maintainer 响应/交接/证据提交；worker 恢复看到未决请求、当前责任变更与历史链；maintainer 离线期间 worker 接管；恢复查询一致。
- 历史 Assignment 被 `supersedes`/`handoff_from`/Scope 引用，删除返回 `Referenced`（3 个阻断者，Core 正确契约）；当前责任查询只返回显式指针，历史链过滤 Derived。
- 成功事务 Revision 单次 +1 + RYOW；失败事务回滚零残留；`derive()` 产 1 条 Derived 历史传递边（规则/2 输入/顺序无关复合/`produced_at`/重跑 0）。
- `--load` 重读真实 `.agents` 文件，复核 Task goal、Handoff workspace/pending/next_steps/blockers、evidence argv 与 tasks.toml、Actor 类型/数量、Scope、Assignment 当前/历史链、Provenance、Derived 谱系、`derive()==0`。

### 4.4 实测证据（默认 / 保存 / 新进程加载）

文件：[`crates/meros-core/examples/poc_collab.rs`](../archive/pocs/poc_collab.rs)。

```sh
cargo run --locked -q -p meros-core --example poc_collab
```

```text
── PoC B Collaborative World（真实 .agents 文件 + M-008 Codec）
   真实记录：2 个任务（含 1 个 depends_on 引用）/ 1 个结果 / 1 个审查 / 4 条检查证据；2 个非法证据负例被 L2 校验拒绝
   对等 Actor：2 个同型 Human/Agent；请求 4 条（Human 2 / Agent 2）、响应 4 条（Human 2 / Agent 2）
   Scope：read 3 / write 2 路径；pending 2 路径与 write 范围一致；项目可达 34 个对象
   离线/恢复：双向接管后当前责任 worker→maintainer→worker，历史链 3 级完整
   历史/当前：Declared supersedes 2 条 + Derived 传递 1 条（produced_at=107）；删除旧 Assignment 返回 Referenced（3 个阻断者，Core 正确契约）；当前责任只取显式 current_assignment
   回滚：失败事务零残留（Actor 2，Assignment 2，CurrentAssignment 1）；Revision=107
poc_collab: all assertions passed
```

```sh
cargo run --locked -q -p meros-core --example poc_collab -- --save /tmp/opencode/poc_collab.csr
cargo run --locked -q -p meros-core --example poc_collab -- --load /tmp/opencode/poc_collab.csr
```

```text
poc_collab: saved 14185 bytes to /tmp/opencode/poc_collab.csr (store_id=poc-collab, revision=107)
── PoC B Collaborative World（Codec 恢复验证）
   StoreId=poc-collab / Revision=107 / 任务 2（依赖 1）/ 结果 1 / 审查 1 / 证据 4 / Actor 2
   真实文件重读比对：Task goal、Handoff workspace/pending、evidence argv 与 tasks.toml 一致；2 个非法负例仍被拒
   历史/当前：当前责任链 3 级；Declared supersedes 2 + Derived 1（produced_at=107）；derive()=0
   Scope：read 3 / write 2 / pending 2 路径；项目可达 34 个对象；身份/关系/Scope/Provenance/Lineage 一致
poc_collab: recovered state verified
```

### 4.5 验收清单

- [x] 真正读取 `.agents/` 实际文件并解析为 owned 数据类型，不再使用固定 Rust 数据快照或 `&'static` 载荷。
- [x] 人类/Agent 同型同空间、双向请求/响应、历史分配 vs 显式当前责任、`RelationOf` 删除阻断正确契约、离线恢复。
- [x] 事务提交/回滚、Derived `supersedes` 传递闭包与谱系、非法证据 L2 拒绝。
- [x] Codec `--save` 与新进程 `--load` 恢复并重读真实文件逐项核对。
- **缺口**：示例内 JSON/TOML 解析器是受控子集，不是通用 Schema 验证器；没有完整耐久提交/故障注入；不引入外部解析依赖。

## 5. PoC C · Semantic Analysis（运行时真实仓库解析）

### 5.1 领域对象模型（owned）

- `ProgramEntity { kind: Module | Spec | Test | Check | Example | Change, name: String, location: String }`
- `SemanticFact { statement: String, version: u32 }`
- Schema：`analysis.depends_on`（dependent, dependency；唯一显式 `Transitive` 注记）、`implements`、`validated_by`、`checked_by`、`uses_api`、`invalidated_by`（均不注记、不推导）。

### 5.2 运行时真实解析规则（std only，无固定快照）

- `crates/meros-core/src/*.rs` 排序读取，截取首个 `#[cfg(test)]` 前代码，解析 `use crate::...`/`pub use crate::...`（含跨行/brace 展开），只保留实际模块文件并去重；当前动态结果 14 模块 / 63 直接依赖（闭包 99 对）。
- `specs/*.md` 排序读取，扫描真实 `src/...` / `src/{a,b}.rs` 路径（brace 展开、只保留实际模块），建立 `implements`；无显式路径的 spec 只建实体不伪造关系（当前 8 specs / 23 implements）。
- `crates/meros-core/tests/*.rs` 排序读取，匹配内容中真实出现的 `specs/<name>` 引用建立 `validated_by`（当前 16 测试 / 12 validated_by）。
- `xtask/tasks.toml` 解析 `[tasks.*]` 与 `argv` 数组，提取 `--test`/`--example` 目标建立 `checked_by`（当前 28 任务 / 9 checked_by）。
- `crates/meros-core/Cargo.toml` 解析 `[dependencies]`/`[dev-dependencies]` 生成真实依赖事实（当前为空 → 零外部依赖事实）。
- `crates/meros-core/examples/*.rs` + `src/lib.rs` 解析公开 API 使用/重导出建立 `uses_api`（当前 6 示例 / 32 uses_api）。

### 5.3 场景与断言

- Scope 分组（模块/spec/测试/检查/示例/事实/变更/根）、重叠/并集/按类筛选/`RoleJoin`/直接依赖与反向影响查询。
- Schema 目标约束拒绝类型不符事实（`TypeMismatch`，Revision/关系数不变）。
- 初始 `derive()` 与独立 BFS 参考闭包比对（`closure - base_edges`）；产品 `Derived`、规则、2 输入、顺序无关复合、`produced_at`、未注记 schema 无产品、第二次 derive=0。
- `update_payload` 事实 v1→v2（Observed），身份/引用/成员保持，Revision +1。
- 事务依赖重组（动态选真实边，如撤销 `store→index`、新增 `id→error`）写入 Change/新事实/`invalidated_by`/Scope 成员并事务内 `derive()`；提交 Revision +1；历史 Derived 与含已删基础边 id 的谱系保留，当前 Declared 闭包独立重算一致，重跑 derive=0。
- 显式有效性：旧事实被 `invalidated_by` 指向仍可读；当前有效事实规则排除旧事实保留新事实/更新标签；历史 Derived 不进入当前有效事实。
- 失败事务回滚零残留；双 `BoundStore` 确定性与恢复后状态逐项比对；`--load` 重读真实仓库文件并验证动态统计/关系/Derived/谱系/Revision，`derive()==0`。

### 5.4 实测证据（默认 / 保存 / 新进程加载）

文件：[`crates/meros-core/examples/poc_analysis.rs`](../archive/pocs/poc_analysis.rs)。注意：计数随仓库真实文件动态变化（当前含 6 个示例；`tests` 含本轮新增的 codec/性能测试）。

```sh
cargo run --locked -q -p meros-core --example poc_analysis
```

```text
── PoC C Semantic Analysis（运行时仓库解析 + Codec 持久化原型）
   仓库解析：14 个源码模块 / 63 条直接依赖（闭包 99 对）/ 8 份 specs（implements 23 条）/ 16 个测试文件（validated_by 12 条）/ 28 个注册任务（checked_by 9 条）/ 6 个示例（uses_api 32 条）
   初始 derive：新增 36 条 Derived depends_on（关系 99 条），provenance=derived，规则 Transitive(dependent→dependency)，样本 derivation→index 谱系输入 2 条，produced_at=232
   依赖重组事务：撤销 store→index、新增 id→error，事务内 derive 新增 4 条；整笔 Revision +1；当前 Declared 直接边 63 条 / 调用方当前闭包 95 对；历史 Derived 仍 40 条（总关系 103），重跑 derive=0
   有效性/确定性：旧快照事实被 invalidated_by 取代（有效事实 4 条；标签事实 v2 保留身份）；历史 Derived ≠ 当前有效；失败事务零残留；双 Store 确定性一致（Revision 234，可达成员 85，实体 73）
   断言：1768 项（双 Store 场景各 354 项 + 确定性对照 1060 项）
poc_analysis: all assertions passed
```

```sh
cargo run --locked -q -p meros-core --example poc_analysis -- --save /tmp/opencode/poc_analysis.csr
cargo run --locked -q -p meros-core --example poc_analysis -- --load /tmp/opencode/poc_analysis.csr
```

```text
poc_analysis: saved 26094 bytes to /tmp/opencode/poc_analysis.csr (store_id=poc-analysis, assertions=354)
poc_analysis: recovered 26094 bytes from /tmp/opencode/poc_analysis.csr (store_id=poc-analysis, assertions=1244)
   校验：14 个模块 / 63 条 Declared 直接边 / 8 份 specs / 16 个测试 / 28 个检查 / 40 条 Derived（当前 Declared 闭包 95 对）/ 4 条有效事实 / Revision 234 / 重跑 derive=0
poc_analysis: recovered state verified
```

### 5.5 验收清单

- [x] 运行时真实解析仓库源码/规范/测试/检查/Cargo/示例，动态计数，不依赖固定嵌入数据或静态载荷。
- [x] 依赖闭包、谱系、未注记不推导、显式有效性、历史/当前分离、失败事务回滚、双 Store 确定性。
- [x] Codec 保存/新进程恢复并重读真实文件核对、`derive()==0`。
- **缺口**：手写子集解析器不追求通用 Rust/TOML 语法/类型系统/数据流分析（属上层工具）；无 TMS/自动失效传播；无内建“当前有效”谓词。

## 6. 与 M-008 Codec 的衔接（已完成）

三个 PoC 均使用 M-008 最小 Codec（`BoundStore`/`StoreId`/`CodecRegistry`，契约 [`specs/codec-and-identity.md`](../../specs/codec-and-identity.md)）：

| 验收项 | 状态 | 证据 |
| --- | --- | --- |
| 真实文件/记录接入（owned 数据） | 完成：A specs/tests；B `.agents` JSON/TOML/README；C 源码/specs/tests/checks/Cargo/examples | 三个 PoC 默认运行与 `--load` 重读真实文件比对 |
| 对象/Scope/Relation/Schema/Provenance/Lineage/Revision/ID 高水位保存恢复 | 完成 | `poc_* --save` / 新进程 `--load`；`tests/codec.rs`、`tests/codec_file_recovery.rs` |
| 派生闭包、历史谱系（含被删输入）恢复 | 完成 | A 历史被删基础边谱系；B Derived supersedes；C 历史已删基础边谱系；`tests/codec.rs` G07 |
| 历史/当前区分在恢复后保持一致 | 完成 | A/B/C `--load` 重新验证当前/历史查询与 `derive()==0` |
| 新进程恢复 | 完成 | 三个 PoC 分别在独立进程 `--save`/`--load`；`codec_file_recovery` 自旋新 OS 进程测试通过 |
| 完整崩溃耐久提交/故障注入/生产后端 | 不在本轮范围 | 最小 Codec 仅 CSR + 字节导出/恢复；后续 L3 独立契约 |

## 7. 共同机制审查结论

详见 [M-009 Common Mechanism Review](m-009-common-mechanism-review.md)：三个 PoC 合计 8422 行（业务文件解析 1691 / 领域建模与注册 677 / 场景查询状态验收 4966 / Codec+CLI 接入样板 923 / 文件头 165）；断言宏 203+257+261=721 次；规范化代码行重复率 36.3%，但跨文件唯一行 Jaccard 仅 1.8%–3.3%，重复主要是示例层 Codec/CLI/断言/解析模板。普通 Rust 对照 `plain_baseline.rs` 409 行可完成当前状态小计算，但功能不等价，缺少稳定身份、Schema、事务回滚、Provenance、Lineage、Codec/跨进程恢复与统一查询视图；该对照只说明额外语义与成本，不构成复杂度/性能优越证明。**结论：不新增 Core 抽象、不改冻结契约、不建新 crate；重复模式保留为 L2/示例观察项。**

## 8. 实施顺序与完成状态

| 阶段 | 工作 | 状态/证据 |
| --- | --- | --- |
| 0 | M-009 验证计划 + PoC A | 已完成；真实 specs/tests 接入 + Codec save/load |
| 1 | PoC B 协作世界 | 已完成；真实 `.agents/` JSON/TOML/README 接入 + Codec save/load |
| 2 | PoC C 语义分析 | 已完成；实时仓库解析 + Codec save/load |
| 3 | M-008 Codec r2 与最小实现 | 已完成；`specs/codec-and-identity.md`、`crates/implementations/meros-codec-csr/src/lib.rs`、`tests/codec.rs`、`tests/codec_file_recovery.rs` |
| 4 | 三 PoC 跨领域对照审查 | 已完成；[Common Mechanism Review](m-009-common-mechanism-review.md)，结论不新增抽象 |
| 5 | 使用落地 Codec 补全保存/恢复最终验收 | 已完成；三个 PoC 独立进程 `--save`/`--load` 实测通过；完整耐久后端/故障注入另属后续 |

## 9. 风险与明确非目标

- **领域化漂移**：若三领域必须共享 Task 模型/Scheduler/Agent Loop 则失败；本轮三领域独立通过反向验收。继续禁止把 Task/Actor/Paper 等领域词汇写入 Core。
- **误导性当前有效**：三 PoC 均用显式当前事实/指针/失效关系区分历史 Derived；不得把 Derived 当当前业务事实。
- **误判 Core 删除阻断**：PoC B 验证 `RelationOf` 历史分配删除阻断是正确契约，L2 用历史保留 + 显式当前责任。
- **依赖污染**：未向 `meros-core` 添加 serde/解析依赖；示例内解析器均为 std-only 子集。
- **持久化幻觉**：最小 Codec 不是崩溃耐久后端；PoC 文件保存/恢复是语义恢复验收，不宣称生产耐久存储。
- **解析器局限**：手写 JSON/TOML/Markdown/Rust 子集解析仅覆盖当前仓库受控输入；缺失/损坏显式失败，不静默回退到固定快照；未来真实工具链解析应在 Core 外实现。
- **非目标**：不新增 Core 领域枚举/调度/执行/权限系统；不实现 TMS/自动失效；不建新 crate；不把 PoC 扩展为通用知识库/工作流/编译器/权限产品。

## 10. 范围结论

M-009 的跨领域真实数据验证、历史/当前语义边界、Codec 文件保存与新进程恢复验收均已完成；Common Mechanism Review 证据不足以新增通用抽象；`v0.1 Release Gate` 条件与证据见 [v0.1 Release Gate](v0.1-release-gate.md)。
