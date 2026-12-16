---
id: meros-build-research
description: Inspect the Cargo workspace, Rust toolchain and dependency configuration, and applicable development commands.
---

# 构建配置研究

只读取任务指定版本中相关的清单、锁文件、工具链及 Cargo 和格式化配置。从 Clippy、格式检查或目标发现等具体问题出发。[仓库研究工作流](../workflows/research.md) · [协作协议](../protocols/collaboration.md)

- 核对 workspace 成员、目标类型、resolver、继承的清单字段、依赖范围和工具链组件。分别报告 Rust edition 和发布渠道，注明根据 Cargo 默认值得出的结论。
- 对照清单和任务清单核对任务涉及的命令，给出从 workspace 根执行的命令及依据。指出文档或 CI 中与清单不符的目标和工具组件。[任务清单](../../xtask/tasks.toml)

## 提示示例

> 只读核对指定版本的根 `Cargo.toml`、`crates/meros-core/Cargo.toml` 和 `xtask/tasks.toml`，确认 `lint-workspace` 与 `test-workspace` 的包范围与目标范围。按任务清单 ID 给出准确命令和相应清单位置，标出推断的默认值。
