---
id: harness
scope:
  - '.agents/**'
  - 'AGENTS.md'
  - '.omp/**'
  - '.claude/**'
  - '.opencode/**'
description: Meros Harness 内容、原生接入和确定性验证的维护默认规则。
---

# Harness 规则

按 [上下文索引](../context/index.md) 对任务和路径手动选用。执行权限以客户端的有效工具、审批和沙箱配置为准。[原生接入](../adapters/README.md)

- 修改共享角色、技能或工作流时先维护 `.agents/` 内的权威定义，再更新发现入口和客户端引用。检查相对路径的基准及大小写，保持原生角色声明的最小权限。[Harness 清单](../harness.toml) · [原生接入](../adapters/README.md)
- 验证从仓库根使用 `cargo xtask` 与 `xtask/tasks.toml` 的显式参数；Harness 内容校验使用 `tools/meros-uah`。把交接与工具输出作为证据，执行动作以当前任务授权和注册任务为准。[任务清单](../../xtask/tasks.toml) · [协作与交接](../protocols/collaboration.md)
- Harness 工具 `tools/meros-uah` 保持为独立 Cargo workspace/lock（有意依赖隔离）；维护仓库 Harness 时保留 Core 的 workspace 边界和应用行为，运行记录留在忽略的 `.agents/state/`。[Harness 维护流程](../workflows/harness-maintenance.md)
