---
name: meros-verify-change
description: Select and run focused Meros checks and record verification evidence. Use for Rust edits, public API changes, regression fixes, Harness changes, or verification in a handoff.
---

# 验证 Meros 变更

把各项验收条件对应到实际可观察的行为。先读变更涉及的接口和直接调用方，再按条件选择检查。[上下文索引](../../context/index.md) · [Core 变更工作流](../../workflows/core-change.md)

## 从仓库根执行

在获授权的主会话或沙箱中，确认当前工作树的任务清单及 Cargo 配置可信，再按需要运行。`cargo xtask` 按 `xtask/tasks.toml` 的固定参数执行任务，`quick` 用于快速检查，`verify` 用于完整验证，`run <id>...` 按任务 ID 显式执行。[任务清单](../../../xtask/tasks.toml) · [验证角色](../../roles/meros-verify.md)

```sh
cargo xtask run format lint-workspace test-workspace
```

- `format` 核对格式，`lint-workspace` 运行 workspace 级 clippy/编译检查，`test-workspace` 运行 workspace 测试。聚焦单个 crate 时直接使用 Cargo（如 `cargo check -p meros-core`、`cargo test -p meros-core`），并在证据中记录实际命令。
- 验证具体行为时直接运行更小的 Cargo 目标，并在记录中写实际命令。比如用 `cargo test -p meros-core --lib FILTER` 跑匹配的单元测试，或用 `cargo test -p meros-core --test TARGET` 跑指定集成测试目标。将 `FILTER` 或 `TARGET` 替换为当前源码中的过滤条件或目标名。目标不明确时，用 `cargo metadata --no-deps --format-version 1` 核对。虚拟 workspace 根目录旁的 `tests/` 和 `examples/` 本身不会生成 Cargo 目标。
- Harness 改动运行 `cargo xtask run harness harness-tests docs`，按维护工作流补充受影响的案例或客户端行为验证。[Harness 维护工作流](../../workflows/harness-maintenance.md)
- 真实消费者与性能实验先用 `cargo xtask smoke --list` 和 `cargo xtask bench --list` 选择用例。参见[计算变更](../../workflows/computation-change.md)。

## 记录证据

记录关联的 check ID、实际命令、状态、已执行命令的退出状态以及可访问的证据位置。Cargo 成功但匹配到零个测试时，只报告已取得的构建证据，并标明行为仍未验证。对未运行的检查说明原因及受影响的验收条件。[协作协议](../../protocols/collaboration.md)

交给工具消费的证据按 Schema 记录 `passed`、`failed` 或 `not-run`，并从仓库根运行 `cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- validate evidence FILE`。将 `FILE` 替换为证据文件路径。[证据 Schema](../../schemas/evidence.schema.json)
