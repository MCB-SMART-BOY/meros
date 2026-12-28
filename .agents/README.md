# Meros Universal Agent Harness

这里保存本仓库的任务范围、权限声明和交接格式。先从根目录读 [AGENTS.md](../AGENTS.md)，写清改哪些文件、由谁验收、哪些操作需要人作决定。若只是使用库，请回到[文档入口](../docs/README.md)。

在仓库根运行 `cargo +stable xtask run harness harness-tests` 检查配置和协议样例。看到 `check: ok` 后再看测试退出状态。它不能确认客户端已加载某个角色，也不能证明样例里的命令执行过。按下表选择需要补的证据。

| 需要 | 入口 |
| --- | --- |
| 定位 Meros 语义和项目规则 | [上下文索引](context/index.md)、[Core 规则](rules/core.md)、[Runtime 演进规则](rules/runtime.md)、[Harness 规则](rules/harness.md) |
| 选择功能、修复、重构、审查或研究流程 | [工作流索引](workflows/index.md) |
| 评审多应用共用的能力 | [工作区案例](../docs/engineering/architecture.md#用工作区检验边界)、[评审反例](evals/cases/core-review.md) |
| 核对计算替换与性能证据 | [计算变更](workflows/computation-change.md)、[基准方法](skills/meros-benchmark/SKILL.md) |
| 调查或委派具体职责 | [角色](roles/)、[并行研究](workflows/research.md) |
| 设计、审查和验证 Core 变更 | [项目技能](skills/)、[任务清单](../xtask/tasks.toml) |
| 委派、保存结果或恢复任务 | [协作协议](protocols/collaboration.md)、[JSON Schema](schemas/) |
| 接入客户端或判断有效权限 | [原生适配](adapters/README.md)、[权限声明](policies/permissions.toml) |
| 维护、回归检查和保存长期经验 | [Harness 维护](workflows/harness-maintenance.md)、[评估](evals/README.md)、[知识](knowledge/README.md) |

[harness.toml](harness.toml) 定义项目入口和组件路径。`project.entrypoint` 相对仓库根，`discovery` 和 `state` 相对此目录。各客户端使用自己的原生发现机制。

## 从仓库根验证

```sh
cargo xtask run harness harness-tests docs
```

`harness` 检查清单、引用、角色和权限声明。`harness-tests` 覆盖配置错误与交接记录的接受和拒绝。`docs` 核对文档链接。实际客户端发现和模型评审另按[评估用例](evals/README.md)记录。单独检查交接数据时可运行 `cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- validate handoff .agents/protocols/examples/handoff.json`。

工程任务由 `cargo xtask` 按[任务清单](../xtask/tasks.toml)的固定参数执行。`quick` 用于快速回归，`verify` 用于完整验证，`run <id>...` 用于显式运行任务。

## 维护

- 正式设计与语义维护在 [`docs/` 文档门户](../docs/README.md)（含放置规则）和 [`specs/`](../specs/README.md)。为新资料提供按需读取的入口，更新上下文索引。
- 角色正文维护在 [`roles/`](roles/)，技能正文维护在 [`skills/`](skills/)。同步各客户端的薄入口并检查实际发现。新增可执行能力时将限定、测试和维护入口一起提交。
- 临时任务、证据和交接记录按需保存在 Git 忽略的 `state/`。不同工作树各自管理本地状态，共享记录经授权后放到双方可访问的位置。
- 将复现过的经验写入 [知识库](knowledge/README.md)。涉及权限变更或新的检查行为时，在 [评估用例](evals/README.md) 中提供可核验证据。
