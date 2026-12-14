# M-009：跨领域语义验证（提议 / 验证计划）

> **状态**：**提议 / 验证计划，待维护者确认**。本文不是冻结契约，不修改、不覆盖 [`specs/`](../../specs/) 的冻结 Core 语义契约（既有七份 + 新增 `codec-and-identity.md`）；任何 Core 语义或公开 API 变更仍须走 Stage A 裁决 → Stage B 实现与测试登记。本文与 [设计哲学](../philosophy.md) 原则 1、3、6、7 一致：Meros Core 领域无关，不把单一协作服务形态当作项目终局。
>
> **范围基线**：`9ebe36c`（2026-12-14，`derive()` 契约与实现已落地，M-007 完成；M-008 Codec 已于 r2 修订后登记 [`specs/codec-and-identity.md`](../../specs/codec-and-identity.md) 并完成 Stage B 最小实现 [`src/codec.rs`](../../crates/meros-core/src/codec.rs) / [`tests/codec.rs`](../../crates/meros-core/tests/codec.rs)，PoC 的真实数据接入与保存恢复验收仍待下一步补全）。PoC 交付为本文与三个内存版示例：PoC A [`poc_knowledge.rs`](../../crates/meros-core/examples/poc_knowledge.rs)、PoC B [`poc_collab.rs`](../../crates/meros-core/examples/poc_collab.rs)、PoC C [`poc_analysis.rs`](../../crates/meros-core/examples/poc_analysis.rs)；PoC 本身不改 Core、现有测试、其他示例、Harness、Cargo 清单或 `specs/`。涉及跨进程保存/恢复的最终验收须在后续阶段接入已落地 Codec 后补全。

## 1. 定位与目标：从「协作 PoC」到「跨领域语义验证」

维护者最新审查建议将原 M-009「协作 PoC」重新定义为**跨领域语义验证**。目的不是再证明「Core API 能被调用」，而是回答一个更严格的问题：

> **Meros 的 Core 原语是否足以独立承载多个彼此不相干的领域，并且这些领域在真实修改、查询、重组与历史/当前区分中自然暴露的重复机制，才值得进入 Meros 标准？**

M-009 包含三个 PoC：

| PoC | 领域 | 最小主张 | 明确不依赖 |
| --- | --- | --- | --- |
| **A · Knowledge & Evidence** | 论文、观点、证据、引用与反驳 | 完全不依赖 Workflow、Task、Actor 的领域也能用 Core 原语组织、版本更新、推导与查询 | 固定 Task 模型、Scheduler、Agent Loop |
| **B · Collaborative World** | 人类与 Agent 对等共享协作 | 双向请求、责任变更、历史分配 vs 当前责任、主体离线恢复可用同一 Core 原语表达，并以 `.agents/` 现有真实记录为数据 | 单一人类/Agent 特权模型、阻塞式执行器 |
| **C · Semantic Analysis** | 确定性程序与关系分析 | 程序实体、依赖关系、语义事实、推导谱系与当前有效性判断可基于 Core 原语组合 | 通用规则引擎、真值维护系统、内置编译器/分析器 |

### 1.1 成功标准

1. **真实数据与真实操作**：每个 PoC 使用有真实感或仓库现有的数据，经历至少一轮**修改 → 查询 → 重组 → 历史/当前区分**；不是只构造几个对象证明 API 可调用。PoC B 直接以 `.agents/` 中现有 task / result / evidence / handoff 记录为数据源；PoC C 以仓库中确定的程序/关系事实为数据源。
2. **领域原语边界**：三个 PoC 的领域对象模型只使用 Core 原语（Data、Scope、Relation、Schema、Provenance、Transaction、Snapshot、`declare_algebra`/`derive`/`lineage_of` 等）；领域类型是调用方 L2 示例类型，**不向 Core 添加领域枚举或固定 Task/Actor 模型**。
3. **独立可运行**：至少各有一个内存版原型可在不依赖 Codec、不依赖外部服务、不依赖 AI/模型、零外部 Rust 依赖的条件下运行并断言；涉及持久化保存/恢复的最终验收在使用落地 Codec 后补完。
4. **诚实区分历史与当前**：所有 PoC 都不能把 `Derived` 或历史记录误当作当前有效授权/事实；当前有效性由领域显式事实与查询规则判定。
5. **可重复实测证据**：每个 PoC 记录实际命令、退出状态、可读输出与计数断言；PoC C 的确定性输入必须产生相同产品集与谱系；PoC B 的 Harness 记录映射边界必须可审查。

### 1.2 反向验收（关键判据）

- **若三个 PoC 都必须依赖同一套 Task 模型、Scheduler 或 Agent Loop 才能表达或运行**，说明 Meros 正在走向领域化（或把某一参考应用当成 Core 必然），M-009 判定失败，应收回该部分标准，不得把它固化进 Meros Core 或标准层。
- **只有三个 PoC 各自可独立使用、并在真实场景中自然提炼出共同且领域无关的机制时**，才考虑把共同机制纳入 Meros 标准（仍须走设计评审与必要时的 Stage A/B）。不能因为「抽象看起来优雅」而提前建 crate、加枚举或改 Core。
- 任何 PoC 若需要修改冻结契约、给 Core 增加固定领域词汇、或引入 JSON 解析等新依赖才能成立，先记录为缺口与提案，而不是在 PoC 中绕过边界。

## 2. 现有 Core 能力与边界基线

### 2.1 可直接复用的已落地能力

以当前源码与 `specs/` 为准（P0 + P1，M-007 已落地）：

- **对象与身份**：Data / Scope / Relation 共享 `ObjectId`；Data 载荷由调用方类型注册；`update_payload` 只替换同类型载荷并替换来源标记，身份与外部引用不变；**不保留对象历史版本链**。
- **Scope**：显式成员集合、嵌套、集合运算（`view`：并/交/差/筛选）、`reachable` 递归可达、集合视图显式 `materialize`；Dynamic Scope 按 Revision 缓存（事务内按 C01/C02 新鲜求值）。
- **Relation / Schema**：具名角色、目标约束（`Data`/`Any`/`AnyScope`/`AnyRelation`/`RelationOf`）、四种基数、提交时全量校验；实例绑定不可变，关系变更 = 同一事务删旧建新；内容等价是显式查询而非自动合并。
- **查询组合**：`involving` / `involving_role` / `involving_any` / `find_equivalent` / `bindings_of`、`StoreSnapshot`、`RoleJoin`、`FromIterator<ObjectId> for ScopeView`；无独立查询引擎。
- **Provenance 与受限推导**：全对象携带 `Declared`/`Observed`/`Derived`/`Realized`；`declare_algebra` 仅支持显式 `Transitive(r_from, r_to)`（默认关闭）；`Store::derive()` / `Transaction::derive()` 做单调不动点闭包并记录 `lineage_of`（规则、输入实例集合、`produced_at`）；**无撤回、无真值维护、无增量失效**；Core 永不自动产生 `Realized`。
- **事务与读一致性**：单 Store 增量 undo log、RYOW、`delete_batch`、失败/回滚零残留；`Revision` 为已提交状态有效变化计数器；事务内动态解析新鲜求值且隔离共享缓存；调用者契约边界 B01–B04 见 `specs/transaction-read-consistency.md`。
- **严格删除阻断**：被任一 Scope 成员或 Relation 绑定引用的对象不可删除，返回 `Referenced` 及阻断者；`RelationOf` 绑定关系实例时阻断删除旧实例——这是 Core 正确行为，不是缺陷，L2 须自行区分历史记录与当前责任。
- **零依赖与领域无关**：`meros-core` 无外部依赖、`#![forbid(unsafe_code)]`；公开 API 不含领域词汇（AC-10）。

### 2.2 当前明确缺口（PoC 不得假装已具备）

- **无 Codec / 持久化（PoC 内存版范围）**：PoC 内存版不使用持久化；最小 Codec 已作为 M-008 独立工作包落地（[`specs/codec-and-identity.md`](../../specs/codec-and-identity.md)、`src/codec.rs`、`tests/codec.rs`，支持对象/Scope/Schema/Provenance/谱系/Revision/注册表/ID 高水位的导出与恢复），但 PoC 尚未接入真实 `.agents/` 记录与跨进程保存恢复验收，也无完整崩溃耐久提交/日志。`StoreSnapshot` 是借自当前 Store 的只读时点视图，**不是**持久化或历史重建。
- **无对象版本历史**：`update_payload` 原地替换，只保留当前载荷；要保留内容历史须由 L2 显式建模为版本对象或不可变记录，不能依赖 `Revision` 回溯旧内容。
- **无「当前有效」内建语义**：`derive()` 是「现在闭合」而非「持续维护」；删除输入不会撤回 Derived 产品；`lineage_of` 是历史点查元数据，输入实例被删后仍可能存在而 `bindings_of(已删输入)` 返回 `NotFound`。当前有效性必须由领域显式事实/关系与调用方查询规则判定。
- **无通用规则/跨 Schema 推导/真值维护**：仅同 Schema 的 `Transitive`；无否定、跨 Schema 连接、时效/失效传播、授权或执行语义。
- **无 JSON 解析、文件系统服务或 Harness 集成**：Core 不提供序列化/JSON crate；PoC B/C 的内存原型只能嵌入固定数据或手工映射真实记录，不修改 `.agents/` 工具、不引入依赖。
- **无调度器、Workflow、Agent Loop、权限系统**：人类/Agent 对等协作只以 Data/Scope/Relation/Provenance 表达领域模型；角色名与关系不授予权限。

## 3. PoC A · Knowledge & Evidence（知识、证据与引用）

### 3.1 领域对象模型（全部为 L2 示例类型）

仅在示例/原型文件内定义 Rust 载荷类型，不进入 `meros-core`：

| 领域概念 | Core 表达 | 说明 |
| --- | --- | --- |
| 论文 `Paper { title, year }` | Data 对象（L2 类型键 `knowledge.paper`） | 可替换载荷版本，身份不变 |
| 观点 `Claim { text, version }` | Data 对象（`knowledge.claim`） | 观点文本可经 `update_payload` 修订 |
| 证据 `Evidence { label }` | Data 对象（`knowledge.evidence`） | 观察数据，示例以 `Observed` 写入 |
| 主题 / 项目 | 显式 Scope，可嵌套、交集、可达查询 | 只表达逻辑包含，不表达权限/顺序 |
| `knowledge.cites`（`citing`, `cited`） | Relation Schema，两角色各 ExactlyOne | **直接引用**关系，不加 `Transitive` 注记、不推导 |
| `knowledge.citation_reachable`（`from`, `to`） | Relation Schema，两角色各 ExactlyOne | 传递可达/祖先关系；每条直接引用同时写入其 Declared 基础边，显式 `Transitive(from, to)` 注记后由 `derive()` 产间接可达闭包 |
| `knowledge.asserts`（`paper`, `claim`） | Relation Schema | 论文提出/断言观点，不推导 |
| `knowledge.supports` / `knowledge.rebuts`（`evidence`, `claim`） | Relation Schema | 同一证据可支持一个观点并反驳另一个；Core 不裁决真伪 |

说明：论文 A 直接引用 B、B 直接引用 C 并不意味着 A 直接引用 C，因此直接引用事实与传递可达闭包必须分属两个 Schema；Derived 可达产品不称为直接引用。无 Workflow、Task、Actor、Scheduler、Agent Loop 依赖；没有 Core 枚举改动。

### 3.2 真实场景步骤

1. **建模与录入**：5 篇论文（2018–2022 的直接引用链）、4 个观点、4 份证据，建立直接引用与对应可达基础边、断言、支持与反驳关系；建立主题 Scope 与项目 Scope。
2. **查询组合**：递归 `reachable`；主题交集；按类型筛选 + `RoleJoin` 连接论文与断言观点；按角色反查断言与证据关系；按 `bindings_of` 读取端点。
3. **版本更新**：`update_payload` 修订观点（v1→v2，来源标记随载荷替换为 `Observed`），断言验证对象身份、外部关系与类型键不变，Revision 恰好 +1。
4. **显式推导**：`declare_algebra` 仅对 `knowledge.citation_reachable` 注记 `Transitive { r_from: "from", r_to: "to" }`；`knowledge.cites` 保持为直接引用、不加注记。每条直接引用同时写入 `cites` 事实与 `citation_reachable` 的 Declared 基础边；`derive()` 仅产 6 条 Derived 可达产品，逐条断言 `provenance=Derived`、`lineage_of` 规则/输入数/谱系复合/`produced_at`；`cites` 的 4 条 Declared 直接引用不因推导增加（Derived 为 0），`ASSERTS`/`SUPPORTS`/`REBUTS` 也未注记、不产生产品。
5. **事务多对象原子变更**：一个事务内新增论文/观点/证据、更新既有观点、插入直接引用及其可达基础边/断言/支持/反驳关系、加入 Scope 成员，并在事务内 `derive()`（4 条新产品）——验证 RYOW、提交前 Revision 不变、提交整笔只 +1；另演示失败事务因引用不存在对象整笔回滚、零残留、Revision 与 Derived 数量不变。
6. **历史/当前区分**：用一次 Transaction 删除 `alice → bob` 的两条基础事实：`cites` 直接引用与 `citation_reachable` Declared 基础边（保持 Revision 单次 +1）。断言：当前 Declared 直接引用只剩 4 条、当前 Declared 可达基础边也只剩 4 条，且 `find_equivalent` 在两者中都找不到该边；历史 Derived 可达产品仍 10 条（`citation_reachable` 总 14 条）、依赖已删边的产品与谱系仍在，且 `carol → bob` 产品的谱系输入包含被删的 `citation_reachable` 基础边 id（已不存在的实例 id）；仅沿当前 Declared 可达基础边计算的调用方闭包从 `alice` 出发为空、`carol` 仅到 `alice`（按当前数据 `bob` 仅到 `eve`、`dave` 到 `carol` 与 `alice`）；在含历史 Derived 的当前存储事实上重跑 `derive()` 返回 0（无撤回/已闭合）。明确：**历史 Derived 可达不是当前有效直接引用或当前有效事实**，当前有效性须由显式当前事实/规则判定。

### 3.3 已落地内存版原型与实测证据

文件：[`crates/meros-core/examples/poc_knowledge.rs`](../../crates/meros-core/examples/poc_knowledge.rs)。只使用 `meros_core` 公开 API（`Store`、`RoleTarget`、`Multiplicity`、`Provenance`、`AlgebraicAnnotation`、`RoleJoinExt`、`ObjectId`、`MerosError` 等），零外部依赖，不依赖 Codec。

实测命令（基线 `9ebe36c`，2026-12-14）：

```sh
cargo run --locked -q -p meros-core --example poc_knowledge
```

实测输出（逐字）：

```text
── PoC A Knowledge & Evidence（内存版）
   初始：5 篇论文 / 4 个观点 / 4 份证据；4 条直接引用（cites）并同步为 4 条 citation_reachable Declared 基础边；项目可达 15 个对象，主题交集 3 个对象
   版本更新：c_closure v1→v2，provenance=observed，论文 Bounded Transitive Closure for Evidence Graphs 的断言关系保持
   derive：cites 仍 4 条 Declared 直接引用（不推导）；citation_reachable 新增 6 条 Derived 可达，provenance=derived，lineage 输入 2 条，规则 Transitive(from→to)，produced_at=44
   事务提交：新增 1 篇论文/1 个观点/1 份证据 + 更新 + 成员 + derive 4 条；整笔 Revision +1，项目可达 18 个对象
   回滚：失败事务零残留（论文数 6，citation_reachable Derived 仍 10 条）
   历史/当前：同一事务删除 alice→bob 的 cites 直接引用与 citation_reachable Declared 基础边；当前 Declared 直接引用 4 条、当前 Declared 可达基础边 4 条，历史 Derived 可达仍 10 条（citation_reachable 总 14）；当前 base 可达 alice=0、carol=1；重跑 derive=0；历史 Derived ≠ 当前有效
poc_knowledge: all assertions passed
```

### 3.4 验收断言清单

- [x] 只用公开 API；零外部依赖；不触碰 `src/`；无领域类型进入 Core。
- [x] 论文/观点/证据/直接引用/可达/支持/反驳 Schema 与 Scope 组织、查询组合。
- [x] `update_payload` 版本更新：身份/引用保持、来源标记替换、Revision +1。
- [x] 直接引用 `knowledge.cites` 保持 Declared 直接事实、不注记 `Transitive`、不因 `derive()` 增加；传递可达 `knowledge.citation_reachable` 显式 `Transitive(from, to)` 注记 + `derive()` 产间接可达闭包；每产品 `Derived`、谱系与 `produced_at`；非注记 Schema 不推导。
- [x] 事务内多对象写入 + `derive()` + 提交单次 Revision 推进；失败事务回滚零残留。
- [x] 同一事务删除 `cites` 直接引用与 `citation_reachable` Declared 基础边后，历史 Derived 可达仍在、谱系输入保留已删可达基础边 id、当前 Declared 查询不含已删边、当前 base 闭包与历史 Derived 明确分离、重跑 `derive()=0`。
- [ ] 保存/恢复到新进程（对象、关系、Scope、Provenance、谱系、Revision、注册表、ID 高水位）——**待接入已落地 M-008 Codec 后验收**（阶段 5）。

### 3.5 能力覆盖与缺口

- **覆盖**：对象/关系/Scope 建模、版本替换、查询组合、显式推导与谱系、事务原子性、历史/当前契约边界、错误路径回滚。
- **缺口**：无持久化/Codec；无对象历史版本存储（当前只有载荷替换）；无内建「当前有效」查询（须调用方以 Declared/显式有效性事实组合）；无跨 Schema 规则；无全文检索/论文元数据查询（属上层）；无稳定跨 Store ID。

## 4. PoC B · Collaborative World（人类与 Agent 对等协作）

> 本节为**计划与验收设计**；内存版原型已落地为 [`crates/meros-core/examples/poc_collab.rs`](../../crates/meros-core/examples/poc_collab.rs)（见 §4.7 实测证据）。不修改 `.agents/` 任何工具、Schema 或记录。

### 4.1 真实数据来源：直接使用 `.agents/` 现有记录

PoC B 不复造一套假任务数据，而是以仓库现有 Harness 记录为真实输入：

| 真实来源 | 内容 | L2 映射（示例） |
| --- | --- | --- |
| `.agents/schemas/{task,result,evidence,handoff}.schema.json` | 四份 v1 记录的字段与状态约束 | 领域 Schema/校验规则的来源；不作为 Core 依赖 |
| `.agents/protocols/examples/task.json` | 任务 `scope-direct-members` 的目标、读写路径、约束、依赖 `scope-membership-semantics`、验收与 check_ids | Task Data + `depends_on`/`allows_read`/`allows_write`/`requires_check` 关系；路径所有权 Scope |
| `.agents/protocols/examples/result.json`、`evidence.json` | `in-progress` 结果、改动路径、决策、三项检查证据（`format` passed、`check-core` failed、`test-core` not-run）及 `changes-requested` 审查发现 | Result/Review/CheckEvidence 对象与状态关系；证据状态组合校验 |
| `.agents/protocols/examples/handoff.json` | 同一任务的完整交接：workspace 分支/HEAD/source/pending、next_steps、blockers | Handoff 与工作区状态对象；可恢复交接记录 |
| `.agents/protocols/examples/invalid-evidence.json`、`invalid-not-run-evidence.json` | 非法证据组合（passed+非零退出码、not-run+退出码） | 负例输入：证明 L2 校验不能把非法证据静默接纳 |
| `.agents/protocols/collaboration.md` | 记录语义、状态与证据约束、交接恢复步骤 | 领域规则与场景步骤说明 |
| `.agents/knowledge/README.md` | 已复现缺陷、Stage A/Stage B 结论（如 M-007 `derive()` 落地要点、缓存污染结案、§4 #6 历史/当前分配观察） | 作为真实项目历史知识/决策记录，手工映射为知识/证据条目；Markdown 非机器权威记录，仅固定摘录 |
| `.agents/checks/registry.toml` | check ID 与命令参数 | 证据的 check_id 引用对象 |

### 4.2 内存原型读取边界（不引入依赖、不改 Harness）

- `meros-core` 保持零外部依赖，**不引入 serde_json 等 JSON 解析依赖**，也不修改 `.agents/tools/uah` 或现有 Schema/示例。
- PoC B 内存版原型（后续独立 example/验证文件，具体路径待维护者确认）采用**固定嵌入数据或手工映射**：把上述真实 JSON/README 内容按字段原样映射为 Rust 常量/记录快照，并注明来源文件与基线提交；如需读取文件，仅用 `std::fs` 读取仓库内受信任固定记录并做最小手写映射，不承诺通用 JSON 解析或 Schema 验证器。记录变动时以固定快照/基线为准，避免原型随文档漂移。
- 负例 `invalid-*.json` 可作为 L2 验证规则的反面样本（在映射/校验层拒绝），不假装 Core 负责 JSON Schema 校验。
- 未来若需要真实 Harness 集成，应在 Core 之外的独立 L2/适配层设计，并复用现有 UAH 校验而非重写 Harness；不纳入 M-009 当前范围。

### 4.3 领域对象模型（L2 示例，非 Core 枚举）

- **Actor**：单一 `Actor { handle, kind: Human | Agent }` Data 类型，人类与 Agent 同属一种 Data 对象、同一身份空间；`kind` 只是载荷字段，Core 不区分，也不因角色名/成员关系授予权限（Authority Separation）。
- **Task / Result / Review / CheckEvidence**：Task 含目标、验收、check_ids；Result 含状态、改动路径、决策；Review 含批准/要求改动与发现；CheckEvidence 含 check_id、状态（passed/failed/not-run）与 argv/exit_code/reason。均以 L2 Data 对象 + 显式关系表达。
- **InteractionRequest / Decision**：任何 Actor（人或 Agent）都可发起请求（邀请、澄清、审批）并由任何 Actor 响应；双向关系对称，不预设 Agent 只能应答或人类只能审批。响应须绑定目标对象/版本，不阻塞线程、不代表外部副作用完成。
- **Assignment（责任）**：`actor` 与 `task` 的关系实例或独立对象；历史分配保留为不可变记录。**当前责任**由显式规则/事实判定（例如 `supersedes`/`handoff_from` 链末端、或显式 `current_assignment` 关系指向最新责任），不靠删除历史。
- **Offline/Recovery**：主体离线不是删除其记录；以显式观察关系或上层状态表达“当前不在线/等待输入”；恢复时查询当前责任、历史分配、未决请求与交接记录。持久化保存/恢复最终依赖 Codec；内存版先验证“不操作期间其他主体继续变更，原主体回来后读到正确当前/历史区分”。

### 4.4 场景步骤（计划）

1. **载入真实记录**：把 `task/result/evidence/handoff` 示例及负例证据手工映射进 Store，按 `task_id` 关联；建立 Actor（如维护者 Human、开发 Agent、研究 Agent）。
2. **共享协作世界**：以 Scope 组织项目、任务、读/写范围；写入范围冲突可由“文件/路径对象被多个任务同时声明写”查询发现（仅提示/领域规则，不是授权机制）。
3. **证据与审查**：映射 `failed`/`not-run` 证据与 `changes-requested` 审查；断言查询能列出未通过检查与待处理发现；非法证据组合在 L2 校验层被拒绝。
4. **双向请求**：人类向 Agent 发出任务邀请/审查请求，Agent 也可向人类提出澄清或新任务建议；拒绝/接受均记录为事实关系，不假设人类与 Agent 的执行方式相同。
5. **责任变更与历史分配**：任务从 Actor A 交接给 Actor B：在同一事务中新插入 Assignment B、记录 `supersedes`/`handoff_from` 指向历史 Assignment A（旧实例作为对象被新关系以 `RelationOf` 绑定）、更新/新增当前责任事实，并把相关请求/证据重新关联。验证旧 Assignment 因历史引用**不能被删除**时返回 `Referenced` 是正确契约，而不是试图删除旧记录；当前责任查询只返回新责任，历史分配查询仍返回旧责任及链条。不得把这种严格阻断误判为 Core 缺陷。
6. **主体离线与恢复**：Actor A 离线/不操作期间，Actor B 接手并产生新证据/完成审查；A 回来后按当前事实查询待办、当前责任与历史分配，看到正确区分且不会把旧责任当作当前责任；用 handoff 记录恢复工作区/下一步/阻塞项（内存重放作为逻辑验证；真实重启恢复待 Codec）。
7. **多对象原子变更**：交接 + 请求状态 + 证据登记 + 当前责任在同一 Transaction 提交；失败回滚零残留。

### 4.5 验收断言

- [x] 人类与 Agent 使用同一 Data 类型、同一关系与请求协议；双方均可发起与响应、被分配与交接、离线与恢复。
- [x] 数据直接来自 `.agents/` 固定记录快照（含正例与负例证据），映射透明且不改 Harness/不新增 JSON 依赖。
- [x] 任务依赖、读写范围、检查状态、审查发现、交接记录可查询组合。
- [x] 历史分配与当前责任分离：旧 Assignment 被历史关系引用、删除返回 `Referenced` 属预期；当前查询不含旧责任，历史查询保留旧责任及 supersedes/handoff 关系；事务化交接后仅当前责任更新。
- [x] 主体离线期间其他主体可变更；恢复查询不把历史责任/旧请求当作当前有效，不依赖 Agent Loop/Scheduler。
- [ ] 保存/恢复最终验收由落地 Codec 完成（当前内存原型仅验证进程内逻辑）。

### 4.6 能力覆盖与缺口

- **覆盖**：共享身份空间、Scope 组织、多元关系、Provenance 区分声明/观察/推导/实现、事务原子性、历史与当前查询组合、严格删除与 `RelationOf` 模式。
- **缺口**：无 JSON 解析/验证依赖（内存原型手工映射）；无 Codec/文件持久化；无执行/调度/离线检测/权限认证（属 L3，不出现在 Core）；无内建“当前责任”语义（L2 显式事实/查询规则）；无 Harness 集成适配器。

### 4.7 已落地内存版原型与实测证据

文件：[`crates/meros-core/examples/poc_collab.rs`](../../crates/meros-core/examples/poc_collab.rs)。只使用 `meros_core` 公开 API 与 std，零外部依赖，不依赖 Codec。固定嵌入的真实来源（基线 `9ebe36c`）：`.agents/protocols/examples/{task,result,evidence,handoff,invalid-evidence,invalid-not-run-evidence}.json`、`.agents/checks/registry.toml` 的真实检查参数、`.agents/knowledge/README.md` §3 #6；场景中 Actor 句柄、请求正文、第二次交接与离线状态属于 L2 场景注解，已在源码注释中区分。

实测命令与逐字输出（2026-12-14，基线 `9ebe36c`）：

```sh
cargo run --locked -q -p meros-core --example poc_collab
```

```text
── PoC B Collaborative World（内存版）
   真实记录：.agents 示例快照（基线 9ebe36c）→ 2 个任务（含 1 个依赖引用）/ 1 个结果 / 1 个审查 / 4 条检查证据；2 个非法证据负例被 L2 校验拒绝
   对等 Actor：Human maintainer 与 Agent worker 同型；请求 4 条、响应 4 条（双方各发起/响应 2 条）
   Scope：read 3 / write 2 路径；pending 2 路径与 write 范围成员一致；项目可达 34 个对象
   离线/恢复：worker 离线期间 human 接管并提交请求/证据/交接，maintainer 离线期间 worker 接管；当前责任 worker→maintainer→worker，历史链 3 级完整
   历史/当前：Declared supersedes 2 条 + Derived 传递 1 条（produced_at=80）；删除旧 Assignment A0 返回 Referenced（3 个阻断者，Core 正确契约）；当前责任由显式关系指向最新 Assignment
   回滚：失败事务零残留（Actor 2，Assignment 2，CurrentAssignment 1）
   边界：内存版仅验证进程内逻辑；跨进程保存/恢复与稳定 ID 待接入 M-008 Codec 后验收
poc_collab: all assertions passed
```

## 5. PoC C · Semantic Analysis（确定性程序与关系分析）

> 本节为**计划与验收设计**；内存版原型已落地为 [`crates/meros-core/examples/poc_analysis.rs`](../../crates/meros-core/examples/poc_analysis.rs)（见 §5.6 实测证据）。不引入解析器、编译器或外部依赖。

### 5.1 领域对象模型（L2 示例）

- **程序实体 `ProgramEntity`**：模块、类型、函数、Schema、测试目标、文档/契约条目等，使用同一 Data 类型或若干 L2 类型键，带稳定标签与文件/位置描述（载荷为确定性元数据，不含执行语义）。
- **依赖关系 `analysis.depends_on`（`dependent`, `dependency`）**：两角色 `ExactlyOne`，显式注记 `Transitive` 后 `derive()` 产生传递依赖闭包及谱系。关系实例不可变；依赖重组 = 事务内删旧边 + 建新边（或新版本实体/版本化关系对象）。
- **语义事实 `SemanticFact`**：如“模块 M 位于层 L”“公开 API 使用 `derive()`”“测试目标 T 覆盖契约 C”“Cargo 依赖为空”等确定性事实，以 Data 对象或关系实例表达，来源按实际标 `Observed`/`Declared`；需要推导的事实由显式 `Transitive` 关系产生。
- **有效性判断 `analysis.invalidated_by` / `analysis.valid_at` / 显式 `effective_fact`**：当前有效不是 Core 内建概念，而是显式事实及其关系组合。例如变更对象 `Change`（提交/规范修订/版本）通过 `invalidated_by` 关系指向被取代的语义事实/依赖边；查询“当前有效事实” = 显式有效事实中未被当前有效变更失效者，或按当前声明依赖边重算闭包，而不是直接采用历史 Derived 产品。

### 5.2 真实数据来源与确定性

- 数据取自仓库中**确定性、可复查的真实事实**：例如 `crates/meros-core/src/lib.rs` 的模块声明与 `src/` 文件、`Cargo.toml` 依赖清单、`specs/` 契约与 `tests/` 目标对应、`.agents/checks/registry.toml` 的检查入口、示例所用公开 API 等。内存版原型把选定基线的事实嵌入为固定快照（标注基线提交与抽取规则），或仅用 `std` 做确定性手工映射；不引入解析 crate，不依赖外部网络/LLM/时间/随机。
- 分析步骤确定性：相同输入与操作序列必须产生相同产品集与谱系（利用 Core 的 ObjectId 顺序/Schema 字典序确定性），可重复运行并比较结果。
- 若未来需要真实源码解析器/编译器查询，应作为 Core 之外的分析工具/适配器，而不是 Core 依赖。

### 5.3 场景步骤（计划）

1. **程序实体与依赖图建模**：录入真实仓库模块/目标/契约实体与依赖边；查询直接/间接依赖、反向影响面、按类别筛选。
2. **语义事实录入**：录入带来源的确定性事实（如公开 API 约束、依赖方向、测试覆盖）；用 Schema/目标约束拒绝类型不符事实。
3. **推导谱系**：对 `depends_on` 注记 `Transitive` 并 `derive()`，断言传递依赖闭包、每条产品 `Derived` 及 `lineage_of` 规则/输入/`produced_at`；非注记的关系不推导。
4. **重组与查询**：事务内删除/替换依赖边或新增模块实体，重新查询影响面；修改后旧 Derived 产品仍在（契约边界），因此当前依赖闭包必须基于当前声明边/显式当前有效事实查询。
5. **有效性判断**：引入变更/失效显式事实（例如某条语义事实被新版本取代：新增 `Change` 与 `invalidated_by`，不删除旧事实），验证历史事实与谱系可追溯，而“当前有效事实”查询只返回未被取代者；删除基础依赖后不把历史 Derived 当当前有效依赖。明确验证 **`derive()` 的单调闭包不能用于当前有效授权/事实判断**：Core 不撤回、不传播失效，有效性由显式事实与查询规则决定。
6. **确定性回归**：两个全新 Store 按同一序列重建，断言产品集与 `lineage_of` 完全一致。

### 5.4 验收断言

- [x] 依赖图、语义事实、推导闭包与谱系均只经 Core 原语表达，无 Core 枚举或新 crate。
- [x] 同一确定性输入序列产生相同产品集与谱系（含输入实例 id 与 `produced_at`）。
- [x] 依赖重组/删除基础边后，历史 Derived 仍在但当前有效查询不包含失效/已删基础事实支持的结论；当前有效性由额外显式事实与查询规则判定。
- [x] 失效/取代通过显式关系或新版本事实表达，旧事实及谱系可查，非静默覆盖或自动撤回。
- [ ] 保存/恢复到新进程后上述结果一致——待 Codec。

### 5.5 能力覆盖与缺口

- **覆盖**：对象/关系/Schema 建模、Scope 分类、确定性查询组合、受限传递闭包与谱系、事务重组、历史/当前分离、显式有效性事实。
- **缺口**：无内建源码解析/类型系统/构建图求解/数据流分析（属上层工具）；无自动失效传播/TMS/真值维护；无内建“当前有效”谓词；无持久化。若未来发现跨领域重复的“失效/取代”机制，按第 7 节判据评估，不先改 Core。

### 5.6 已落地内存版原型与实测证据

文件：[`crates/meros-core/examples/poc_analysis.rs`](../../crates/meros-core/examples/poc_analysis.rs)。只使用 `meros_core` 公开 API 与 std，零外部依赖，不依赖 Codec；固定嵌入基线 `9ebe36c` 的可核对仓库事实（源码模块直接依赖 12 个模块/42 条、spec→实现模块 19 条、spec→验收测试 20 条、检查注册表 11 项/13 条映射、示例公开 API 使用 12 条、零外部依赖与 7 份契约事实），不读文件、不引入解析器。约定：`analysis.depends_on` 显式 `Transitive` 推导，其余 Schema 不推导。

实测命令与逐字输出（2026-12-14，基线 `9ebe36c`）：

```sh
cargo run --locked -q -p meros-core --example poc_analysis
```

```text
── PoC C Semantic Analysis（内存版，仓库基线 9ebe36c）
   仓库事实：12 个源码模块 / 42 条直接依赖（闭包 76 对）/ 7 份 specs / 10 个测试文件 / 11 个注册检查 / 2 个示例公开 API 使用
   初始 derive：新增 34 条 Derived depends_on（关系 76 条），provenance=derived，规则 Transitive(dependent→dependency)，样本 derivation→index 谱系输入 2 条，produced_at=169
   依赖重组事务：撤销 store→index、新增 id→error，事务内 derive 新增 4 条；整笔 Revision +1；当前 Declared 直接边 42 条 / 调用方当前闭包 72 对；历史 Derived 仍 38 条（总关系 80），重跑 derive=0
   有效性/确定性：旧快照事实被 invalidated_by 取代（有效事实 4 条；标签事实 v2 保留身份）；历史 Derived ≠ 当前有效；失败事务零残留；双 Store 确定性一致（Revision 171，可达成员 55，实体 43）
   断言：483 项（双 Store 场景各 237 项 + 确定性对照 9 项）
poc_analysis: all assertions passed
```

## 6. 与 M-008 Codec 的衔接

M-009 的**内存版原型可以与 M-008 Codec 设计并行**；M-008 最小 Codec 现已落地（`BoundStore`/`StoreId`/`CodecRegistry`，契约见 [`specs/codec-and-identity.md`](../../specs/codec-and-identity.md)），但三个 PoC 仍以内存版交付，尚未接入真实 `.agents/` 运行时记录与跨进程保存恢复验收。内存版原型只验证进程内语义表达、修改/查询/重组/历史当前区分与事务/推导行为；所有涉及保存/恢复的最终验收须使用落地 Codec 在独立阶段接入并完成。

### 6.1 验收矩阵

| 验收项 | PoC A | PoC B | PoC C | 内存版现在可验证 | 依赖 Codec 后最终验证 |
| --- | --- | --- | --- | --- | --- |
| 领域建模、查询组合、Scope 组织 | 是 | 是 | 是 | 是 | 结果在恢复后保持一致 |
| `update_payload` 版本替换与引用保持 | 是 | 是（责任/任务版本） | 是（事实版本） | 是 | 恢复后身份/类型/来源/外部引用一致 |
| 多对象事务提交与回滚零残留 | 是 | 是（交接/请求/责任） | 是（依赖重组） | 是 | 已提交批次恢复等价，失败/崩溃无半成品 |
| `derive()` 闭包、谱系与 `produced_at` | 是 | 可选（依赖/历史） | 是 | 是 | 恢复后产品、谱系、Revision 一致 |
| 历史/当前区分与显式有效性判断 | 是 | 是（历史分配 vs 当前责任） | 是 | 是 | 恢复后历史与当前查询一致 |
| 进程内快照只读观察 | 是 | 是 | 是 | 是 | 不替代持久化；重启恢复另行验收 |
| 保存到持久介质并恢复到新进程 | 是 | 是（含离线/恢复） | 是 | 否 | 是：对象/Scope/Relation/Provenance/谱系/Revision/注册表/代数注记/ID 高水位与不复用 |
| 跨 Store 稳定引用与 ID 高水位 | — | 是 | — | 否 | 是：按 Codec 裁决的命名空间/ID 契约 |
| Dynamic Scope 持久化 | 可选 | 可选 | 可选 | 否 | 仅受控谓词描述可重建；任意闭包明确拒绝持久化 |
| 故障注入与恢复一致性 | — | 是 | — | 否 | 是：按耐久提交协议（持久化阶段）验证 |
| 注册表/Schema/代数注记版本迁移 | 是 | 是 | 是 | 否 | 是：版本拒绝/兼容/重建校验 |

### 6.2 内存版当前范围声明

- 内存版只使用当前公开 API 与进程内 `Store`；不序列化、不重建注册表/计数器、不声称跨进程稳定。
- PoC A/B/C 均已完成内存版原型（见 §3.3、§4.7、§5.6），均不依赖 Codec；其“保存/恢复”验收项明确标记为待 Codec，不能以重新执行构建脚本冒充恢复。
- Codec 落地后，对三个 PoC 增加统一恢复验收：保存→新进程加载→重复修改/查询/重组→对比恢复前后状态与历史/当前查询。

## 7. 共同机制提炼判据

本阶段**不建新 crate、不改 Core、不预建上层标准包**（符合 `v0.1` 封版前不建空上层 crate 与设计哲学原则 6）。先完成三个 PoC 并对照观察，之后才评估是否提炼：

1. **跨领域自然重复**：同一机制至少在两个（优先三个）PoC 的真实修改/查询/重组场景中自然出现，而非为复用而人为设计。
2. **领域无关**：不携带 Task、Actor、Paper、Claim 等领域词汇或执行/权限语义（不违反 AC-10、Authority Separation）。
3. **既有原语不足或显著复杂化**：现有 Core 原语无法表达、需要大量重复上层样板，或存在真实语义缺口；必须有可运行证据与明确收益，不是推测性抽象。
4. **可组合且不扩张执行语义**：不引入调度、执行、自动触发、通用规则引擎或真值维护；不把关系/推导结果变成授权。
5. **治理路径**：若确需改 Core 公开契约，先记录提案与反例，走 Stage A 裁决与 Stage B 实现/测试；若只是 L2 模式，也应先记录为参考应用模式而非 Core 标准。

当前值得观察的候选（**仅为观察项，不是结论或承诺**）：

- **历史/当前区分模式**：三个 PoC 都出现“保留历史记录 + 显式当前有效事实/查询规则”（A：当前基础引用 vs 历史 Derived；B：历史分配 vs 当前责任；C：历史事实 vs 当前有效事实）。需判断现有组合（`provenance_of` 过滤 + 显式有效性关系 + 调用方查询）是否已足够；若足够则留在 L2。
- **`Derived`/谱系与有效性分离**：三处都必须显式说明单调闭包不是当前有效；若反复需要相同查询辅助，可先沉淀为示例/文档模式。
- **Scope 用于组织与冲突检查**：主题/项目/读写范围/程序分类均可用 Scope；但 Scope 成员关系不授予权限，范围冲突需显式领域规则。

若后续审查发现三个 PoC 必须共享同一 Task 模型/Scheduler/Agent Loop 才能完成，或“共同机制”实质是某个应用领域的业务模型，则按 §1.2 反向验收判定失败并保持 Core 不变。

## 8. 实施顺序与证据要求

| 阶段 | 工作 | 交付/证据 | 依赖 |
| --- | --- | --- | --- |
| 0（本轮） | 本文（M-009 提议与验证计划）+ PoC A 内存版示例 | `poc_knowledge.rs` 可运行、实测输出与计数断言；不改其他文件 | 当前 Core（`9ebe36c`） |
| 1（本轮） | PoC B 内存版原型（固定 `.agents/` 记录快照/手工映射） | `poc_collab.rs` 覆盖真实 task/result/evidence/handoff 映射、人类/Agent 双向请求、交接与离线恢复、历史/当前责任断言；不改 Harness、不引入 JSON 依赖 | 当前 Core（可与 M-008 设计并行） |
| 2（本轮） | PoC C 内存版原型（确定性仓库事实） | `poc_analysis.rs` 覆盖依赖图、语义事实、`derive` 谱系、重组、显式有效性判断、确定性双 Store 回归断言 | 当前 Core（可与前两项并行） |
| 3（最小实现已落地，2026-12-14） | M-008 Codec r2 与最小实现 | [Stage A r2](stage-a-codec-and-identity.md) 五项审查条件关闭；契约登记于 [`specs/codec-and-identity.md`](../../specs/codec-and-identity.md)，实现 `src/codec.rs`，测试 `tests/codec.rs`（独立工作包） | 已完成最小实现；真实记录接入与 PoC 恢复验收见阶段 5 |
| 4 | 三 PoC 跨领域对照审查 | 反向验收结论；列出自然重复的领域无关机制；决定「不提炼 / 仅文档或 L2 模式 / 提案改 Core」；不得跳过评审直接建 crate/Core 改动 | 阶段 1–2（可先做内存对照）；阶段 3 后补恢复证据 |
| 5 | 使用落地 Codec 补全保存/恢复最终验收 | 三个 PoC 的保存→新进程恢复→修改/查询/重组一致性、ID/注册表/谱系/Revision/失败注入证据 | 阶段 3、4 |

### 证据要求

- 每个 PoC 必须提交可执行命令、实际退出状态、可读输出与断言计数；文档只写实测结果，不写未运行结论。
- 场景必须包含连续修改、查询、重组与历史/当前区分；事务路径至少覆盖成功与失败/回滚；推导路径若使用必须验证谱系/来源/历史边界。
- PoC B 必须标注所用 `.agents/` 文件的基线版本与映射边界（手工映射/固定快照），不得修改 Harness 权限或把角色文本当授权。
- PoC C 必须证明确定性（同输入同产品集与谱系）并展示历史 Derived 与当前有效判断的分离。
- 若未来需要 Core 变更：先红先契约/测试、最小影响面、验证证据按 `.agents/checks/registry.toml` 与 `meros-verify-change` 流程，并遵循 Stage A/B 治理。

## 9. 风险与明确非目标

### 9.1 风险

- **领域化漂移**：把 PoC 的 L2 模型（Task/Actor/Assignment 等）当成 Meros 标准，甚至为了三个 PoC 统一而强推单一 Task 模型/Scheduler/Agent Loop——用 §1.2 反向验收主动拦截。
- **误导性「当前有效」**：把 `Derived` 或历史谱系当作当前授权/事实；PoC 必须用删除基础边后历史 Derived 仍在的反例反复钉住契约边界（PoC A 已实测）。
- **误判 Core 删除阻断**：把被 `RelationOf` 绑定的历史 Assignment 无法删除当成 Core bug；应验证其为正确契约，并在 L2 用保留历史 + 新实例/显式当前责任表达交接。
- **依赖与边界污染**：为读 JSON 或源码给 `meros-core` 加依赖，或修改 `.agents/` 工具迎合 PoC；必须保持零依赖与 Harness 只读。
- **持久化幻觉**：把 `StoreSnapshot`、内存重建或重新执行构建当成保存/恢复；最终验收须等 Codec。
- **误读可观察状态**：把 `Revision` 当对象历史版本，或把 `update_payload` 当版本链；PoC 只使用其真实契约。
- **范围蔓延与过度设计**：把 PoC 扩展为通用知识库/工作流/编译器/权限系统；或过早提炼「共同机制」造成空 crate/冗余抽象。
- **PoC B 数据漂移**：`.agents/` 仍在演进；使用固定基线快照并注明来源，避免断言随文档变动失效。
- **PoC C 非确定性**：避免遍历顺序依赖、时间/随机/外部状态；利用 Core 确定性枚举并做双 Store 对照。

### 9.2 明确非目标

- PoC 本身不修改 `specs/` 冻结契约，不修改 Core 源码、测试、其他示例、`Cargo.toml` 或 `.agents/` Harness（M-008 Codec 作为独立工作包处理自己的契约与实现）。
- 不向 `meros-core` 引入领域枚举、固定 Task/Actor/Scheduler/Workflow/Agent Loop、权限/执行机制或外部依赖。
- 不在 M-009 内实现 Codec（M-008 独立工作包）、持久化服务、分布式/并发运行时、授权系统或 GUI/CLI。
- 不把自动真值维护、撤回、增量失效、通用规则引擎或“当前有效”内建语义加入 Core。
- 不把三个 PoC 强行统一成单一上层框架；不提前创建新 crate 或标准库式 `meros-model` 实现。

## 10. 待维护者确认事项

1. 是否确认将 M-009 正式重定义为「跨领域语义验证」并按本文三个 PoC（A Knowledge & Evidence、B Collaborative World、C Semantic Analysis）推进。
2. 本轮已按固定嵌入快照交付三个独立 example（`poc_knowledge.rs`、`poc_collab.rs`、`poc_analysis.rs`），未采用 `std::fs` 读取；请确认是否接受该载体/路径与固定快照方式作为后续 Codec 恢复验收的基础。
3. 本轮 PoC C 首版数据范围固定为 `meros-core` 模块/依赖/公开 API、七份 specs、现有 10 个测试文件与检查注册表映射；请确认是否接受该范围，或下一轮扩大到 `.agents` 工具/工作流文件。
4. 三 PoC 对照审查的时点：是否允许在 M-008 Codec 落地前先做一轮「内存版机制提炼」预审，还是等 Codec 最终验收后合并审查。
5. 若对照审查发现跨 PoC 重复模式，是否仍优先保持 L2/示例模式，仅在有明确语义缺口时进入 Stage A 裁决。
