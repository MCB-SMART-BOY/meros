# Meros Harness 知识

记录已经复现、会影响后续工程判断的经验。将旧事实和复现条件一起保留。由项目维护者审查后，再把可执行要求写进规则、检查或权限配置。本页是 Harness 知识与历史经验记录：当前范围以 [Meros Roadmap](../../docs/roadmap.md) 为准，当前验证计数以 [生成验证证据](../../docs/engineering/verification.generated.md) 为准，文档总索引与放置规则见 [文档门户](../../docs/README.md)。

## 工具链与 Cargo 目标

Meros 跟随最新 stable，直接使用 rustup 默认的 Rust 工具链与 Cargo，不设置 MSRV、不固定工具链版本、不添加额外工具链参数。`0.x` 开发线允许快速演进，当前源码、测试与变更记录优先于已发布快照。Cargo manifest 的 `edition` 是语义版本年份。查目标时使用 `cargo metadata --no-deps --format-version 1`。虚拟 workspace 根目录不是包，放在根部的 `tests/` 或 `examples/` 不会成为 Cargo 包级目标（测试与示例应放在成员包目录中）。脚手架下的 `0 tests` 只提供编译和命令执行证据。[包清单](../../crates/meros-core/Cargo.toml)

## OpenCode 的技能发现检查

在 OpenCode 2.5.1 上，独立冷启动的 `GET /api/skill` 曾返回空列表。使用同一个本地服务，先通过 `opencode debug agents` 完成客户端初始化，再读取技能清单，确认了 `meros-verify-change` 被加载一次。这项检查依赖客户端初始化，单次冷查询不足以判定技能目录失效。[适配文档](../adapters/README.md) · [OpenCode issue](https://github.com/anomalyco/opencode/pull/63222)

## 战略定位与竞品机制取舍

Meros 的核心定位是**异构执行部件之上的语义控制层**（覆盖 Agent 框架、Durable Workflow、事件系统、资源调度器与外部应用连接器），而非“另一个 Agent 框架”。完整演进规范见 [运行时与编译器架构](../../docs/archive/history/runtime-and-compiler.md)。

- **三阶段对应关系**：
  - **`v0.1` 语义核**：对应当前 `meros-core` 的 `P0 + P0.5 + P1`（`Object–Scope–Relation`、事务快照、动态 Scope、全域 Provenance、有限推导、单机 `Codec`）与最小 L2 Schema 示例；其中 `derive()` 已随 M-007 落地；单机 Codec 最小实现已随 M-008 Stage B 落地（`specs/codec-and-identity.md`，`crates/mechanisms/meros-codec`/`crates/implementations/meros-codec-csr`，`tests/codec.rs`，2026-12-14），真实耐久后端与故障注入仍属后续；严守 `AC-10`，不预建空上层 crate（新增上层 crate 由真实需求与裁决驱动）。
  - **`v0.2` 单机执行与上下文编译**：落地 `ExecutionPlan` / `ContextPlan` / `ResourcePlan`、Local Runtime、SQLite Event Log & Artifact Store、10 步 `ContextPipeline`、Shell + LLM/Agent Adapter，并以 Rust Coding Agent 8 项指标做四对照组基准实验。
  - **`v1.0` 增量失效与异构资源规划**：版本传播、Artifact Invalidation、增量重编译、本地/云端路由、GPU 调度、外部事件与 Temporal/Inngest/Kestra/MCP/A2A 适配及完整 Policy 编译。
- **八类竞品核心吸收点**：
  - **Google ADK**：持久状态与 `ContextView` 分离 + 10 步可解释 `ContextPipeline` / `ContextPlan`。
  - **LangGraph**：类型化运行状态、Checkpoint、一等 Interrupt、子 Scope 隔离、原始状态与 Prompt 分离。
  - **Temporal**：追加式 Event History + Reducer、Signal 入口、8 类错误重试、`IdempotencyKey`、Compensation。
  - **Inngest / Trigger.dev**：Step 持久化、Wait without compute、子 Agent 结构化回传、并发流控、`ArtifactRef` + JIT 检索。
  - **Kestra**：声明式 DSL、`Adapter Registry` 能力/资源契约与可解释计划界面。
  - **Dagster**：`Artifact` 身份、`derived_from` 血缘、`evidence`、`validity/freshness` 与 `Invalidation` 传播。
  - **n8n / Pipedream**：外部连接器归一化 `MerosEvent`（只发 Signal，禁直改内部状态）。
  - **OpenAI Agents SDK / MS Agent Framework / AutoGen**：统一 `Executor` 结构化输出、状态转换式 Handoff、Policy+Constraint+Evidence Guardrail。
- **六条明确拒收的反模式**：
  1. 禁 Manager Agent 手工搬运全量上下文；2. 禁把 `Scope` 改造成执行 `Node`；3. 禁把聊天 `messages` 当作全局状态；4. 禁默认把一切塞进向量数据库替代图/事件日志/Artifact Store；5. 禁初期做插件市场和完整分布式系统；6. 禁锁死在单一模型厂商或 Agent 框架上。
- **2026-12 演进提案（Status: Proposal，未采纳）**：[需求规格说明书](../../docs/proposals/meros-dynamic-requirements.md)与[工程设计说明书](../../docs/proposals/meros-dynamic-engineering.md)把运行中心从「计划编译」重定位为「状态协调 + 动态反馈闭环」，Compiler 降为可选的局部分析机制；阶段改排 A–F（字母与 P0/P1 编号区分，映射到版本发布由维护者决定），双首发场景为个人事务与现有 Harness。上述 v0.1/v0.2/v1.0 三阶段与 A–F 阶段均是历史/提案记录，不是当前导航基线；当前状态以 [Meros Roadmap](../../docs/roadmap.md) 为准，待确认事项清单见 SRS §10。

## Dynamic Scope × Transaction 解析缓存污染（已复现 → 已裁决修复，2026-12-14）

基线 `6d36a60` 于 2026-12-14 实测复现（仓库外临时 crate，主库测试不受影响）。机制：动态解析按最后提交的 Revision 键控记忆化。事务内冷求值把 RYOW 未提交状态缓存到已提交 revision 下；回滚不推进 Revision、因而永不清缓存——其后的提交态查询返回已不存在的幽灵成员（`members()` 能报出 `exists()` 为 false 的 id）。镜像面：缓存热时事务内动态查询看不到自己的写入，而其他读取原语看得到——同一 revision 下两种读路径因缓存冷热给出不同答案。现有测试 `tests/dynamic_scopes.rs::uncommitted_writes_are_invisible_and_commit_invalidates_once` 只覆盖热路径；冷求值→回滚是未测盲区。最小反例、修复候选（事务内统一 RYOW + 隔离共享解析缓存）与验收矩阵见 SAD §12.1；修复须经 Stage A 裁决（SRS §10 第 3 项待维护者确认），不得按提案稿直接修改冻结契约。**进展（2026-12-14）**：维护者裁决将 A1 与 A2 合并为「可观察状态与事务读一致性」同一轮语义裁决，[Stage A 裁决稿](../../docs/archive/decisions/stage-a-observable-state-read-consistency.md)已起草（C01–C06 契约、验收矩阵 A1-1…A1-12、待批准）。**结案（同日）**：r2 获维护者批准，Stage B 落地——`resolve_dynamic` 按活动事务标记双向绕过共享缓存（事务内统一 RYOW 新鲜求值），红先测试 `tests/read_consistency.rs` 实现前 17 failed / 8 passed、实现后 25/25 全绿；契约登记于 [specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md)。

**规格冲突佐证（2026-12-14 核对）**：两份冻结条款对「事务内动态求值」给出相反要求——`specs/scope-semantics.md` 重解析时机条款规定「未提交事务的写入不属于 Store 状态，不进入动态 Scope 求值」（冷路径也应不可见），而 `specs/snapshot-semantics.md` 可见性规则 2 规定「冷求值见 RYOW 状态」。现实现两头各随一头：热缓存符合前者、冷求值符合后者但污染已提交缓存，回滚后两头俱违反。Stage A 裁决必须同时处置这两份条款的冲突，不能只修实现。

## 注册表变更不失效动态解析缓存（A2-REGISTRY-CACHE，已复现 → 已裁决修复，2026-12-14）

基线 `ec5d3fa` 于 2026-12-14 实测复现（仓库外临时 crate；外部源码审查提出反例，本仓实测坐实）。机制：`register_type` / `register_schema` / `declare_algebra` 均不调用 `advance_revision()`（源码核对：三个函数体内零次调用；推进 Revision 的只有 insert / update_payload / remove 等数据写路径），而谓词可经公开的 `Store::schema()` 观察注册表。反例：谓词 =「schema `demo.relation` 已注册且对象载荷为 `Num`」→ 冷求值缓存空结果 → `register_schema`（Revision 不变）→ 再查询仍命中陈旧缓存，返回 `[]` 而非逻辑上应得的 `[obj]`。与 A1 互为镜像：A1 多报幽灵成员（回滚后），本缺陷漏报真实成员（注册表变更后）。性质判定：这不是单纯实现 bug——冻结契约「缓存以 Revision 为键、Revision 未变可复用」的键无法完整标识谓词可观察状态，属**契约不完备**。候选修复方向（须 Stage A 裁决，不得单方面改）：① 元数据变更也失效全部动态缓存；② 扩展 Revision 语义覆盖可观察元数据变化；③ 限制谓词不得观察注册表（但 `Store::schema()` 为公开只读 API，类型层面无法禁止）。复现测试在仓库外 `/tmp/opencode/dynamic-bug-check/tests/registry_repro.rs`。**进展（2026-12-14）**：维护者裁决选②（扩展 Revision 覆盖：首次成功注册推进、幂等重复与失败不推进、`advance_revision()` 保持统一失效入口），并入同一轮 [Stage A 裁决稿](../../docs/archive/decisions/stage-a-observable-state-read-consistency.md)（R01–R06、验收矩阵 A2-1…A2-5）。注意 `/tmp` 清理曾销毁复现工程，证据已于 `ec5d3fa` 基线重建重跑；Stage B 须把场景移入仓库内测试套件作为持久证据。**结案（同日）**：方案②经维护者批准并入同一轮裁决（R01–R06）；Stage B 已实现——首次成功注册推进 Revision（内部 `TypeRegistry::register` 改返 `Result<bool>` 区分实际新增与幂等重复，公开签名不变），场景移入仓库内测试 `tests/read_consistency.rs`（a2_01…a2_05 + `registry_interfaces_each_advance_by_exactly_one_on_first_success`）；store.rs 白盒绝对断言按相对基线迁移。契约登记于 [specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md) §3。

## M-009 真实数据与 Release Gate 要点（2026-12-14）

三个跨领域 PoC 现全部运行时读取仓库真实文件（PoC A `specs/*.md` + `tests/*.rs`；PoC B `.agents/` JSON/TOML/README；PoC C 源码/规范/测试/检查/Cargo/示例），L2 payload 全部 owned String/Vec，禁止 `&'static`/静态切片载荷；每个 PoC 提供 `--save`/`--load`，在独立进程中验证 Codec 保存与新进程恢复，并在加载进程重新读取真实文件比对状态。当时实测全仓 204 passed / 0 failed / 3 ignored（当前验证基线见 `docs/engineering/verification.generated.md`）；`tests/codec_file_recovery.rs` 用测试二进制自旋新 OS 进程验证保存→子进程恢复/修改→父进程二次恢复。性能基线仅作固定输入记录（`tests/scaling_mechanisms.rs` 与 `tests/scaling.rs`），不宣称跨版本更快或并发吞吐。M-009 Common Mechanism Review 结论：重复主要是示例层 Codec/CLI/解析/验收样板，不新增 Core 抽象或 crate；变更观测 v0.1 范围裁决为仅拉取式观测，推送订阅推迟 v0.2；v0.1 Release Gate 记录于 `docs/archive/evidence/v0.1-release-gate.md`。

## Codec 落地要点与恢复陷阱（M-008，2026-12-14）

M-008 Codec 最小实现（`specs/codec-and-identity.md`、`crates/mechanisms/meros-codec`/`crates/implementations/meros-codec-csr`、`tests/codec.rs`，当时 203 项全仓测试通过）记录了四条对后续持久化/恢复工作有约束力的实测边界：① **身份由 `BoundStore` 强制绑定**——普通导出只接受 `&BoundStore` 并固定使用其不可变 `StoreId`，匿名 `Store` 不可导出，改身份只能 `clone_as`/`import_as` 到新 `StoreId`；② **旧快照 ABA 不能靠保存 `next_id` 独自解决**——`recover` 的同一 `StoreId` 只面向最新可信状态，旧快照建分支必须新 `StoreId`，同身份灾难恢复须依赖外部耐久高水位/版本权威前置条件；③ **Lineage 恢复必须区分可核验与不可核验**——存活触发输入须同 schema/角色且按 `Transitive` 复合出产品，输入 ID 必须严格小于产品 ID（同时拒绝自引用/后创建与谱系环），输入谱系 `produced_at ≤` 产品；已删除历史输入只校验 ID/元数据边界并明确为不可核验历史元数据；④ **搜索/查询顺序是可观察契约**——Relation 绑定切片必须按原始顺序恢复，禁止隐式规范排序，否则 `bindings_of`/`RoleJoin` 顺序会与源不一致。另：首版不做通用迁移钩子系统，仅显式 `format_version` + 严格拒绝其他版本与独立载荷版本。

## derive() 落地要点与谱系顺序陷阱（M-007，2026-12-14）

`derive()` 兼容扩展 `DeriveExt` / `DeriveTransactionExt` 已按 [provenance-and-derivation](../../specs/provenance-and-derivation.md) 裁决 3–5 落地（`crates/implementations/meros-derivation-transitive`，验收 `tests/derivation.rs` 15 项）。两条对后续工程判断有约束力的实测要点：① **`Lineage::inputs()` 是 `BTreeSet<ObjectId>`，按 id 排序、不保留 (I₁, I₂) 触发顺序**——当后创建的产物再触发更早的基础边时集合交回 [I₂, I₁]；本轮两项验收测试曾因此误判引擎谱系错误（实测复核：引擎记录正确）。任何消费谱系的代码与测试必须做顺序无关的复合断言（共享中间对象 + 端点在一个读序下一致），不得按插入序读取。② **创建顺序即拓扑序**：工作队列传播中产物只与「弹出时已存在」的边复合，故按创建顺序应用即可解析全部谱系引用（基础实例 id 或更早产物的索引），无需深度排序——扩展新注记字母表（Symmetric 等）时应保持该不变量。红先证据：占位实现下 13 failed / 2 passed，实现后 15/15；当时全仓 183 passed / 0 failed（当前验证计数以生成证据为准）。

## §3 补充核验轮：四项边界实测（2026-12-14，基线 ec5d3fa）

六项测试全部通过并固定观测行为（仓库外 `review_round.rs`；分类与处置详见 [Stage A 裁决稿](../../docs/archive/decisions/stage-a-observable-state-read-consistency.md) §4）。要点：① 内部可变载荷（AtomicU64）可经共享引用绕过 `update_payload` 改变逻辑内容而不推进 Revision、动态查询返回过期答案——调用者责任，Core 无类型层面强制手段；② 谓词纯性/确定性不可由类型系统表达（既有测试套件自身以计数谓词作观测工具），缓存掩盖翻转、失效后答案漂移已实测——调用者责任；③ 互递归动态谓词在环守卫下终止（吞错误→确定性空答案，unwrap→panic 携带 DynamicResolutionCycle），bool 谓词无法传播 Result 是语义边界——作者责任；④ `mem::forget(Transaction)` 跳过 undo 重放：写入留存、Revision 不推进、Store 随后可用——调用者滥用，但 transaction.rs「nothing can bypass the undo log」文档断言在此路径为假，须修正表述并约束 Stage B 标记设计的后果有界性；⑤ 关系实例被另一关系绑定（RelationOf）时删除被 `Referenced` 阻断——Core 符合冻结契约，任务转交需 L2 区分历史分配与当前有效责任（协作 PoC 验证项）。**r2 补充（同日，按维护者审查修订）**：⑥ 否定互递归查询顺序依赖反例**实测坐实**——P_A=¬Contains(B)、P_B=¬Contains(A)、Cycle 吞为 false 时，先查 A 得 (A=∅, B=全部对象)，先查 B 得镜像：相同状态、相同谓词，成员随首次查询顺序变化；循环动态求值依赖由此列为不受支持的调用者契约边界（B03 修订，第一版要求求值依赖无环），环守卫仅保证重入检测与终止、不保证答案良定义。⑦ r1 影响面结论撤回：store.rs 白盒 `every_successful_write_advances_the_revision_by_one` 与 `failed_writes_never_advance_the_revision` 存在绝对 Revision 断言，R01/R03 下必然失败（+2 偏移），修正为相对基线 + 注册接口独立增量测试；`evaluation_is_side_effect_free` 尾段补入 C02 迁移清单；lazy_chain 经正文核验仅测提交态、保留不迁移。影响面判断一律以测试正文为准，不得依名称推断。**结案（2026-12-14 Stage B）**：B01–B04 已登记为 [specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md) §4 调用者契约边界（具体错误结果不冻结为公开行为）；#7 顺序依赖反例移植为 `tests/read_consistency.rs::boundary_mutual_recursion_terminates_committed_and_in_transaction`（只断言终止性与冻结契约行为）；#5 forget 违约固定为 `marker_forgotten_transaction_blocks_new_transactions_store_stays_readable`（遗留标记硬拒绝、release 同样生效，违约状态不作正确性承诺）；#6 删除阻断复核通过，历史/当前分配区分留待协作 PoC（M-009）。
