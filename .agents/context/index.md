# Meros 上下文索引

从根 [AGENTS.md](../../AGENTS.md) 进入，按任务及涉及的路径选读证据和规则。设计要求查正式项目文档，实现现状查源码、Cargo 清单与实测结果。

| 任务或路径 | 证据入口 | 规则 |
| --- | --- | --- |
| 判断 Core 边界、依赖方向或 P0 范围 | [架构导航](architecture.md) | [Core](../rules/core.md) |
| 设计或审查 Object、Scope、Relation、Schema 或 Query，修改 `docs/architecture/`、`specs/` 中的 Core 语义 | [领域与不变量导航](domain.md) | [Core](../rules/core.md) |
| 核对 `crates/meros-core/` 源码、workspace 清单、真实 Cargo 目标或 Core 验收证据 | [开发与验证导航](development.md) | [Core](../rules/core.md) |
| 分派、交接或维护 Harness，涉及 `.agents/`、根 `AGENTS.md`、`.omp/`、`.claude/`、`.opencode/` | [Harness 导航](../README.md)、[协作与交接](../protocols/collaboration.md) | [Harness](../rules/harness.md) |

各规则的 YAML `scope` 列出相对仓库根的路径，由人或 Agent 按任务手动选读。跨两类任务时同时选读，实际权限由客户端和运行环境决定。
