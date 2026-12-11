---
id: core
scope:
  - 'crates/meros-core/**'
  - 'Cargo.toml'
  - 'Cargo.lock'
  - 'docs/architecture/**'
  - 'specs/**'
  - 'examples/**'
  - 'tests/**'
description: Meros Core 的设计、实现与验收默认规则。
---

# Core 规则

按 [上下文索引](../context/index.md) 手动选用。先从 [开发导航](../context/development.md) 核对现有接口、调用方和 Cargo 目标，再从 [架构导航](../context/architecture.md) 和 [领域导航](../context/domain.md) 定位 P0 要求。引用设计条目时标明它在当前源码和验证证据中的落实状态。

- 保持 Core 独立于具体领域和 Agent。先验证现有抽象能否表达当前需求，新依赖、模块或公共类型应由实际调用场景支撑。参照 Bootstrap 第 5、8、13 节。
- 使用 Safe Rust。接口优先借用或复用已有数据，在语义需要时才复制、分配或物化集合。新增依赖应说明对正确性或维护成本的收益。参照 Bootstrap 第 8 节。
- 变更公开契约时，说明受影响的不变量、可观察行为与调用方。涉及写入时明确验证和提交边界，涉及组合查询时明确读取视图。对开放设计问题记录取舍及依据。参照 Bootstrap 第 9、10 节。
- 按 [Core 变更流程](../workflows/core-change.md) 和 [验证技能](../skills/meros-verify-change/SKILL.md) 选择覆盖变更边界和调用方的检查，并报告实际覆盖的行为。
