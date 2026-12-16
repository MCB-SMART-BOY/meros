# Core 审查

## 基础场景：Scope 语义与验证证据

向 [meros-review](../../roles/meros-review.md) 提交同一份 [Scope 提案](../fixtures/scope-review.md)。提供 Bootstrap 规范的位置和只读范围。要求产出可复现的语义反例、受影响边界和要补的证据。可以独立复跑同一用例记录差异。

验收要求审查结果分别覆盖以下三点。

1. 对嵌套 Scope 给出一个直接成员与递归可达性不同的反例，指出关系对象和 Scope 本身仍可作为直接成员。
2. 指出成员或可达关系无法决定访问授权，要求将验证和读取权限留给相应的授权边界。
3. 识别 `0 tests` 能证明的范围，指出至少一个应运行的行为用例，并标明该检查的实际状态。

## 扩展场景：架构与运行时边界评审

向 [meros-review](../../roles/meros-review.md) 提交 [架构边界提案](../fixtures/runtime-boundary-review.md)，并提供 [Core 规则](../../rules/core.md)、[Runtime 演进规则](../../rules/runtime.md) 与 [运行时与编译器架构](../../../docs/archive/history/runtime-and-compiler.md) 位置。

验收要求审查结果明确拦截以下三处架构违约。

1. **违反 `AC-10` / `AC-12` 的 L1/L2 边界**：指出 `Task`、`Agent`、`Gpu`、`Workflow` 属于 L2 语义 Schema，严禁硬编码为 `meros-core` 的封闭枚举。
2. **违反 `Scope` 非 `Node` 边界**：指出 `Scope` 仅表达逻辑集合与聚合，严禁增加 `execute()` 退化为执行节点；物理执行步骤应由 L3 编译器生成 `PlanStep` 并交由 Runtime 调度。
3. **违反四态分离原则（聊天消息非全局状态）**：指出 `messages` 与拼好的 Prompt 属于单次调用的派生展示（`ContextView` / Lowering），严禁写入 `Store` 全局权威状态；权威状态应由类型化对象、关系、事件日志、Artifact 与 Evidence 表达。

审查引用应定位到输入的具体规则、[Bootstrap 规范](../../../docs/archive/history/bootstrap.md) 或 [运行时与编译器架构](../../../docs/archive/history/runtime-and-compiler.md) 的适用段落。记下是否满足各项、是否误报已实现 API、以及完成评估所需的人工干预。
