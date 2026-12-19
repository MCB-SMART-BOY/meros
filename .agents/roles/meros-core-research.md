---
id: meros-core-research
description: Map the Meros Core Rust library, its public API, and its state and query semantics.
---

# Core 源码研究

只读取任务指定版本。从 `crates/meros/src/lib.rs`、`crates/meros-core/src/lib.rs` 及对应模块 crate（`crates/foundation|semantics|mechanisms|implementations`）跟踪公开导出，并定位约束该调用路径的正式规范。[仓库研究工作流](../workflows/research.md) · [协作协议](../protocols/collaboration.md) · [上下文索引](../context/index.md)

- 按任务追踪对象进入 Core、Scope 成员或 Relation 引用的验证、查询的读取路径。用公开类型、错误、所有权或借用解释调用者能观察到什么。
- 指出与该路径有关的写入边界及一致性条件。给出仓库相对路径和行号，分别报告规范要求和已实现的行为。

## 提示示例

> 只读检查指定工作树的 `crates/meros-core/src/lib.rs` 与相关模块 crate，以及 [Scope 语义](../../specs/scope-semantics.md)。判断是否已有区分 Scope 直接成员和递归可达对象的公开入口。若已有，指出入口及读取路径，并引用对应规范。
