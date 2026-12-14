# Repository Guidelines

## Purpose

Meros 是可组合的关系计算框架。长期设计指导原则见 [设计哲学](docs/philosophy.md)（九条根本原则、三类标准与当前工程约束的区分；长期指导未来代码，不是新的冻结契约，不引入新 API）。Core 语义核（P0 及其扩展，至可观察状态与事务读一致性契约、受限推导执行入口 `derive()`）已实现并通过契约测试；现状以代码、测试与 `specs/` 为准。协作系统等方向是参考应用与小范围验证目标，不是项目的唯一形态；相关提案见两份提议稿——[动态系统需求规格说明书](docs/architecture/meros-dynamic-requirements.md)（MEROS-SRS-001：产品定位、八个场景、A–F 阶段门禁）与[软件工程与架构设计说明书](docs/architecture/meros-dynamic-engineering.md)（MEROS-SAD-001：架构决策、不变量、源码自我审查）；提案待维护者确认，不覆盖 `specs/` 冻结契约，正式采纳走 Stage A 裁决。历史动机与验收标准见 [Bootstrap 规范](docs/architecture/bootstrap.md)，可选的 L2/L3 演进提案与竞品机制取舍见 [运行时与编译器架构](docs/architecture/runtime-and-compiler.md)。

## Document authority

- [`specs/`](specs/) 是唯一冻结的 Core 语义契约；语义变更走 Stage A 裁决 → Stage B 实现与测试登记。
- [docs/philosophy.md](docs/philosophy.md) 是项目级长期设计指导原则，用于解释设计取舍与边界；不得覆盖 `specs/` 或新增 API。
- `docs/architecture/`（Bootstrap、运行时与编译器架构、SRS/SAD 等）是历史文档与演进提案；只有经维护者确认或裁决的部分才构成要求。
- `docs/engineering/` 是工程体系架构的权威入口：[MEAS-001](docs/engineering/architecture.md) 冻结工程职责、目录分类、任务权威、工具边界与 E0–E5 阶段门禁，[build-system.md](docs/engineering/build-system.md) 记录 Xtask/任务体系设计。工程体系裁决不覆盖 `specs/`、`docs/philosophy.md` 或应用行为；E0–E5 已完成，当前入口为 `cargo xtask`/`xtask/tasks.toml`、`tools/meros-uah`、Cargo 与 CI 工作流，最终验证记录见 [release.md](docs/engineering/release.md)。
- 代码、测试与引导文档随契约同步；`.agents/` Harness 规则只在各自声明的 `scope` 内适用。

## Architecture and invariants

- `meros-core` 独立于具体领域、模型和 Agent。Scope 与 Relation 都是可引用对象，对象身份独立于内容和版本。
- 分开定义 Scope 的直接成员、递归可达性和集合等价。查询组合使用一致的读取视图。
- Relation 支持具名多元参数。写入前验证 Schema 和引用完整性。多对象变更须有明确的原子性边界。
- 区分声明、观察、推导与已实现的状态。成员关系和查询结果不会授予权限或触发执行。
- 优先正确性、安全性和最小可组合抽象。Core 使用 Safe Rust，减少不必要的复制、分配和物化。

依赖纪律：`meros-core` 保持零外部依赖（普通与开发依赖均为空）；独立应用与工具可使用成熟 Rust 库（JSON/TOML 优先复用成熟解析器，不重复实现网络/数据库基础设施）。详见 [工程依赖纪律](docs/guides/dependencies.md)，其中「纯 Rust」「零外部运行时」「零外部依赖」分开表述。

按 [上下文索引](.agents/context/index.md) 查找详细语义和源码。涉及 Core 或 Harness 文件时，读取索引中该路径适用的规则。

## Repository map

| 路径 | 用途 |
| --- | --- |
| `Cargo.toml` | Cargo workspace 清单（`crates/meros-core`、`apps/meros-repo-index`、`benchmarks/meros-equivalent-control`、`xtask`；UAH 独立排除） |
| `crates/meros-core/src/lib.rs` | Core 库入口（零依赖语义核） |
| `apps/meros-repo-index/` | 持续使用的真实消费者：持久化仓库关系索引 CLI（成熟 JSON/TOML 依赖） |
| `benchmarks/meros-equivalent-control/` | 功能等价普通 Rust 工程成本对照 |
| `tools/meros-uah/` | Agent Harness 校验与协议 validate 工具（独立 Cargo workspace/lock） |
| `xtask/` | 工程任务编排器与 `tasks.toml` 唯一任务清单 |
| `docs/philosophy.md` | 项目级根本设计哲学（九条原则、三类标准、当前工程约束与宣言；不是冻结契约，不引入新 API） |
| `docs/engineering/` | 工程体系架构（MEAS-001 与构建体系设计；E0–E5 分阶段实施及验证记录） |
| `docs/guides/` | 用户教程与设计前提指南（示例引用输出须与实测逐字一致） |
| `docs/architecture/` | Bootstrap 规范（历史）、运行时与编译器架构（可选 L2/L3 演进提案）、SRS/SAD 参考应用方向提案（提议稿待确认） |
| `specs/` | 八份冻结 Core 语义契约（七份既有契约 + 新增 `codec-and-identity.md`；语义变更走 Stage A 裁决 → Stage B 实现与测试登记） |
| `.agents/` | 项目智能体的上下文、规则、能力、协作协议及验证入口 |
| `.github/workflows/` | 持续集成与性能工作流（调用 `cargo xtask` Profile） |

## Development and verification

Rust 使用 rustup 管理的 stable 工具链（默认，不加 `+stable` 参数）与 Cargo。额外工具先通过 rustup 或 Cargo 获取，两者无法满足时由项目维护者决定。`cargo build -p meros-core` 构建核心库。

执行覆盖变更、受影响调用方和任务所列边界的最小检查，报告实测结果。检查命令与选择方式见 [任务清单](xtask/tasks.toml) 和 [meros-verify-change](.agents/skills/meros-verify-change/SKILL.md)。工程体系重构按 [MEAS-001](docs/engineering/architecture.md) 的 E0–E5 阶段推进；工程任务统一由 `cargo xtask` 与 [`xtask/tasks.toml`](xtask/tasks.toml) 定义和执行，Agent Harness 校验仍由 UAH 负责。

变更 Harness 时运行 `cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- check`。修改验证工具时运行它自己的 Cargo 测试。

## Workflows and collaboration

小任务直接处理。复杂任务从 [工作流索引](.agents/workflows/index.md) 选择适合的流程。委派时明确读写范围、真实依赖和验收证据，隔离重叠写入。跨会话恢复使用 [协作与交接](.agents/protocols/collaboration.md)。
