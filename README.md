# Meros

> **Status**: Current — 项目前门；v0.1 已验证范围、下一步、条件性方向与档案以 [Meros Roadmap](docs/roadmap.md) 为唯一权威入口。

**An Open, Modular Framework for Relational Computing —— 开放、模块化的关系计算体系。**

## 项目定位

**长期愿景**：Meros 把数据、集合、具名关系放进同一个对象身份空间，让「有什么、由什么组成、谁和谁怎么关联」都能用同一套 API 表达与查询。以统一身份、逻辑范围、显式关系及可组合的计算机制，为异构计算环境提供共同的语义基础，同时保持计算主体、执行机制与应用领域的独立性。它只提供组织与查询原语：不执行工作流、不调度资源、不调用模型——领域类型完全活在你的代码里，核心对它们一无所知。长期设计原则、三类标准与当前工程约束的区分见[设计哲学](docs/philosophy.md)；开放标准、官方默认实现与第三方可替换生态层的模块化体系、依赖 DAG、兼容矩阵与迁移记录见 [MMAS-001](docs/architecture/mmas-001-modular-architecture.md) 及 [兼容矩阵](docs/architecture/compatibility.md)。

**v0.1 已验证范围（与长期愿景分开）**：当前正式发布基线为 **v0.1.0 L1 关系语义核**（冻结，tag/release `v0.1.0`，提交 `ed4ba84`；见 [发布说明](docs/releases/v0.1.md) 与 [Meros Roadmap](docs/roadmap.md)）。验证基线 **224 passed / 0 failed / 3 ignored**（证据见 [Generated Verification Evidence](docs/engineering/verification.generated.md) 与 [工程架构](docs/engineering/architecture.md)）。具体可依赖形态是**本地、单 `Store`、默认内存实现、单写者事务、`Store`/`DefaultMerosCore` 为 `!Sync`**；CSR v1 是确定性状态快照格式（不是 WAL，也不是崩溃耐久存储后端）；不包含 Runtime、Workflow、Agent 编排、事件订阅或分布式能力。**产品承诺**是稳定本地对象身份、显式关系、可验证变更、受限推导与确定性状态快照；业务身份、权限、外部效果与运行时由应用拥有。

**官方用户入口**：从 [`meros` facade crate](crates/meros/README.md) 开始（`use meros::prelude::*;`；当前工作树通过 path 依赖本地 `crates/meros` 使用；crates.io 的 `meros 0.2.0` 归档尚未包含后续新增的 prelude/facade helpers/文档，补丁发布见 [Meros Roadmap](docs/roadmap.md) Next），你不需要先学习全部 18 个 crate；[`meros-core`](crates/meros-core/README.md) 是其下的官方默认组合与兼容 Facade，契约与实现模块可按需替换。`meros` facade 现含常用便利 helper：只读 `Query` facade 与批量读取（`get_many`/`get_many_each`）、类型/Schema 注册 helper（`SchemaBuilder`/`SchemaRole`/`Registry`）、`ContextualError` 上下文错误包装与事务内关系替换 helper（`replace_relations_involving`），均不新增 Core 语义。先读 [操作边界指南](docs/guides/operating-boundaries.md) 了解 v0.1 并发/恢复/错误/规模限制，按 [关系建模教程](docs/guides/relation-modeling.md) 建模；真实消费者暴露的 API 摩擦与 helper 落地状态见 [API Friction](docs/engineering/api-friction.md)（当前不新增 Core 抽象），性能与规模证据见 [性能矩阵](docs/engineering/performance-matrix.md)。

## 30 秒看全貌

三种内容形态共享一套 `ObjectId`（单调发放、永不复用）：

- **Data**：注册类型键 + 不透明载荷（一件任务、一份笔记）；
- **Scope**：直接成员的集合，无序、不重复；成员可以是任意种类的对象，包括其他 Scope 与 Relation；
- **Relation**：Schema 契约 + 具名角色绑定 + 来源标记（「这件任务由我负责」「这份笔记支撑那条结论」）。关系本身也是对象——可被其他关系绑定、可进入集合。

一个完整的最小程序：

```rust
use meros_core::{Multiplicity, Provenance, RoleTarget, Store};
struct Person(&'static str);
struct Task(&'static str);
fn main() -> Result<(), meros_core::MerosError> {
    let mut store = Store::new();
    store.register_type::<Person>("campus.person")?;   // 载荷类型完全活在你自己的代码里
    store.register_type::<Task>("campus.task")?;
    store.register_schema("campus.assigned_to", [
        ("task", RoleTarget::Data("campus.task".into()), Multiplicity::ExactlyOne),
        ("owner", RoleTarget::Data("campus.person".into()), Multiplicity::ExactlyOne),
    ])?;
    let me = store.insert(Person("我"), Provenance::Declared)?;   // 写路径一律显式传入来源标记（P1-3）
    let report = store.insert(Task("数据结构实验报告"), Provenance::Declared)?;
    store.insert_relation("campus.assigned_to", &[("task", report), ("owner", me)], Provenance::Declared)?;
    // 「我该做什么」：反查我以 owner 角色参与的全部实例。
    assert_eq!(store.involving_role("campus.assigned_to", "owner", me)?.count(), 1);
    Ok(())
}
```

## 它不是什么

不是 Todo 软件、工作流引擎或 AI Agent 框架；不是图数据库的简单封装、分布式资源调度器，也不是对 Kubernetes/Ray/Temporal 的 Rust 重写。API 层面的对应事实：无执行语义（成员与查询结果不授予权限、不触发任何机制）、无遍历/查询引擎（组合活在调用方）、封闭世界查询、产品 Crate 零第三方依赖 + `#![forbid(unsafe_code)]`。完整排除清单与设计前提见[《前提与计算思想》](docs/guides/concepts.md)。

## 快速开始

需要支持 edition 2024 的 stable Rust 工具链；无外部依赖。日常应用从官方 `meros` 入口开始；`meros-core` 示例用于展示底层组合与完整教程：

```sh
cargo build -p meros                      # 构建官方用户入口（默认组合）
cargo test -p meros                       # facade 测试
cargo run -p meros --example quickstart   # facade 与 prelude 快速开始
cargo run -p meros --example facade_helpers # Query/注册 helper/上下文错误/关系替换
cargo build -p meros-core                 # 构建核心库
cargo test -p meros-core                  # 全部测试（契约、集合定律穷举、状态机对拍等）
cargo run -p meros-core --example tour    # 教程程序：十节问题驱动导览
cargo run -p meros-core --example poc     # 六个领域场景：组合模式示范
```

## 按读者导航

| 你想…… | 去这里 |
| --- | --- |
| 看 v0.1 已冻结范围、下一步、条件性方向、归档文档状态与唯一权威路线图 | [Meros Roadmap](docs/roadmap.md)（Current / Next / Conditional / Archive；做计划或判断文档状态先读） |
| 开始使用 Meros（官方用户入口；无需先学习全部 18 个 crate；含 facade helpers） | [`meros` crate README](crates/meros/README.md)（`meros-core` 是其下的组合与兼容 Facade） |
| 5 分钟了解 v0.1 操作边界：单 Store/单写者/`!Sync`、并发模式、CSR/JSON 恢复与 Revision 重置、错误边界、规模与资源预算 | [操作边界指南](docs/guides/operating-boundaries.md) |
| 学关系建模：Schema/角色/RoleTarget/Multiplicity、实体与关系步骤、Query/批量读/注册/上下文错误/关系替换 helper、哪些约束留在 L2 | [关系建模教程](docs/guides/relation-modeling.md) |
| 查看真实消费者暴露的 API 摩擦、helper 落地状态与决策门禁（当前不新增 Core 抽象） | [API Friction](docs/engineering/api-friction.md) |
| 查看当前性能/规模证据、测量边界与已知风险（build+derive） | [性能矩阵](docs/engineering/performance-matrix.md) 与 [功能等价成本对照](docs/architecture/meros-equivalent-cost-comparison.md) |
| 理解项目的长期设计哲学、三类标准与当前工程约束、身份分层、Possible/Permitted/Selected/Realized、新抽象准入检查 | [设计哲学](docs/philosophy.md)（长期指导未来代码；不是冻结契约，不引入新 API） |
| 理解 Meros 的模块化体系架构：标准归属、Crate 边界、依赖 DAG、Store/Transaction 权威边界与 M1–M6 迁移 | [MMAS-001 模块化架构规范](docs/architecture/mmas-001-modular-architecture.md)（Stage M0–M6 已落地：M1–M5 完成物理模块化与初步契约，M6 完成契约完整性与真实替换验收） |
| 理解「为什么这样设计」与计算思想的前提 | [前提与计算思想](docs/guides/concepts.md) |
| 学会使用：从空 Store 到可运行程序 | [Getting Started](docs/guides/getting-started.md)（与 `examples/tour.rs` 逐节对应，输出为实测结果） |
| 看真实组合模式（工作流投影、上下文共享、证据图……） | [配方集](docs/guides/recipes.md)（与 `examples/poc.rs` 对应） |
| 查精确语义契约与不变量 | [`specs/`](specs/)（八份冻结 Core 契约）：object-model、scope-semantics、relation-semantics、query-and-invariants，以及横切层 snapshot-semantics、provenance-and-derivation、transaction-read-consistency、codec-and-identity |
| 了解设计动机的历史出处与验收标准 | [Bootstrap 规范](docs/architecture/bootstrap.md)（历史设计文档，不是现行要求） |
| 了解可选的 L2/L3 演进方向 | [运行时与编译器架构](docs/architecture/runtime-and-compiler.md)（历史演进提案：语义平面、计划编译器、耐久运行时与上下文管线是可选机制，不是 Meros 普遍必选架构或 `v0.1` 封版前提） |
| 了解参考应用方向：动态关系计算与协作系统（提议稿，待审查） | [需求规格说明书](docs/architecture/meros-dynamic-requirements.md)、[工程设计说明书](docs/architecture/meros-dynamic-engineering.md)（协作系统是参考应用之一与小范围验证方向，不是项目全部；A–F 阶段与退出门禁见 SRS §8；待确认事项见 SRS §10） |
| 了解依赖边界（Core 零依赖 vs 独立工具使用成熟库） | [工程依赖纪律](docs/guides/dependencies.md) |
| 查看独立 L2 纵向消费者验证（真实 mcbtodo Vault → Meros 投影 → JSON/CSR 恢复 → 漂移检测） | [projection-prototype](tools/projection-prototype/README.md) 与 [L2 验证记录](tools/projection-prototype/docs/l2-validation.md) |
| 查看第二个独立真实消费者（真实 docs/specs Markdown → 链接/文档关系索引 → CSR 恢复 → 查询） | [evidence-index](tools/evidence-index/README.md) |
| 参与开发 | [CONTRIBUTING.md](CONTRIBUTING.md)、[AGENTS.md](AGENTS.md) 与 [.agents/](.agents/README.md) Harness（上下文索引、规则、任务清单） |

## 当前实现

**已实现（模块化架构 + P0 及其扩展）**：Meros 已按 MMAS-001 落地为独立 Crate 体系：`meros-types`、语义模块、机制契约、官方默认实现（`meros-store-memory`/`meros-query-indexed`/`meros-derivation-transitive`/`meros-codec-csr`）、组合与兼容 Facade `meros-core`、官方用户入口 `meros` 与公共 `meros-conformance`；标准与 Crate 独立 SemVer 版本、兼容矩阵和第三方符合性套件已建立。核心语义包括：统一对象身份与类型注册；Scope 集合语义与递归可达；n 元具名角色 Relation 与提交时 Schema 校验；引用完整性删除；借用检查保障的只读查询。在此之上，受控变更（`update_payload` / `add_member` / `remove_member`）、多对象事务（`Transaction`、`delete_batch`）、时点快照与惰性组合（`StoreSnapshot`、`RoleJoin`）、动态 Scope（谓词定义成员）均已落地并各有专门契约与测试；P1-3 的全域来源标记（四变体 `Provenance`，写路径一律显式传入）、代数注记声明（`declare_algebra`，当前仅 `Transitive`）与谱系点查（`lineage_of`）也已落地；受限声明式推导由 `meros-derivation-transitive` 独立计算只读 `DerivationPlan`，经 `meros-transaction::apply_derivation_plan` 与 `insert_derived_relation` 原子写入产品与 Lineage（兼容扩展 trait 提供 `derive()` 调用）；可观察状态与事务读一致性（C01–C06 / R01–R06 / B01–B04）已由 P1-R1 裁决并落地（契约见 [`specs/transaction-read-consistency.md`](specs/transaction-read-consistency.md)，验收 `tests/read_consistency.rs`）；M-008 Codec 与持久化身份已由 Stage A r2 登记并完成实现（`StoreId`/泛型 `BoundStore<S,C>`/`ObjectRef`/`CodecRegistry`、确定性 CSR 导出与全有或全无恢复、恢复/复制/导入边界、Lineage 结构校验；契约见 [`specs/codec-and-identity.md`](specs/codec-and-identity.md)，验收 `tests/codec.rs` 与 `meros-codec-csr` 单元测试）；v0.1-R1 已关闭 `BoundStore` 身份绕过、Registry 类型一致性、计数器耗尽边界、ObjectRef 解析与 Codec 幂等/信任契约，并落地功能等价普通 Rust 对照 `benchmarks/meros-equivalent-control`（独立基准工作区）；普通消费者 `meros-repo-index` 已移出主仓库独立维护。M6 完成模块契约完整性修复：推导算法离开 Store、Codec/Query/Derivation 可按 Trait 替换并通过独立语义套件验证、Builder 按组件校验标准与 Profile、语义只读契约与模块标准补齐。**v0.1 定位边界**：`MerosCoreBuilder` 组合 Store、Query、Derivation、Codec 四个组件；Transaction 是 Store Backend 的事务会话/协调能力（`StoreTransaction`/`TransactionalStore` + `store.transactional` profile），不是独立泛型参数。v0.1 是已冻结的 L1 关系语义核；当前形态是本地单 `Store` 内存默认、单写者、`!Sync`，不包含 Runtime、Workflow、Agent 编排、事件/调度或分布式能力；CSR v1 是官方默认的内部状态快照交换格式，不是 WAL 或崩溃耐久存储。产品承诺与已验证范围见 [Meros Roadmap](docs/roadmap.md)；现状以代码、测试与 `specs/` 为准。

## 远期方向与参考应用

**v0.1 Release Gate（2026-12-14，v0.1-R1 复核通过）**：持久化最小实现、三领域真实文件/记录接入与 Codec 保存/新进程恢复、性能基线、变更观测范围裁决、持续消费者 `meros-repo-index`、功能等价成本对照、依赖纪律与当时的 MIT `LICENSE`（后续已升级为代码 MIT OR Apache-2.0 + 规范 CC-BY-4.0）均已完成并通过实测（见 [`v0.1-release-gate.md`](docs/architecture/v0.1-release-gate.md)）。**后续方向**：按真实消费者需求裁决 v0.2 机制（ChangeSet、持久化 Dynamic Scope、开放交换格式目前均未立即建设，见 [`stage-a-v0.2-mechanisms.md`](docs/architecture/stage-a-v0.2-mechanisms.md)）；完整崩溃耐久后端/故障注入、更多真实计算场景；下一步与条件性方向以 [Meros Roadmap](docs/roadmap.md) 为准，边界与依据见 [Bootstrap 规范](docs/architecture/bootstrap.md) §13（历史文档）。

近期演进可以把协作系统作为**参考应用**与小范围验证目标开展（个人事务、现有 Harness 等跨领域消费者；M-009 建议扩展为知识/证据、协作世界与语义分析等跨领域验证），但协作系统只是参考应用之一，不是项目的唯一形态；L2/L3 的运行时与计划编译路线也是可选的演进提案，不是 Meros 普遍必选架构或 `v0.1` 封版前提。相关提案均为提议稿，正式采纳与方向裁决仍以维护者确认为准（[需求规格说明书](docs/architecture/meros-dynamic-requirements.md) §8、§10；[工程设计说明书](docs/architecture/meros-dynamic-engineering.md) §15）。

## 目录结构

```text
meros/
├── AGENTS.md              # 仓库通用工程指令
├── README.md              # 本文件：项目前门
├── CONTRIBUTING.md        # 构建、验证、模块契约、替换与发布流程
├── Cargo.toml             # 虚拟 workspace 清单（共享元数据/依赖/lints）
├── rust-toolchain.toml    # stable + rustfmt/clippy 工具链、MSRV 声明
├── .cargo/config.toml     # cargo xtask 统一入口别名
├── crates/
│   ├── foundation/meros-types/
│   ├── semantics/{meros-object,meros-provenance,meros-schema,meros-scope,meros-relation}/
│   ├── mechanisms/{meros-store,meros-query,meros-transaction,meros-derivation,meros-codec}/
│   ├── implementations/{meros-store-memory,meros-query-indexed,meros-derivation-transitive,meros-codec-csr}/
│   ├── meros-core/        # 官方默认组合 Builder 与兼容 Facade
│   ├── meros-conformance/ # 公共符合性套件与替代 Store 夹具
│   └── meros/             # 官方用户入口 facade（prelude + 默认组合）
├── benchmarks/
│   └── meros-equivalent-control/ # 独立研究/基准 workspace
├── tools/
│   ├── meros-uah/         # 独立 Agent Harness 工具 workspace
│   ├── projection-prototype/ # 独立 L2 消费者 workspace（仅依赖公开 meros-core）
│   └── evidence-index/    # 独立 Markdown 知识/证据索引消费者（仅依赖公开 meros-core）
├── scripts/               # 发布源码归档审计等辅助脚本
├── xtask/                 # 简化工程任务入口（tasks.toml 唯一权威）
├── docs/
│   ├── roadmap.md         # 唯一权威路线图入口（Current / Next / Conditional / Archive）
│   ├── philosophy.md      # 根本设计哲学
│   ├── engineering/       # 当前工程架构、性能矩阵、API 摩擦跟踪与生成证据
│   ├── guides/            # 用户教程（getting-started/relation-modeling）、操作边界、前提与配方
│   ├── architecture/      # MMAS-001、历史 propos、裁决记录、兼容矩阵
│   └── archive/           # 归档的 PoC 与历史工程记录
├── specs/
│   ├── *.md               # 八份既有冻结 Core 语义契约（保留）
│   └── <module>/standard.md # 模块标准（8 项规范结构）
└── .agents/               # 声明式 Agent Harness（可选开发环境）
```

外部消费者 `meros-repo-index` 已按裁决移出主仓库独立维护。

虚拟 workspace 根目录下没有 `examples/` 或 `tests/`；Cargo 从成员包目录发现目标，精简示例位于 `crates/meros-core/examples/` 与 `crates/meros/examples/`，历史 PoC 归档在 `docs/archive/pocs/`。

## 许可证

- **源代码**（`crates/`、`xtask/`、`benchmarks/`、`tools/` 与代码示例）：**MIT OR Apache-2.0**，见 [`LICENSE-MIT`](LICENSE-MIT) 与 [`LICENSE-APACHE`](LICENSE-APACHE)。
- **标准与文档**（`specs/`、`docs/`）：**CC-BY-4.0**，署名 "Meros contributors"，见 [`specs/LICENSE`](specs/LICENSE)。
- **贡献**：提交即同意按对应路径的许可证发布，并要求 DCO `Signed-off-by` 签名；见 [CONTRIBUTING.md](CONTRIBUTING.md)。
- **名称与官方符合性标识**：不随版权许可自动授予；见 [TRADEMARK.md](TRADEMARK.md)。

## 文档地图

| 文档 | 定位（谁在什么时候读） |
| --- | --- |
| [roadmap.md](docs/roadmap.md) | **唯一权威路线图入口**：Current / Next / Conditional / Archive；v0.1 已冻结范围与产品承诺、下一步、条件性方向、所有主要文档的状态与链接。做计划、判断文档状态或区分已验证范围与长期愿景时先读 |
| [meros crate README](crates/meros/README.md) | 官方用户入口：`meros` facade 与 prelude、facade helpers、默认组合、资源/并发/恢复边界；用户无需先学习全部 18 个 crate，`meros-core` 是其下组合 |
| [operating-boundaries.md](docs/guides/operating-boundaries.md) | 操作边界速览：v0.1 支持范围、并发模式、CSR/JSON 持久化恢复与 revision 重置、错误边界、规模证据、资源预算 |
| [relation-modeling.md](docs/guides/relation-modeling.md) | 关系建模教程：Schema/角色/RoleTarget/Multiplicity、建模步骤、Query/批量读/SchemaBuilder/上下文错误/关系替换 helper、L2 约束边界 |
| [engineering/performance-matrix.md](docs/engineering/performance-matrix.md) | 性能矩阵：当前规模/基线测量与边界（含 10k/100k 投影规模、等价对照与推导分离测量） |
| [engineering/api-friction.md](docs/engineering/api-friction.md) | API 摩擦跟踪表：helper 落地状态（Query/批量读/注册/上下文错误/关系替换/L2 atomic）、来自 L2 验证与 2026-12-16/17 评估的摩擦、决策门禁、证据与无 Core 改动说明 |
| [evidence-index README](tools/evidence-index/README.md) | 第二独立真实消费者：真实 `docs/`/`specs/` Markdown 扫描 → 文档/链接关系 → 事务增量更新 → CSR 恢复/查询；测试数/指标见其 README |
| [philosophy.md](docs/philosophy.md) | 根本设计哲学：关系优先、分层身份（Layered Identity）、递归可组合、正交性、最小声明、行为涌现、主体自治、机制与策略分离、构造式正确性；前置 Possible/Permitted/Selected/Realized 区分与 Provenance/Lineage/Attestation/EffectStatus 分离，区分三类标准与当前工程约束，并给出证据先于通用性的新抽象准入检查与宣言。做设计取舍或判断某份文档是否有约束力时先读；不是冻结契约、不引入新 API |
| [releases/v0.1.md](docs/releases/v0.1.md) | v0.1.0 L1 关系语义核发布说明：冻结语义、Transaction 归属、CSR v1 内部快照边界、Dynamic Scope/Realized 边界、发布 Crate 版本矩阵与排除项 |
| [engineering/architecture.md](docs/engineering/architecture.md) | 当前工程体系简明指南：标准/实现/编排分层、内容组织、Xtask、CI、外部组件、facade helpers、性能矩阵引用与当前验证摘要（224 passed / 0 failed / 3 ignored；projection 24 tests、evidence-index 见 README）；历史记录归档于 `docs/archive/engineering/` |
| [architecture/compatibility.md](docs/architecture/compatibility.md) | 标准版本、Crate 独立 SemVer 版本、Codec 格式版本与能力 Profile 的兼容矩阵 |
| [CONTRIBUTING.md](CONTRIBUTING.md) | 维护者与贡献者指南：workspace 布局、本地验证、模块契约、符合性、替换实验与发布前检查 |
| [architecture/mmas-001-modular-architecture.md](docs/architecture/mmas-001-modular-architecture.md) | MMAS-001 模块化架构规范：开放标准/官方默认实现/第三方生态三层、Crate 清单与命名、标准所有权、公开契约、依赖 DAG、Store/Transaction 边界、替换与符合性、版本矩阵、`meros-core` 组合职责、M0–M6 记录 |
| [concepts.md](docs/guides/concepts.md) | 前提与计算思想：八条设计前提（问题/选择/代价/固化位置）+「它不是什么」。想理解模型先读它 |
| [getting-started.md](docs/guides/getting-started.md) | 教程：十节问题驱动导览，与 `examples/tour.rs` 逐节对应。第一次使用读它 |
| [recipes.md](docs/guides/recipes.md) | 配方集：六个真实模式 + 组合模式速查，与 `examples/poc.rs` 对应。找「怎么用」的范本读它 |
| [`specs/`](specs/) | 八份冻结的 Core 正式语义契约（宪法）：改语义、改公开 API、写验收测试之前读。新增 [`codec-and-identity.md`](specs/codec-and-identity.md)（M-008：`BoundStore`/`StoreId`/CSR 恢复与复制边界） |
| [bootstrap.md](docs/architecture/bootstrap.md) | 历史设计文档（Bootstrap Prompt）：动机、数学基础、不变量记录、验收标准 AC-01…AC-14；保留历史记录，不构成现行要求 |
| [runtime-and-compiler.md](docs/architecture/runtime-and-compiler.md) | 可选 L2/L3 演进提案（历史）：语义平面、计划编译器、耐久运行时与历史 `v0.1→v1.0` 路线图；是可选机制之一，不是 Meros 普遍必选架构或 `v0.1` 封版前提；文首有定位注记与修订索引 |
| [stage-a-observable-state-read-consistency.md](docs/architecture/stage-a-observable-state-read-consistency.md) | 已批准并落地的 Stage A 裁决稿：过程、证据与治理记录；语义唯一权威是 [`specs/transaction-read-consistency.md`](specs/transaction-read-consistency.md) |
| [stage-a-codec-and-identity.md](docs/architecture/stage-a-codec-and-identity.md) | M-008 Stage A r2 裁决稿：C01–C10、受控状态表示与后端分离、恢复/复制/导入语义、五项审查条件关闭记录与 Stage B 最小实现记录；正式契约见 [`specs/codec-and-identity.md`](specs/codec-and-identity.md) |
| [m-009-cross-domain-validation.md](docs/architecture/m-009-cross-domain-validation.md) | M-009 跨领域语义验证记录：PoC A/B/C 均运行时读取真实仓库文件（specs/tests、`.agents/` JSON/TOML、源码/规范/检查/Cargo/示例），全 owned payload，支持 Codec `--save`/新进程 `--load` 恢复验收；附逐字实测输出与反向验收结论 |
| [m-009-common-mechanism-review.md](docs/architecture/m-009-common-mechanism-review.md) | Common Mechanism Review：三 PoC 代码成本分类、领域建模/查询/状态变更成本、重复逻辑比例与普通 Rust 对照；结论证据不足以新增 Core 抽象或 crate |
| [stage-a-change-observation.md](docs/architecture/stage-a-change-observation.md) | Stage A 范围裁决：v0.1 仅拉取式观测（Revision/Snapshot/查询/Codec 导出），推送订阅/事件总线推迟 v0.2 并记录重评条件 |
| [stage-a-v0.1-r1-correctness.md](docs/architecture/stage-a-v0.1-r1-correctness.md) | v0.1-R1 正确性收敛裁决：`BoundStore` 身份边界、Registry/Store 类型一致性、计数器耗尽、ObjectRef 解析、Codec 信任/调用者契约与红先回归证据 |
| [v0.1-release-gate.md](docs/architecture/v0.1-release-gate.md) | v0.1 Release Gate 记录：持久化、跨领域真实应用验证、性能基线、变更观测范围裁决与工程质量证据；含 v0.1-R1 复核、消费者/等价对照/许可证/v0.2 范围记录 |
| [meros-repo-index-consumer.md](docs/architecture/meros-repo-index-consumer.md) | 历史记录：首个持续使用消费者 `meros-repo-index`（已移出主仓库独立维护） |
| [meros-equivalent-cost-comparison.md](docs/architecture/meros-equivalent-cost-comparison.md) | 功能等价普通 Rust 成本对照（稳定身份/Schema/事务回滚/持久化恢复/谱系/相同断言）；实测指标与诚实结论 |
| [stage-a-v0.2-mechanisms.md](docs/architecture/stage-a-v0.2-mechanisms.md) | 基于真实消费者证据的 v0.2 机制范围裁决：ChangeSet/持久化 Dynamic Scope/开放交换格式的取舍、范围与优先级 |
| [dependencies.md](docs/guides/dependencies.md) | 工程依赖纪律：Core 零依赖 vs 独立工具复用成熟库；纯 Rust/零运行时/零依赖分开表述 |
| [meros-dynamic-requirements.md](docs/architecture/meros-dynamic-requirements.md) | 参考应用方向提案（MEROS-SRS-001，提议稿·待审查）：动态协作系统方向的产品定位、UC-01–08 场景、功能/非功能需求、A–F 阶段门禁；协作系统是参考应用之一与小范围验证目标，不是项目全部。待确认事项见 §10 |
| [meros-dynamic-engineering.md](docs/architecture/meros-dynamic-engineering.md) | 参考应用方向提案（MEROS-SAD-001，提议稿·待审查）：架构决策与不变量、并发/持久化/执行状态机/授权设计；§12.1 的 Dynamic Scope × Transaction 缓存污染缺陷已由 P1-R1 裁决并落地（[`specs/transaction-read-consistency.md`](specs/transaction-read-consistency.md) C01–C06 / R01–R06 / B01–B04，验收 `tests/read_consistency.rs`），文档保留历史成因记录 |
| 许可证 | 代码 [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)；规范与文档 [CC-BY-4.0](specs/LICENSE)；名称与标识政策见 [TRADEMARK.md](TRADEMARK.md) |
| [AGENTS.md](AGENTS.md) / [.agents/](.agents/README.md) | 仓库工程指令与智能体 Harness 入口（上下文索引、规则、工作流、任务清单） |
