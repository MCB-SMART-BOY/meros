# Meros Harness 知识

记录已经复现、会影响后续工程判断的经验。将旧事实和复现条件一起保留。由项目维护者审查后，再把可执行要求写进规则、检查或权限配置。

## 工具链与 Cargo 目标

Meros 的发布通道由 rustup 的 `stable` 决定，且 stable 是默认工具链：cargo 命令不加 `+stable` 参数。Cargo manifest 的 `edition` 是语义版本年份。查目标时使用 `cargo metadata --no-deps --format-version 1`。虚拟 workspace 根的 `tests/` 和 `examples/` 不会成为包级目标，脚手架下的 `0 tests` 只提供编译和命令执行证据。[包清单](../../crates/meros-core/Cargo.toml)

## OpenCode 的技能发现检查

在 OpenCode 2.5.1 上，独立冷启动的 `GET /api/skill` 曾返回空列表。使用同一个本地服务，先通过 `opencode debug agents` 完成客户端初始化，再读取技能清单，确认了 `meros-verify-change` 被加载一次。这项检查依赖客户端初始化，单次冷查询不足以判定技能目录失效。[适配文档](../adapters/README.md) · [OpenCode issue](https://github.com/anomalyco/opencode/pull/63222)
