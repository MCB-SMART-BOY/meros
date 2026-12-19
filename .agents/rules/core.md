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

按 [上下文索引](../context/index.md) 手动选用。先从 [开发导航](../context/development.md) 核对现有接口、调用方和 Cargo 目标，再从 [架构导航](../context/architecture.md) 和 [领域导航](../context/domain.md) 定位当前契约和应用边界。引用设计条目时标明它在当前源码和验证证据中的落实状态。

- [语义契约](../../specs/README.md)定义领域无关行为。任务、证据、文档、策略与 Agent 由应用建模。提取跨应用的通用计算时，用两个真实调用点、同一输入输出和可删除的重复逻辑说明价值，避免预建空 crate。
- [Scope](../../specs/scope-semantics.md)表示逻辑集合。保留自成员、环和同一对象加入多个集合等合法输入。执行、唯一管理归属、权限、迁移边界和生命周期由上层显式定义。
- [Runtime](runtime.md) 提供进程内执行。按[工作区案例](../../docs/engineering/architecture.md#用工作区检验边界)核对提交和恢复边界。任何调用上下文都要与持久事实分开。
- **Safe Rust 与成本纪律**：核心使用 Safe Rust。接口优先借用或复用已有数据，在语义需要时才复制、分配或物化集合；新增依赖、模块或公共类型必须由真实调用场景支撑。参照[依赖规则](../../docs/engineering/dependencies.md)。
- **契约变更与验证**：变更公开契约时，说明受影响的不变量、可观察行为与调用方；涉及写入明确验证和提交边界，涉及组合查询明确读取视图，开放设计问题记录取舍及依据。按 [Core 变更流程](../workflows/core-change.md) 和 [验证技能](../skills/meros-verify-change/SKILL.md) 选择覆盖边界和调用方的检查并报告实测结果。
