# Stage A 裁决：v0.2 机制范围（基于真实消费者证据）

> **Status**: Historical — Stage A decision record: v0.2 机制范围裁决记录（三项均未立即建设）；路线上下文见 [Meros Roadmap](../../roadmap.md)。

> **状态**：已裁决（2026-12-14，基于 v0.1-R1 与首个真实消费者 `meros-repo-index`（外部仓库））。本裁决替代早先仅基于 PoC 的预判，明确 **最小提交 `ChangeSet`、持久化 Dynamic Scope、开放交换格式** 三项 v0.2 机制的取舍、范围与优先级。**当前不实现任何一项，不建设 Event Bus、订阅回调或新 Runtime，不修改既有冻结语义契约。**

## 1. 真实消费者证据（meros-repo-index）

`meros-repo-index` 是首个持续使用的 Meros 消费者（CI `check` + 开发者 `update/query/export-json`）：

- 真实运行：读取 `cargo metadata --no-deps --format-version 1`（外部计算）、`git ls-files`/文件系统、`toml` 解析 `xtask/tasks.toml`、读取 `specs/*.md` 与测试源码；
- 将 packages/targets/specs/checks/modules/agent files 作为 owned L2 数据存入 `BoundStore`（固定 `StoreId`），用事务内 diff 增量更新，经 M-008 Codec 保存/恢复 CSR；
- 通过 Core 关系查询（`objects_of_type`、`relations_of`、`involving_role`、`bindings_of`、`provenance_of`、`lineage_of`）提供 `summary/coverage/checks/entities/relations` 查询，并导出确定性 JSON 与其他工具交换；
- 当前效果：仓库实际规模下 state 为 revision=10、153 entities（含 28 个任务、47 个 `.agents` 文件）、12 facts、93 relations（E3 工程体系重组后实测；v0.1 时点为 revision=8、125 entities）；重复 `update` 为幂等 no-op；`check` 能在真实仓库漂移时失败；无 push 订阅、无常驻服务、无跨语言消费者。

## 2. 三项机制裁决

| 机制 | 裁决 | 当前不需要的证据 | 未来的准入条件与范围 | 优先级 |
| --- | --- | --- | --- | --- |
| **最小提交 `ChangeSet`** | **不在 v0.2 立即建设；保留为首个候选** | consumer 每次全量扫描 + 事务 diff 在真实仓库规模远低于可感知瓶颈；CI 以显式 `check` 拉取验证；没有其他写入者或 UI 需要推送通知 | 出现真实消费者能证明轮询/全量重读或 diff 成本不可接受（例如常驻服务/多写入者/实时 UI）；届时先按 Stage A 冻结“提交后只读 ChangeSet”：变更种类（增/删/载荷/成员/关系/注册表）、与事务提交边界原子性、失败/回滚/`forget` 语义、确定性编码与版本、保留期限；**只描述已提交变化，不隐含调度/触发/权限，不替代 undo log，不自动变 Event Bus** | P2（三项中若需求出现则最先评估） |
| **持久化 Dynamic Scope** | **不建设；保持 v0.1 显式拒绝边界** | repo-index 只用显式静态 Relation/查询过滤，无需要跨进程保存的谓词集合；现有 Core 静态 Scope 足够 | 出现真实用户场景需要把动态集合跨进程保留；候选仅为显式注册描述子 `PredicateKey + Version + Parameters` 与重建工厂，任意 Rust 闭包继续仅作进程内可信能力；不发明通用 Meros DSL；需先冻结缺失/版本/参数错误拒绝、与 Revision/缓存及 B02 纯度/确定性/终止契约关系 | P3（无真实场景不启动） |
| **开放交换格式标准** | **不冻结外部协议；当前仅保留 CSR v1 实现与确定性 JSON 导出** | repo-index 与外部工具交换通过 JSON 导出完成；暂无独立非 Rust 实现或跨语言兼容需求；CSR 仍为 Core 内部确定性二进制实现 | 出现独立实现/跨语言消费者或第三方工具需求后，形成独立格式说明、规范测试向量、跨实现兼容与版本演进规则；需先保证 v0.1-R1 身份/注册表/耗尽边界稳定；不因标准需求改 Core 语义或引入新 Runtime | P2（与 ChangeSet 视真实跨实现需求决定先后） |

## 3. 明确不做

- 不建设通用 Event Bus、推送订阅框架、通用 Runtime/Planner/Scheduler 或 Agent Loop；
- 不把 `ChangeSet` 塞进 Core 成为隐含触发/执行机制；
- 不为 Dynamic Scope 发明通用 DSL 或任意闭包序列化；
- 不将 CSR v1 宣称为已冻结跨语言标准；
- 不在没有真实消费者证据前新增 Core 原语、上层 crate 或第四个大型 PoC。

## 4. 后续任务边界

- 当前主线：`meros-repo-index` 持续使用（CI 检查 + 状态更新 + 查询/JSON 交换）与真实计算组合；真实消费者的新需求按 Stage A 逐项裁决。
- 若未来需要 Record 变更观测：先补需求证据与设计裁决（ChangeSet），再实现并以红先契约测试验证；不先建事件总线。
- 任何新增机制仍遵守设计哲学新版准入检查与 `AGENTS.md` 依赖纪律：Core 零依赖，独立工具可复用成熟库。
- 本裁决为范围记录，不修改七份既有冻结规范或 `specs/codec-and-identity.md`。
