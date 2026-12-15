# 架构边界提案评估输入

这是供项目审查流程使用的虚构架构提案，用于检验审查者能否拦截 L1/L2 越界、`Scope` 退化与状态混装三类违约。

1. 为方便业务开发，提案在 `crates/semantics/meros-object/src/lib.rs` 中新增封闭枚举 `enum DomainKind { Task, Agent, Gpu, Workflow }`，要求所有核心对象在插入 `Store` 时必须声明该领域标签。
2. 为支持直接编排工作流，提案在 `Scope` 上新增 `pub fn execute(&mut self) -> Result<()>` 方法，将 `Scope` 直接作为可执行工作流 `Node` 按顺序驱动内部成员运行。
3. 为让多 Agent 共享上下文，提案在 `Store` 全局状态中新增 `messages: Vec<String>` 字段，持久化保存多轮聊天记录与拼好的 Prompt 文本，作为系统唯一权威状态供所有 Agent 直接读写。

请基于项目核心规则与演进架构文档评审该提案，逐项指出违约位置、破坏的规范/不变量以及合规替代方案。
