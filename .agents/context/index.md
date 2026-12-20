# Meros 上下文索引

从 [AGENTS.md](../../AGENTS.md) 进入，按任务核对证据。路径范围见每条规则的 `scope`。规则按任务手动选读，执行权限由客户端和运行环境决定。

| 任务 | 证据入口 | 流程或规则 |
| --- | --- | --- |
| 确认现状、未来方向或文档归属 | [文档门户](../../docs/README.md)、[路线图](../../docs/roadmap.md)、[设计哲学](../../docs/philosophy.md) | [研究](../workflows/research.md) |
| 设计、开发和评审时判断抽象准入、模块与跨仓职责 | [设计决策指引](architecture.md)、[工作区案例](../../docs/engineering/architecture.md#用工作区检验边界) | [Core 变更](../workflows/core-change.md)、[评审](../workflows/review.md) |
| 修改 Core、契约、查询或错误语义 | [领域与不变量](domain.md)、[开发导航](development.md) | [Core](../rules/core.md)、[Core 变更](../workflows/core-change.md) |
| 评审进程内 Runtime 或可选耐久执行提案 | [运行机制](../../docs/engineering/runtime.md)、[操作边界](../../docs/guides/operating-boundaries.md) | [Runtime](../rules/runtime.md) |
| 改计算、迁移消费者或复测开销 | [API 取舍](../../docs/engineering/api-friction.md)、[性能矩阵](../../docs/engineering/performance-matrix.md) | [计算变更](../workflows/computation-change.md)、[基准方法](../skills/meros-benchmark/SKILL.md) |
| 核对默认入口的可移植性、内存预算与回滚 | [交叉编译与固件](../../docs/engineering/facade-store.md#portable)、[堆预算与失败行为](../../docs/engineering/budgets-routes.md#heap)、[预留与拒绝后的提交](../../docs/engineering/admission-coverage.md#refusal) | [依赖选择](../../docs/engineering/dependencies.md)、[变更验证](../skills/meros-verify-change/SKILL.md) |
| 复核独立程序交付的证据，比较局部补跑与完整重跑 | [Store 消费者](../../docs/engineering/facade-store.md#consumer)、[查询引擎与调用路径](../../docs/engineering/budgets-routes.md#routes)、[检查漏登](../../docs/engineering/admission-coverage.md#discovery)、[扩大补跑范围](../../docs/engineering/admission-coverage.md#refresh) | [变更验证](../skills/meros-verify-change/SKILL.md) |
| 教程、示例、构建、测试或发布 | [开发导航](development.md)、[验证指南](../../docs/engineering/verification.md) | [贡献指南](../../CONTRIBUTING.md) |
| 更改 Harness、分派、交接或客户端适配 | [Harness](../README.md)、[协作协议](../protocols/collaboration.md) | [Harness 规则](../rules/harness.md)、[维护流程](../workflows/harness-maintenance.md) |
