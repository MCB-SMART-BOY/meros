# Repository Guidelines

## Purpose

Meros 是可组合的关系计算框架。当前目标是用 Rust 实现 P0 内存核心，使异构对象可以通过 Scope 和 Relation 递归组合、验证和查询。完整项目要求见 [Bootstrap 规范](docs/architecture/bootstrap.md)，L2/L3 演进架构与路线图见 [运行时与编译器架构](docs/architecture/runtime-and-compiler.md)。

## Architecture and invariants

- `meros-core` 独立于具体领域、模型和 Agent。Scope 与 Relation 都是可引用对象，对象身份独立于内容和版本。
- 分开定义 Scope 的直接成员、递归可达性和集合等价。查询组合使用一致的读取视图。
- Relation 支持具名多元参数。写入前验证 Schema 和引用完整性。多对象变更须有明确的原子性边界。
- 区分声明、观察、推导与已实现的状态。成员关系和查询结果不会授予权限或触发执行。
- 优先正确性、安全性和最小可组合抽象。Core 使用 Safe Rust，减少不必要的复制、分配和物化。

按 [上下文索引](.agents/context/index.md) 查找详细语义和源码。涉及 Core 或 Harness 文件时，读取索引中该路径适用的规则。

## Repository map

| 路径 | 用途 |
| --- | --- |
| `Cargo.toml` | Cargo workspace 清单 |
| `crates/meros-core/src/lib.rs` | Core 库入口 |
| `docs/architecture/`、`specs/` | 正式设计、验收要求和语义规格 |
| `.agents/` | 项目智能体的上下文、规则、能力、协作协议及验证入口 |

## Development and verification

Rust 使用 rustup 管理的 stable 工具链（默认，不加 `+stable` 参数）与 Cargo。额外工具先通过 rustup 或 Cargo 获取，两者无法满足时由项目维护者决定。`cargo build -p meros-core` 构建核心库。

执行覆盖变更、受影响调用方和任务所列边界的最小检查，报告实测结果。检查命令与选择方式见 [检查注册表](.agents/checks/registry.toml) 和 [meros-verify-change](.agents/skills/meros-verify-change/SKILL.md)。

变更 Harness 时运行 `cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- check`。修改验证工具时运行它自己的 Cargo 测试。

## Workflows and collaboration

小任务直接处理。复杂任务从 [工作流索引](.agents/workflows/index.md) 选择适合的流程。委派时明确读写范围、真实依赖和验收证据，隔离重叠写入。跨会话恢复使用 [协作与交接](.agents/protocols/collaboration.md)。
