# Meros

**A Composable Framework for Relational Computing —— 可组合的关系计算框架。**

## 项目定位

Meros 把数据、集合、具名关系放进同一个对象身份空间，让「有什么、由什么组成、谁和谁怎么关联」都能用同一套 API 表达与查询。以统一身份、逻辑范围、显式关系及可组合的计算机制，为异构计算环境提供共同的语义基础，同时保持计算主体、执行机制与应用领域的独立性。它只提供组织与查询原语：不执行工作流、不调度资源、不调用模型——领域类型完全活在你的代码里，核心对它们一无所知。长期设计原则、三类标准与当前工程约束的区分见[设计哲学](docs/philosophy.md)。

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

不是 Todo 软件、工作流引擎或 AI Agent 框架；不是图数据库的简单封装、分布式资源调度器，也不是对 Kubernetes/Ray/Temporal 的 Rust 重写。API 层面的对应事实：无执行语义（成员与查询结果不授予权限、不触发任何机制）、无遍历/查询引擎（组合活在调用方）、封闭世界查询、零外部依赖 + `#![forbid(unsafe_code)]`。完整排除清单与设计前提见[《前提与计算思想》](docs/guides/concepts.md)。

## 快速开始

需要支持 edition 2024 的 stable Rust 工具链；无外部依赖。

```sh
cargo build -p meros-core                # 构建核心库
cargo test -p meros-core                 # 全部测试（契约、集合定律穷举、状态机对拍等）
cargo run -p meros-core --example tour   # 教程程序：十节问题驱动导览
cargo run -p meros-core --example poc    # 六个领域场景：组合模式示范
```

## 按读者导航

| 你想…… | 去这里 |
| --- | --- |
| 理解项目的长期设计哲学、三类标准与当前工程约束、新抽象准入检查 | [设计哲学](docs/philosophy.md)（长期指导未来代码；不是冻结契约，不引入新 API） |
| 理解「为什么这样设计」与计算思想的前提 | [前提与计算思想](docs/guides/concepts.md) |
| 学会使用：从空 Store 到可运行程序 | [Getting Started](docs/guides/getting-started.md)（与 `examples/tour.rs` 逐节对应，输出为实测结果） |
| 看真实组合模式（工作流投影、上下文共享、证据图……） | [配方集](docs/guides/recipes.md)（与 `examples/poc.rs` 对应） |
| 查精确语义契约与不变量 | [`specs/`](specs/)（八份冻结 Core 契约）：object-model、scope-semantics、relation-semantics、query-and-invariants，以及横切层 snapshot-semantics、provenance-and-derivation、transaction-read-consistency、codec-and-identity |
| 了解设计动机的历史出处与验收标准 | [Bootstrap 规范](docs/architecture/bootstrap.md)（历史设计文档，不是现行要求） |
| 了解可选的 L2/L3 演进方向 | [运行时与编译器架构](docs/architecture/runtime-and-compiler.md)（历史演进提案：语义平面、计划编译器、耐久运行时与上下文管线是可选机制，不是 Meros 普遍必选架构或 `v0.1` 封版前提） |
| 了解参考应用方向：动态关系计算与协作系统（提议稿，待审查） | [需求规格说明书](docs/architecture/meros-dynamic-requirements.md)、[工程设计说明书](docs/architecture/meros-dynamic-engineering.md)（协作系统是参考应用之一与小范围验证方向，不是项目全部；A–F 阶段与退出门禁见 SRS §8；待确认事项见 SRS §10） |
| 了解依赖边界（Core 零依赖 vs 独立工具使用成熟库） | [工程依赖纪律](docs/guides/dependencies.md) |
| 参与开发 | [AGENTS.md](AGENTS.md) 与 [.agents/](.agents/README.md) Harness（上下文索引、规则、任务清单） |

## 当前实现

**已实现（P0 + 已落地扩展）**：统一对象身份与类型注册；Scope 集合语义与递归可达；n 元具名角色 Relation 与提交时 Schema 校验；引用完整性删除；借用检查保障的只读查询。在此之上，受控变更（`update_payload` / `add_member` / `remove_member`）、多对象事务（`Transaction`、`delete_batch`）、时点快照与惰性组合（`StoreSnapshot`、`RoleJoin`）、动态 Scope（谓词定义成员）均已落地并各有专门契约与测试；P1-3 的全域来源标记（四变体 `Provenance`，写路径一律显式传入）、代数注记声明（`declare_algebra`，当前仅 `Transitive`）与谱系点查（`lineage_of`）也已落地；受限声明式推导的执行入口（`Store::derive()` / `Transaction::derive()`——两阶段不动点计算、产品带谱系、单调闭包无撤回）随 M-007 落地（实现 `src/derivation.rs`，验收 `tests/derivation.rs`）；可观察状态与事务读一致性（C01–C06 / R01–R06 / B01–B04）已由 P1-R1 裁决并落地（契约见 [`specs/transaction-read-consistency.md`](specs/transaction-read-consistency.md)，验收 `tests/read_consistency.rs`）；M-008 Codec 与持久化身份已由 Stage A r2 登记并完成最小实现（`StoreId`/`BoundStore`/`ObjectRef`/`CodecRegistry`、确定性 CSR 导出与全有或全无恢复、恢复/复制/导入边界、Lineage 结构校验；契约见 [`specs/codec-and-identity.md`](specs/codec-and-identity.md)，验收 `tests/codec.rs` 与 `src/codec.rs` 单元测试）；v0.1-R1 已关闭 `BoundStore` 身份绕过、Registry 类型一致性、计数器耗尽边界、ObjectRef 解析与 Codec 幂等/信任契约，并已落地首个持续使用的消费者 [`meros-repo-index`](apps/meros-repo-index/)（持久化仓库关系索引 CLI）与功能等价普通 Rust 对照 [`meros-equivalent-control`](benchmarks/meros-equivalent-control/)。现状以代码、测试与 `specs/` 为准。

## 远期方向与参考应用

**v0.1 Release Gate（2026-12-14，v0.1-R1 复核通过）**：持久化最小实现、三领域真实文件/记录接入与 Codec 保存/新进程恢复、性能基线、变更观测范围裁决、持续消费者 `meros-repo-index`、功能等价成本对照、依赖纪律与 MIT `LICENSE` 均已完成并通过实测（见 [`v0.1-release-gate.md`](docs/architecture/v0.1-release-gate.md)）。**后续方向**：按真实消费者需求裁决 v0.2 机制（ChangeSet、持久化 Dynamic Scope、开放交换格式目前均未立即建设，见 [`stage-a-v0.2-mechanisms.md`](docs/architecture/stage-a-v0.2-mechanisms.md)）；完整崩溃耐久后端/故障注入、更多真实计算场景；边界与依据见 [Bootstrap 规范](docs/architecture/bootstrap.md) §13（历史文档）。

近期演进可以把协作系统作为**参考应用**与小范围验证目标开展（个人事务、现有 Harness 等跨领域消费者；M-009 建议扩展为知识/证据、协作世界与语义分析等跨领域验证），但协作系统只是参考应用之一，不是项目的唯一形态；L2/L3 的运行时与计划编译路线也是可选的演进提案，不是 Meros 普遍必选架构或 `v0.1` 封版前提。相关提案均为提议稿，正式采纳与方向裁决仍以维护者确认为准（[需求规格说明书](docs/architecture/meros-dynamic-requirements.md) §8、§10；[工程设计说明书](docs/architecture/meros-dynamic-engineering.md) §15）。

## 目录结构

```text
meros/
├── AGENTS.md              # 仓库通用工程指令
├── README.md              # 本文件：项目前门
├── Cargo.toml             # 虚拟 workspace 清单（共享元数据/依赖/lints）
├── rust-toolchain.toml    # stable + rustfmt/clippy 工具链、MSRV 声明
├── .cargo/config.toml     # cargo xtask 统一入口别名
├── crates/
│   └── meros-core/        # 零依赖语义核（src/、tests/、examples/{tour,poc,poc_knowledge,poc_collab,poc_analysis,plain_baseline}.rs）
├── apps/
│   └── meros-repo-index/  # 首个持续使用的真实消费者：持久化仓库关系索引 CLI（serde_json/toml）
├── benchmarks/
│   └── meros-equivalent-control/ # 功能等价普通 Rust 成本对照（plain std 库 vs meros-core 驱动）
├── tools/
│   └── meros-uah/         # Agent Harness 校验工具（独立 Cargo workspace/lock）
├── xtask/                 # 工程任务编排器（tasks.toml 唯一任务权威）
├── docs/
│   ├── philosophy.md      # 根本设计哲学：九条原则、三类标准、当前工程约束与宣言（不是冻结契约）
│   ├── engineering/       # 工程体系架构（MEAS-001、build-system、release 验证记录）
│   ├── guides/
│   │   ├── concepts.md         # 前提与计算思想：为什么这样设计
│   │   ├── getting-started.md  # 教程：问题驱动导览（对应 examples/tour.rs）
│   │   └── recipes.md          # 配方集：六个真实组合模式（对应 examples/poc.rs）
│   └── architecture/
│       ├── bootstrap.md                   # 历史设计文档（Bootstrap Prompt）：动机、验收标准、阶段规划
│       ├── runtime-and-compiler.md        # 可选 L2/L3 演进提案（历史）：语义平面、计划编译与耐久运行时
│       ├── stage-a-observable-state-read-consistency.md  # 已批准裁决稿：过程与证据（语义以 specs 契约为准）
│       ├── stage-a-codec-and-identity.md # M-008 Stage A r2 裁决稿：五项审查条件与实现记录（契约见 specs/codec-and-identity.md）
│       ├── m-009-cross-domain-validation.md # M-009 验证记录：真实文件接入 + Codec 保存/新进程恢复
│       ├── m-009-common-mechanism-review.md # 三 PoC 成本/重复/普通 Rust 对照审查
│       ├── stage-a-change-observation.md  # 变更观测范围裁决（v0.1 拉取式，推送推迟 v0.2）
│       ├── stage-a-v0.1-r1-correctness.md # v0.1-R1 Codec 身份/注册表/耗尽/信任边界裁决
│       ├── stage-a-v0.2-mechanisms.md     # v0.2 机制范围裁决（基于真实消费者证据）
│       ├── meros-repo-index-consumer.md   # 首个持续使用消费者说明与实测证据
│       ├── meros-equivalent-cost-comparison.md # 功能等价工程成本对照
│       ├── v0.1-release-gate.md           # v0.1 Release Gate 条件与证据记录（含 R1/消费者/对照复核）
│       ├── meros-dynamic-requirements.md  # 参考应用方向提案：需求规格说明书 SRS-001（提议稿）
│       └── meros-dynamic-engineering.md   # 参考应用方向提案：工程设计说明书 SAD-001（提议稿）
├── specs/                 # 八份冻结 Core 语义契约
└── .agents/               # 项目智能体 Harness
```

虚拟 workspace 根目录下没有 `examples/` 或 `tests/`；Cargo 从成员包目录发现目标，示例与集成测试都在 `crates/meros-core/` 内。

## 文档地图

| 文档 | 定位（谁在什么时候读） |
| --- | --- |
| [philosophy.md](docs/philosophy.md) | 根本设计哲学：关系优先、身份独立、递归可组合、正交性、最小声明、行为涌现、主体自治、机制与策略分离、构造式正确性；区分三类标准与当前工程约束，并给出新抽象准入检查与宣言。做设计取舍或判断某份文档是否有约束力时先读；不是冻结契约、不引入新 API |
| [engineering/architecture.md](docs/engineering/architecture.md) | MEAS-001 工程体系架构（Stage E0–E5 实施与验证）：八条工程哲学、Core/Applications/Benchmarks/Tools/Xtask/UAH/CI 分层、目录与 Workspace 分类、任务权威、本地/CI/性能/发布共用机制与阶段门禁。设计或评审工程体系时先读 |
| [engineering/build-system.md](docs/engineering/build-system.md) | MEAS-001 配套构建体系说明：Xtask CLI、`xtask/tasks.toml` 协议、effect 与安全校验、任务/Profile 组合及 CI/性能映射（已实现） |
| [engineering/release.md](docs/engineering/release.md) | Engineering System v1 验证记录：E0–E5 提交、最终命令链实测、MSRV 1.88 验证、发布边界与 GitHub Actions 外部阻塞 |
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
| [meros-repo-index-consumer.md](docs/architecture/meros-repo-index-consumer.md) | 首个持续使用的真实消费者 `meros-repo-index`：外部 cargo metadata/文件扫描 → Meros 关系状态增量更新 → Codec 持久化 CSR → 查询/JSON 交换；纳入 CI |
| [meros-equivalent-cost-comparison.md](docs/architecture/meros-equivalent-cost-comparison.md) | 功能等价普通 Rust 成本对照（稳定身份/Schema/事务回滚/持久化恢复/谱系/相同断言）；实测指标与诚实结论 |
| [stage-a-v0.2-mechanisms.md](docs/architecture/stage-a-v0.2-mechanisms.md) | 基于真实消费者证据的 v0.2 机制范围裁决：ChangeSet/持久化 Dynamic Scope/开放交换格式的取舍、范围与优先级 |
| [dependencies.md](docs/guides/dependencies.md) | 工程依赖纪律：Core 零依赖 vs 独立工具复用成熟库；纯 Rust/零运行时/零依赖分开表述 |
| [meros-dynamic-requirements.md](docs/architecture/meros-dynamic-requirements.md) | 参考应用方向提案（MEROS-SRS-001，提议稿·待审查）：动态协作系统方向的产品定位、UC-01–08 场景、功能/非功能需求、A–F 阶段门禁；协作系统是参考应用之一与小范围验证目标，不是项目全部。待确认事项见 §10 |
| [meros-dynamic-engineering.md](docs/architecture/meros-dynamic-engineering.md) | 参考应用方向提案（MEROS-SAD-001，提议稿·待审查）：架构决策与不变量、并发/持久化/执行状态机/授权设计；§12.1 的 Dynamic Scope × Transaction 缓存污染缺陷已由 P1-R1 裁决并落地（[`specs/transaction-read-consistency.md`](specs/transaction-read-consistency.md) C01–C06 / R01–R06 / B01–B04，验收 `tests/read_consistency.rs`），文档保留历史成因记录 |
| 许可证 | [LICENSE](LICENSE)（MIT） |
| [AGENTS.md](AGENTS.md) / [.agents/](.agents/README.md) | 仓库工程指令与智能体 Harness 入口（上下文索引、规则、工作流、任务清单） |
