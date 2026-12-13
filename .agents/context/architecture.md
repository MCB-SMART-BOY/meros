# 架构导航

按决定查阅 [Bootstrap 规范](../../docs/architecture/bootstrap.md) 与 [运行时与编译器架构](../../docs/architecture/runtime-and-compiler.md) 的编号章节。

## Core 哲学与 L0/L1 基础（[Bootstrap 规范](../../docs/architecture/bootstrap.md)）

| 要判断的问题 | 权威章节 |
| --- | --- |
| 哪些信息值得显式声明，何时引入抽象 | 第 2 节 Core Philosophy、第 6 节 Avoid Redundant Abstractions |
| Core 与语义扩展、领域框架和产品的依赖方向 | 第 5 节 Architecture |
| 是否需要新依赖、模块或 crate | 第 8.4–8.7 节 |
| P0 交付范围、P1 基础设施及明确排除项 | 第 13 节 Current Implementation Scope |

## L2/L3 演进架构与分层门禁（[运行时与编译器架构](../../docs/architecture/runtime-and-compiler.md)）

| 要判断的问题 | 权威章节 |
| --- | --- |
| 战略定位、“异构执行部件之上的语义控制层”及 `v0.1 → v0.2 → v1.0` 阶段边界（含 `v0.2` 对照实验） | 第 1、17、18 节 |
| L1 `meros-core` vs L2 `meros-model` vs L3 IR/Compiler/Runtime/Context/Adapters 单向依赖与物理分包门禁 | 第 2、3、13 节 |
| 竞品机制吸收清单（ADK / LangGraph / Temporal / Inngest / Kestra / Dagster / n8n / Agent SDK）与六大反模式拒收边界 | 第 1、5–12、16 节 |

核对当前 workspace 与库目标时，查 [开发与验证导航](development.md)；涉及 `v0.2+` 编译/运行时设计或评审时，并读 [Runtime 演进规则](../rules/runtime.md)。
