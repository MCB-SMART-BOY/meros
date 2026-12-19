# 开发与验证导航

最新 stable Rust，工程工具使用 Rust。允许破坏性变更，按[贡献指南](../../CONTRIBUTING.md)核对受影响调用方和删除清单。根 [Cargo 清单](../../Cargo.toml)列出模块依赖与独立工作区。运行入口以 [xtask 任务清单](../../xtask/tasks.toml) 为准。用 `cargo xtask list` 核对实际参数与副作用。

| 正在做什么 | 最小入口 | 行为证据 |
| --- | --- | --- |
| 确认变更涉及哪些模块 | [工程分层](../../docs/engineering/architecture.md)与[兼容矩阵](../../docs/architecture/compatibility.md) | [依赖图](../../xtask/tests/dependencies.rs)、[一致性测试](../../crates/meros-conformance/tests/composition.rs) |
| 核对事务、快照、查询或 Codec | [Core 集成测试](../../crates/meros-core/tests/)、[契约索引](../../specs/README.md) | 先运行目标测试，再按需运行 `cargo xtask quick` 或 `cargo xtask verify` |
| 替换计算机制或改进性能 | [计算变更](../workflows/computation-change.md)与[基准方法](../skills/meros-benchmark/SKILL.md) | 独立模型、当前 [evidence-index](../../tools/evidence-index/README.md)、[等价对照](../../benchmarks/meros-equivalent-control/README.md)。旧 projection 原型仅用于历史复现 |
| 更新教程和示例 | [指南](../../docs/guides/getting-started.md)、[应用示例](../../crates/meros/examples/)、[Core 示例](../../crates/meros-core/examples/) | 实际运行并逐字核对引用输出。概念草图和历史记录各自标明范围 |
| 修改任务、智能体或发布流程 | [验证指南](../../docs/engineering/verification.md)、[Harness 维护](../workflows/harness-maintenance.md) | 配置错误在启动前被拒绝，完整检查和实际打包各只运行一次 |

[验证技能](../skills/meros-verify-change/SKILL.md) · [工作流](../workflows/index.md) · [历史工程演进](../../docs/archive/engineering/release.md)
