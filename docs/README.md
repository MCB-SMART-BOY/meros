# Meros 文档门户

本页回答三个问题：**某类文档应该放在哪里、哪些文档现在有效、不同读者应该从哪里开始。** 长期设计原则见 [设计哲学](philosophy.md)，当前操作边界见 [操作边界指南](guides/operating-boundaries.md)，当前工程体系见 [工程架构](engineering/architecture.md)。

## 1. 权威层级与状态标记

| 层级 | 位置 | 约束力 | 何时读 |
| --- | --- | --- | --- |
| 冻结 Core 语义 | [`specs/`](../specs/README.md) | **唯一语义权威**；语义变更走 Stage A 裁决 → Stage B 实现与测试登记 | 改公开 API、写验收测试、判断可观察行为前 |
| 长期设计指导 | [philosophy.md](philosophy.md) | 指导未来设计；不是冻结契约，不引入新 API | 做设计取舍、判断抽象边界前 |
| 当前范围与计划 | [roadmap.md](roadmap.md) | 唯一路线图入口；只用 `Current` / `Next` / `Conditional` / `Archive` 四个分区 | 判断某能力是否已支持、是否值得做、文档状态时 |
| 当前工程与架构 | [engineering/](engineering/architecture.md)、[architecture/](architecture/mmas-001-modular-architecture.md)、[guides/](guides/operating-boundaries.md) | 反映当前实现与流程；不覆盖 `specs/` | 使用、集成、替换、验证前 |
| 发布记录与法律 | [releases/](releases/v0.3.md)、[legal/](legal/trademark.md) | 时点发布事实与项目政策 | 升级、发布、合规与贡献前 |
| 待审查提案 | [proposals/](proposals/meros-dynamic-requirements.md) | **不构成当前要求**；待维护者确认或 Stage A 裁决 | 评估参考应用与远期方向时 |
| 历史与归档 | [archive/](archive/README.md) | 保留时点证据与动机；不构成当前要求 | 追溯设计原因、评审过程与历史证据时 |
| 代码与工具文档 | [`crates/`](../crates/meros/README.md)、[`tools/`](../tools/projection-prototype/README.md)、[`benchmarks/`](../benchmarks/meros-equivalent-control/README.md) | 描述对应组件；组件契约仍以 `specs/` 为准 | 使用或维护具体 crate/tool 时 |
| Agent Harness | [`../AGENTS.md`](../AGENTS.md)、[`.agents/`](../.agents/README.md) | 仅在其声明的 scope 与适用条件下有效 | 自动化协作、角色与工作流任务时 |

**文档生命周期**：`docs/guides/`、`docs/engineering/`、`docs/releases/`、`docs/legal/`、[root README](../README.md) 和 [CONTRIBUTING.md](../CONTRIBUTING.md) 默认就是当前、可直接阅读的文档，不再每篇重复写状态横幅。需要提醒生命周期的文档使用明确标记：

- **Proposal**：待审查、未被采纳的候选方向；正文中的 MUST/SHOULD、阶段与接口不是当前 API。
- **Historical**：时点决策或验证记录；保留过程与证据，不随当前实现更新。
- **Archive**：已归档的工程、PoC 或消费者材料；只读保存，不恢复为活跃文档。
- **Current**：需要与历史/提案明确区分的当前规范可使用；普通当前文档默认有效，无需额外横幅，也不在文首写“路线见 Roadmap”之类的模板化套话。

> `Meros Roadmap` 的四个分区是**计划状态**（`Current` / `Next` / `Conditional` / `Archive`）；文档生命周期标记用于解释某份文档是否仍可依赖。两者含义不同，`specs/` 中的冻结契约不使用状态行，始终是当前语义权威。

## 2. 按读者开始

| 读者 / 目标 | 推荐顺序 |
| --- | --- |
| 第一次了解 Meros | [根 README](../README.md) → [操作边界指南](guides/operating-boundaries.md) → [Getting Started](guides/getting-started.md) → [`meros` crate README](../crates/meros/README.md) |
| 应用开发者：建模、查询与更新 | [Getting Started](guides/getting-started.md) → [关系建模教程](guides/relation-modeling.md) → [配方集](guides/recipes.md) → [`specs/`](../specs/README.md) |
| 集成/消费者作者：持久化、并发与错误 | [操作边界指南](guides/operating-boundaries.md) → [进程内执行与事务回执](engineering/runtime.md) → [API Friction](engineering/api-friction.md) → [性能矩阵](engineering/performance-matrix.md) → [projection-prototype](../tools/projection-prototype/README.md) 与 [evidence-index](../tools/evidence-index/README.md) |
| 贡献者：构建、验证、替换与发布 | [CONTRIBUTING.md](../CONTRIBUTING.md) → [工程架构](engineering/architecture.md) → [验证摘要](engineering/verification.md) → [兼容矩阵](architecture/compatibility.md) → [`specs/`](../specs/README.md) |
| Core 设计/评审者 | [设计哲学](philosophy.md) → [`specs/`](../specs/README.md) → [MMAS-001](architecture/mmas-001-modular-architecture.md) → [API Friction](engineering/api-friction.md) → [Meros Roadmap](roadmap.md) |
| 研究参考应用与远期方向 | [Meros Roadmap](roadmap.md) 的 `Conditional` → [SRS-001](proposals/meros-dynamic-requirements.md) 与 [SAD-001](proposals/meros-dynamic-engineering.md)（Proposal） |
| 追溯历史与证据 | [档案索引](archive/README.md) → [archive/decisions/](archive/decisions/stage-a-codec-and-identity.md) → [archive/evidence/](archive/evidence/v0.1-release-gate.md) → [archive/history/](archive/history/bootstrap.md) |
| Agent 协作入口 | [`AGENTS.md`](../AGENTS.md) → [`.agents/README.md`](../.agents/README.md) → [`.agents/context/index.md`](../.agents/context/index.md) |

## 3. 文档地图

### 3.1 导航与指导

| 文档 | 作用 |
| --- | --- |
| [roadmap.md](roadmap.md) | 唯一权威路线图：Current / Next / Conditional / Archive，当前范围、已验证证据与条件性方向 |
| [philosophy.md](philosophy.md) | 长期设计哲学：九条原则、三类标准、分层身份、状态区分与抽象准入门禁 |
| [guides/operating-boundaries.md](guides/operating-boundaries.md) | 5 分钟了解 v0.1 支持范围、并发模型、恢复边界、错误与资源预算 |
| [guides/getting-started.md](guides/getting-started.md) | 问题驱动入门教程，与 `crates/meros-core/examples/tour.rs` 对应 |
| [guides/relation-modeling.md](guides/relation-modeling.md) | 关系建模教程：Schema、角色、基数、查询与更新模式 |
| [guides/recipes.md](guides/recipes.md) | 六个组合模式配方，与 `crates/meros-core/examples/poc.rs` 对应 |
| [guides/concepts.md](guides/concepts.md) | 设计前提、基本模型与「它不是什么」 |

### 3.2 工程与验证

| 文档 | 作用 |
| --- | --- |
| [engineering/architecture.md](engineering/architecture.md) | 工程体系职责分层、Xtask、CI、工具边界与文档组织 |
| [engineering/verification.md](engineering/verification.md) | 当前验证矩阵与检查摘要；计数以生成证据为准 |
| [engineering/verification.generated.md](engineering/verification.generated.md) | 由 `cargo xtask evidence --write` 生成的测试计数与 Crate 版本；不要手工编辑 |
| [engineering/performance-matrix.md](engineering/performance-matrix.md) | 纯 Rust 对照、对象与关系构建、闭包规划与应用、10k/100k 规模、事务和快照预算 |
| [engineering/api-friction.md](engineering/api-friction.md) | 真实消费者暴露的 API 摩擦、helper 落地状态与决策门禁 |
| [engineering/dependencies.md](engineering/dependencies.md) | 依赖纪律、工具链与纯 Rust 脚本语言约束 |

### 3.3 当前架构、发布与法律

| 文档 | 作用 |
| --- | --- |
| [architecture/mmas-001-modular-architecture.md](architecture/mmas-001-modular-architecture.md) | 模块化架构规范：标准所有权、Crate 边界、依赖 DAG、替换与符合性 |
| [architecture/compatibility.md](architecture/compatibility.md) | 标准版本、Crate SemVer、Codec 格式与能力 Profile 兼容矩阵 |
| [releases/v0.3.md](releases/v0.3.md) | v0.3.0 Runtime、增量推导与 Crate 版本矩阵 |
| [releases/v0.1.md](releases/v0.1.md) | v0.1.0 L1 语义核发布说明、冻结范围与 Crate 版本矩阵 |
| [releases/changelog.md](releases/changelog.md) | 发布变更历史与当前 Unreleased 变更记录 |
| [legal/trademark.md](legal/trademark.md) | 名称、商标与官方符合性标识使用政策 |
| [根 README](../README.md) | 产品定位、具体示例、快速开始、文档入口与许可证 |
| [根 CONTRIBUTING.md](../CONTRIBUTING.md) | 贡献流程、workspace 布局、命令、模块契约与发布政策 |
| [`specs/README.md`](../specs/README.md) | 八份冻结规范与 12 份模块标准映射 |

> `docs/architecture/` 中保留三个 `stage-a-*.md` 最小重定向页（可观察状态与事务读一致性、Codec 与持久化身份、v0.1-R1 正确性收敛），仅因为冻结的 `specs/` 仍引用原路径；其完整内容位于 [archive/decisions/](archive/decisions/stage-a-observable-state-read-consistency.md)，不要在重定向页继续追加内容。

### 3.4 待审查提案与历史归档

| 文档 | 状态 | 作用 |
| --- | --- | --- |
| [proposals/meros-dynamic-requirements.md](proposals/meros-dynamic-requirements.md) | Proposal | MEROS-SRS-001 参考应用方向需求提议稿，待审查 |
| [proposals/meros-dynamic-engineering.md](proposals/meros-dynamic-engineering.md) | Proposal | MEROS-SAD-001 参考应用方向工程与架构提议稿，待审查 |
| [archive/README.md](archive/README.md) | Archive | 历史/归档目录索引与使用提醒 |
| [archive/decisions/](archive/decisions/stage-a-codec-and-identity.md) | Historical | Stage A 语义裁决过程与证据记录（语义以 `specs/` 为准） |
| [archive/evidence/](archive/evidence/v0.1-release-gate.md) | Historical | Release Gate、M-009 跨领域验证、等价成本对照与消费者历史证据 |
| [archive/history/](archive/history/bootstrap.md) | Historical | 原始 Bootstrap 规范与可选 L2/L3 演进架构历史提案 |
| [archive/engineering/](archive/engineering/architecture.md) | Archive | 历史工程体系记录（Stage E0–E5 / MEAS-001 / build-system / release） |
| [archive/pocs/](archive/pocs/poc_knowledge.rs) | Archive | 归档 M-009 PoC 与 plain baseline 源码 |

### 3.5 组件文档与 Harness

| 入口 | 说明 |
| --- | --- |
| [crates/meros/README.md](../crates/meros/README.md) | 官方用户入口 `meros` facade：prelude、helper、默认组合边界与示例 |
| [crates/meros-core/README.md](../crates/meros-core/README.md) | 官方默认组合与兼容 Facade；各 crate README/CHANGELOG 位于对应目录 |
| [tools/projection-prototype/README.md](../tools/projection-prototype/README.md) | 独立 L2 mcbtodo 消费者，[验证记录](../tools/projection-prototype/docs/l2-validation.md)与 [Vault 依赖策略实测](../tools/projection-prototype/docs/dependency-strategies.md) |
| [tools/evidence-index/README.md](../tools/evidence-index/README.md) | 通过当前 `meros` facade 建立 Markdown 文档与链接索引，迁移与测量记录见工具的 `docs/validation.md` |
| [tools/meros-uah/README.md](../tools/meros-uah/README.md) | Agent Harness 校验工具（独立 workspace） |
| [benchmarks/meros-equivalent-control/README.md](../benchmarks/meros-equivalent-control/README.md) | 功能等价对照与性能矩阵基准（独立 workspace） |
| [.agents/README.md](../.agents/README.md) | 声明式 Agent Harness 入口、上下文索引、规则、角色、技能与工作流 |

## 4. 放置与维护规则

1. **根目录只保留标准入口。** 根 `README.md` 面向第一次打开项目的人：一眼说明 Meros 是什么、为什么有用、一个具体可运行示例、快速开始、简短导航与许可证；`CONTRIBUTING.md`、`AGENTS.md` 与许可证/政策入口保持标准位置。当前范围/下一步、发布审计、测试计数、性能结果、完整文档地图不写进根 README，分别进入 [Meros Roadmap](roadmap.md)、[changelog](releases/changelog.md)、[engineering/](engineering/architecture.md) 或本页。
2. **按生命周期归档，而不是按写作时间堆放。** 当前架构只放 `docs/architecture/`；待审查提案放 `docs/proposals/`；已裁决过程与历史证据放 `docs/archive/decisions/` 与 `docs/archive/evidence/`；被取代的历史设计放 `docs/archive/history/` 或 `docs/archive/engineering/`。`docs/archive/` 中的文档不再随当前实现更新，只在开头保留回链与定位注记。
3. **每篇文档只有一个权威职责。** 语义唯一权威是 `specs/`；范围/优先级由 `docs/roadmap.md` 决定；测试计数与版本以 [`verification.generated.md`](engineering/verification.generated.md)（由 `cargo xtask evidence --write` 生成）为准；消费者测度只在对应工具文档记录。其他文档只链接，不复制成长段事实。
4. **发布与变更同步。** `0.x` Rust API 可随最新 stable 快速演进。调整接口时同步更新调用方、示例、测试与[变更记录](releases/changelog.md)，破坏性变更说明迁移方式。涉及冻结的 Core 语义时走 Stage A/Stage B 并更新 `specs/`。发布时按影响同步[兼容矩阵](architecture/compatibility.md)、[API Friction](engineering/api-friction.md) 与 [Meros Roadmap](roadmap.md)，保持历史记录原貌。
5. **链接与生命周期标记是检查项。** 新增或移动 Markdown 后使用相对链接；提案、归档与重定向页写明对应的生命周期标记，普通当前文档直接围绕主题写作，不需要重复“Status: Current — 路线见 Roadmap”之类的模板化横幅。运行 `cargo test --locked -q -p xtask --test docs`（或 `cargo xtask docs`）检查链接；涉及生成证据时运行 `cargo xtask evidence --check`。不要在仓库根新增另一套文档索引。
6. **纯 Rust 仓库工具纪律。** 文档构建、链接检查和发布审计使用 `cargo xtask` 等 Rust 原生工具；不新增其他语言脚本（详见 [engineering/dependencies.md](engineering/dependencies.md) 与 [`AGENTS.md`](../AGENTS.md)）。
