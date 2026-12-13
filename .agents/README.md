# Meros Universal Agent Harness v1.0

仓库根 [AGENTS.md](../AGENTS.md) 提供通用工程指令。按当前任务选择下面的入口。

| 需要 | 入口 |
| --- | --- |
| 定位 Meros 语义和项目规则 | [上下文索引](context/index.md)、[Core 规则](rules/core.md)、[Runtime 演进规则](rules/runtime.md)、[Harness 规则](rules/harness.md) |
| 选择功能、修复、重构、审查或研究流程 | [工作流索引](workflows/index.md) |
| 调查或委派具体职责 | [角色](roles/)、[并行研究](workflows/research.md) |
| 设计、审查和验证 Core 变更 | [项目技能](skills/)、[检查注册表](checks/registry.toml) |
| 委派、保存结果或恢复任务 | [协作协议](protocols/collaboration.md)、[JSON Schema](schemas/) |
| 接入客户端或判断有效权限 | [原生适配](adapters/README.md)、[权限声明](policies/permissions.toml) |
| 维护、回归检查和保存长期经验 | [Harness 维护](workflows/harness-maintenance.md)、[评估](evals/README.md)、[知识](knowledge/README.md) |

[harness.toml](harness.toml) 定义项目入口和组件路径。`project.entrypoint` 相对仓库根，`discovery` 和 `state` 相对此目录。各客户端使用自己的原生发现机制。

## 从仓库根验证

```sh
cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- check
cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- verify format check-core
cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- validate handoff .agents/protocols/examples/handoff.json
```

`check` 检查清单、相对引用、技能和原生角色权限。`verify` 按 ID 调用本仓库检查注册表中的参数列表。`validate` 使用本地 Schema 检查任务、结果、交接或证据记录。使用 `verify` 前确认当前工作树的检查注册表及 Cargo 配置是可信的。

## 维护

- 正式设计与语义维护在 [`docs/`](../docs/) 和 [`specs/`](../specs/)。为新资料提供按需读取的入口，更新上下文索引。
- 角色正文维护在 [`roles/`](roles/)，技能正文维护在 [`skills/`](skills/)。同步各客户端的薄入口并检查实际发现。新增可执行能力时将限定、测试和维护入口一起提交。
- 临时任务、证据和交接记录按需保存在 Git 忽略的 `state/`。不同工作树各自管理本地状态，共享记录经授权后放到双方可访问的位置。
- 将复现过的经验写入 [知识库](knowledge/README.md)。涉及权限变更或新的检查行为时，在 [评估用例](evals/README.md) 中提供可核验证据。
