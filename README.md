# Meros

A Composable Framework for Relational Computing —— 可组合的关系计算框架。

Meros 用统一的对象（Object）、作用域（Scope）与关系（Relation）模型，组织、描述、关联、查询和分析现代计算环境中的异构对象；更高层的框架（Workflow、Compute、Agent、Knowledge 等）在其之上形成具体计算行为，而不重复实现基础模型。

完整哲学、数学基础与验收标准见 [Bootstrap 规范](docs/architecture/bootstrap.md)。工程指令和智能体能力分别从 [AGENTS.md](AGENTS.md) 与 [Harness 导航](.agents/README.md) 进入。

## 状态

P0 内存核心已实现并通过验证：统一对象身份与类型注册、Scope 集合语义与递归可达、具名多元 Relation 与 Schema 提交时验证、引用完整性删除策略、借用检查保障的查询快照。Phase 7 的六个领域验证场景（嵌套 Scope、多元资源需求、关系引用关系、依赖投影、上下文组织、知识证据）已在 `crates/meros-core/examples/poc.rs` 全部实现并通过。语义规格见 `specs/`，验收映射见 [query-and-invariants](specs/query-and-invariants.md)。持久化、索引与事务属于 P1。

## 目录结构

```text
meros/
├── AGENTS.md              # 仓库通用工程指令
├── README.md              # 本文件
├── .agents/               # 项目智能体 Harness
├── docs/                  # 项目设计与验收要求
├── Cargo.toml             # workspace 根清单
├── crates/
│   └── meros-core/        # 核心库
├── specs/                 # 正式语义规格
├── examples/              # 仓库级示例资料
└── tests/                 # 仓库级测试资料
```

## 开发

使用 rustup 管理的 Rust stable（默认工具链）与 Cargo。Cargo 清单中的 edition 使用正式年份值。`meros-core` 通过 `#![forbid(unsafe_code)]` 禁止不安全代码，且零依赖。

运行 `cargo build -p meros-core` 构建核心库，`cargo test -p meros-core` 运行测试，`cargo run -p meros-core --example poc` 运行领域验证示例。格式、静态检查、lint 与测试命令见 [检查注册表](.agents/checks/registry.toml)。虚拟 workspace 根目录下的 `examples/` 和 `tests/` 不会被 Cargo 自动注册为目标；Cargo 的自动发现以包目录为准，示例位于 `crates/meros-core/examples/`。
