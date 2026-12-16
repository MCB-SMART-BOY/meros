---
id: core
scope:
  - 'crates/**'
  - 'Cargo.toml'
  - 'Cargo.lock'
  - 'docs/architecture/**'
  - 'docs/archive/decisions/**'
  - 'docs/proposals/**'
  - 'specs/**'
description: Meros Core 的设计、实现与验收默认规则。
---

# Core 规则

按 [上下文索引](../context/index.md) 手动选用。先从 [开发导航](../context/development.md) 核对现有接口、调用方和 Cargo 目标，再从 [架构导航](../context/architecture.md) 和 [领域导航](../context/domain.md) 定位 P0/P1 与演进边界要求。引用设计条目时标明它在当前源码和验证证据中的落实状态。

- **严守 L1/L2 边界（`AC-10`）**：`meros-core` 只承载领域无关的关系计算原语。`Task`、`Event`、`Capability`、`Resource`、`Artifact`、`Evidence`、`Constraint`、`Policy`、`Agent` 均归属 L2 语义 Schema；上层编译器、耐久运行时及外部框架（ADK / LangGraph / Temporal / OpenAI SDK 等）一律在 Core 之外通过上层模块或 Adapter 接入，绝不进入 `meros-core`。禁止为未来阶段预先铺设空 crate 或占位模块。参照 Bootstrap 第 5、8、13 节与 [演进架构](../../docs/archive/history/runtime-and-compiler.md) 第 2、13 节。
- **`Scope` 永不退化为执行 `Node`**：`Scope` 只表达逻辑集合与聚合语义，物理执行单元 `PlanStep` 属上层 L3 编译产物；严禁把执行行为、调度节点或控制流语义塞入 `Scope`。
- **持久事实与 `ContextView` 严格分离**：全局权威状态只由类型化对象、关系、版本/事件记录、Artifact 与 Evidence 表达；严禁将聊天 `messages` 或拼好的 Prompt 当作系统权威状态。详见 [Runtime 演进规则](runtime.md)。
- **Safe Rust 与成本纪律**：核心使用 Safe Rust。接口优先借用或复用已有数据，在语义需要时才复制、分配或物化集合；新增依赖、模块或公共类型必须由真实调用场景支撑。参照 Bootstrap 第 8 节。
- **契约变更与验证**：变更公开契约时，说明受影响的不变量、可观察行为与调用方；涉及写入明确验证和提交边界，涉及组合查询明确读取视图，开放设计问题记录取舍及依据（Bootstrap 第 9、10 节）。按 [Core 变更流程](../workflows/core-change.md) 和 [验证技能](../skills/meros-verify-change/SKILL.md) 选择覆盖边界和调用方的检查并报告实测结果。
