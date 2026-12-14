# Meros Engineering Architecture Specification — MEAS-001

> **状态**：**Stage E0–E5 已完成，Meros Engineering System v1 确立（2026-12-14；E0 基线 `c73b8ac`）**。最初作为 Stage E0 架构裁决冻结职责分层、目录分类、任务权威、工具边界与阶段迁移门禁；E1–E5 已按阶段独立提交，最终验证记录见 [Engineering System v1 验证记录](release.md)。
>
> **范围与权威**：本文件只管理 Meros 作为软件工程项目的构建、验证、文档、索引、基准、发布前检查与 Agent Harness 的组织方式。它不修改 [设计哲学](../../philosophy.md)，不修改任何冻结的 Core 语义契约（[`specs/`](../../../specs/)），不改变应用行为或 Agent Harness 的验证协议。Core 语义仍由 `docs/philosophy.md`、`specs/`、源码与测试决定；工程体系变更以本文件为入口。
>
> **当前状态说明**：E0–E5 已实施并验收；当前工程入口为 `cargo xtask` + `xtask/tasks.toml`、`tools/meros-uah`、根 Cargo 清单/工具链与 `.github/workflows` 的 Xtask 调用。下文保留 E0 的裁决依据与阶段门禁，并标注各阶段完成状态。

## 1. 背景与目标

Meros 已有完整的工程工具，但工程行为的权威来源分散在三处：

- Cargo 定义包、目标、依赖图与编译/测试参数；
- `.agents/checks/registry.toml` 定义本地检查 ID 与命令；
- `.github/workflows/ci.yml` 再次定义完整的 CI 执行过程。

同时，`.agents/tools/uah`（1608 行）曾混合了四类职责：Agent Harness 校验、全仓库 Markdown 链接检查、工程任务执行与 JSON Schema 校验；`.agents/` 因此不再只是声明式智能体环境。根 workspace 的 `crates/` 也同时容纳正式库、应用和工程成本对照，`[workspace.dependencies]` 为空，且尚无统一工具链、Cargo 别名或任务目录。

本次重构的目标不是“增加一个 `xtask` 脚本”，而是建立与计算语义正交、可组合、可重复执行的工程基础设施：

1. 将 **Meros 计算体系**（对象、关系、组合、推导、状态与 Core 语义）与 **Meros 工程体系**（构建、测试、规范检查、任务编排、工具、CI、发布前检查与项目治理）明确分开。
2. 让工程任务的唯一权威定义只有一份，本地、Agent 与 CI 调用同一个入口。
3. 让每个工具只承担一类职责，`.agents/` 回归声明式 Harness 配置与知识。
4. 让目录和 Cargo workspace 分类表达真实产品/应用/研究/工具/编排角色。
5. 把工程体系本身当作可验证对象：阶段化迁移、独立提交、明确退出门禁。

### 基线事实

- E0 基线（`c73b8ac`）的根 workspace 成员为 `crates/meros-core`、`crates/meros-repo-index`、`crates/meros-equivalent-control`；UAH 是 `.agents/tools/uah` 下的独立 Cargo workspace。E2/E3 已完成迁移：最终根成员为 `crates/meros-core`、`apps/meros-repo-index`、`benchmarks/meros-equivalent-control`、`xtask`，UAH 位于 `tools/meros-uah`（独立 workspace/lock，显式 exclude）。
- E0 前的 CI 运行 `49317489145`（提交 `c73b8ac`）以及 E4 后的运行 `49325462950`（提交 `d2e24a0`）都在步骤开始前被 GitHub 以账户计费/额度条件拒绝，没有代码失败日志。E4/E5 本地与同一 Profile 验证通过，但 GitHub Actions 远端绿色运行仍依赖账户条件恢复；该外部阻塞必须如实记录，不得用本地运行冒充远端通过。

## 2. Meros 工程哲学

工程哲学继承 [Meros 设计哲学](../../philosophy.md) 的价值取向，但回答不同问题：

> 计算设计哲学回答：Meros 应该如何表达和组织计算世界？
> 工程哲学回答：Meros 应该如何组织自己的开发、构建、验证、维护与演进？

两者互相参照，不互相覆盖。计算哲学中的 Orthogonality、Minimal Declaration、Mechanism over Policy、Recursive Composability、Correctness by Construction 分别对应工程上的职责分离、单一事实来源、机制与策略分离、可组合性、构造式正确性；工程体系另需明确 **显式副作用、可复现性、最小编排** 三条。

| 原则 | 工程含义 | 在 Meros 中的具体约束 | 反模式 |
| --- | --- | --- | --- |
| **01. Separation of Concerns — 职责分离** | 工程管理机制不得侵入计算语义实现；每个工具只维护自己的权威。 | Core 只承载计算语义；Applications 是真实消费者；Tools 是专用维护工具；Xtask 是工程编排器；UAH 只验证 Agent Harness；CI 只提供执行环境并调用 Xtask。 | 在 UAH 中读取并执行 Cargo 任务；在 Core 中判断是否存在外部依赖；在 CI 中重写 fmt/clippy 全套命令。 |
| **02. Single Source of Truth — 单一事实来源** | 同一个工程行为只在一处定义，其余位置引用或调用它。 | Workspace 成员与依赖由 Cargo 清单决定；任务、Profile、effect 由 `xtask/tasks.toml` 决定；Core 语义由 `specs/` 决定；Harness 由 `.agents/` 决定；CI 只调用 Xtask。 | 检查注册表与 CI 各自维护同一 `cargo clippy` 参数；本地与 CI 的检查列表逐渐分叉。 |
| **03. Mechanism over Policy — 机制与策略分离** | 工程工具提供可独立调用、可替换的机制；组合方式由 Profile 或维护者决定。 | `format`、`lint`、`test`、`docs`、`benchmark`、`repo-index`、`release-check` 可单独运行；`quick`/`ci`/`performance`/`release` 只是任务组合。发布检查提供证据，不替维护者决定打标签或发布。 | 把“CI 应该跑什么”的完整策略写死在一个仓库管理脚本里；`release-check` 自动执行 `publish` 或 `git tag`。 |
| **04. Minimal Orchestration — 最小编排** | Xtask 不重复实现 Cargo 已有的能力。 | 依赖图、并行编译、target 自动发现、缓存、feature 与 profile 全部归 Cargo；Xtask 只做固定顺序的任务执行、任务清单校验与组合。 | 在 Xtask 中重建包发现、编译缓存、条件表达式、任务 DAG 或通用工作流引擎。 |
| **05. Explicit Effects — 显式副作用** | 每个工程任务声明其副作用类型，命令名称与执行行为一致。 | 任务标记 `read-only`、`artifact`、`repository-write` 或 `external`；验证 profile 只包含只读任务；仓库写入（如 `repo-index update`）必须显式调用，不允许藏在 `check` 中。 | 名为 `check` 的命令悄悄刷新 `.meros/repo-index.csr` 或生成文档；发布检查自动打 tag。 |
| **06. Reproducibility — 可复现性** | 本地、CI 和其他开发环境执行同一份任务定义，并获得可比较的退出状态与证据。 | 固定工作目录为仓库根；任务使用显式参数数组；`Cargo.lock` 纳入版本控制并使用 `--locked`；工具链由 `rust-toolchain.toml` 声明；任务失败立即返回非零；验证记录保留实际命令与退出状态。 | CI 与本地使用不同命令；在任务字符串里 `cd` 到别处或隐式读取交互式环境；忽略 `Cargo.lock`。 |
| **07. Composability — 可组合性** | 小任务可独立运行，也可组合为不同执行 Profile；组合不引入新的行为定义。 | `format`、`lint`、`test`、`docs`、`harness`、`repo-index-check`、`benchmark` 等任务保持独立；`quick`、`ci`、`performance`、`release` 只是任务列表。应用/工具通过 Cargo 依赖和公开 API 组合，不通过 Xtask 代码耦合。 | 为 `ci` 单独复制实现一套检查逻辑；为了跑一个子检查必须启动完整 CI Profile。 |
| **08. Correctness by Construction — 构造式正确性** | 工程体系自身也要用可检查的不变量和失败前验证保障正确性。 | 执行任何任务前验证整个任务清单与选中 Profile：任务 ID 存在、引用无重复、argv 合法、可执行文件受控、路径不逃逸、Profile 不包含禁止的 effect；失败即停止；不使用 `sh -c`；`--dry-run` 只打印不执行。 | 边解析边执行导致前半段已产生副作用；使用 shell 拼接参数；允许 `..` 路径或绝对路径逃出仓库；任务失败后继续运行后续步骤。 |

这八条原则是后续工程架构评审、E1–E5 退出门禁和新增工程工具准入的标准。新增工程 crate、任务或配置前，必须说明它属于哪一层、权威定义在哪里、是否重复了 Cargo/Xtask/UAH 的现有职责。

## 3. 分层与权威边界

| 层 | 位置（目标） | 负责 | 不负责 | 权威来源 |
| --- | --- | --- | --- | --- |
| **Core** | `crates/meros-core` | 领域无关的 Object / Scope / Relation / Query / Transaction / Derivation / Codec 语义实现与测试 | 工程任务、CI 策略、Harness 配置、应用领域模型 | `docs/philosophy.md`（长期原则）、`specs/`（冻结语义）、Core 源码与测试 |
| **Applications** | `apps/`（当前 `meros-repo-index`） | 真实消费者应用；通过 `meros-core` 公开 API/Codec 交互；维护自身领域模型与持久状态 | Core 语义扩展；工程任务定义；其他工具的调度 | 应用源码、手动/约定状态文件与消费者说明 |
| **Benchmarks / Research** | `benchmarks/`（当前 `meros-equivalent-control`） | 功能等价对照、研究基线、性能与成本实验 | 发布产品职责；Core 公共 API | 对照程序、测量文档与运行输出 |
| **Tools** | `tools/`（当前 `meros-uah`） | 专用维护工具：Agent Harness 校验与结构化协议校验 | 工程任务编排、全仓库文档检查、Cargo 命令执行 | 工具源码、其声明式输入与测试 |
| **Xtask** | `xtask/` | 工程任务编排：加载/验证 `tasks.toml`、执行任务与 Profile、doctor、内置文档/依赖边界检查入口、显式 effect 与 dry-run | 计算 Runtime；Core 语义；Cargo 的构建图/缓存；Agent Harness 校验 | `xtask/tasks.toml`（任务/组合）与本文件/`build-system.md`（机制设计） |
| **Agent Harness** | `.agents/` | 声明式上下文、规则、角色、技能、工作流、协作协议、Schema、策略、评估与适配配置 | 源码、可执行程序、工程任务注册表、Markdown 链接检查 | `.agents/` 配置与 [Harness 文档](../../../.agents/README.md)；由 UAH 验证 |
| **CI** | `.github/workflows/` | 提供运行环境、触发器、权限与作业编排；调用 Xtask Profile | 重复定义检查命令、测试列表或发布策略 | 工作流文件（仅环境与调用） |
| **Cargo** | 根与各包 `Cargo.toml`、`Cargo.lock` | 包/目标发现、依赖解析、构建、测试、格式化/裁剪等工具调用、缓存与 profile | 项目级检查组合、文档检查、Harness 验证 | Cargo 清单、锁文件与 Cargo 工具链 |

### 文档权威矩阵

| 要判断的问题 | 唯一权威 |
| --- | --- |
| Core 语义、公开 API 与不变量 | `specs/` 冻结契约（由 `docs/philosophy.md` 指导演进） |
| 长期设计原则与工程约束的区分 | [设计哲学](../../philosophy.md) |
| 工程体系分层、职责、目录分类与阶段裁决 | 本文件（MEAS-001） |
| 任务清单、Profile、effect 与命令参数 | `xtask/tasks.toml` |
| Xtask 机制与 CLI 行为 | `xtask` 源码、测试与本仓库 `docs/engineering/build-system.md` |
| Workspace 成员、包元数据、共享依赖与 lint | 根 `Cargo.toml` 与各成员清单 |
| Rust 工具链与组件要求 | `rust-toolchain.toml`（E3 引入） |
| Agent 发现、角色、技能、规则、Schema、策略与适配 | `.agents/` 配置及 UAH 验证 |
| 检查通过/失败的正确性证据 | Rust 测试、契约测试、对照程序输出与实测记录 |
| CI 触发条件与运行环境 | `.github/workflows/` |

## 4. E0 五个问题的裁决

### Q1. Cargo Workspace 中哪些东西属于正式产品、应用、工具和实验？

**裁决**：按职责分类目录与 Cargo workspace 成员，而不是把所有 Rust 包平铺在 `crates/`。

| 类别 | 路径 | 包 | 根 workspace 成员 | 发布策略 | 依赖约束 |
| --- | --- | --- | --- | --- | --- |
| 正式计算语义库 | `crates/` | `meros-core` | 是 | 正式库（MIT；发布动作由维护者决定） | **零普通依赖、零开发依赖**，Safe Rust，不使用 `workspace.dependencies` |
| 实际应用消费者 | `apps/` | `meros-repo-index` | 是 | `publish = false`（仓库工具，不是 crates.io 产品） | 通过 `meros-core` 公开 API；可使用 workspace 管理的成熟解析库 |
| 研究/性能对照 | `benchmarks/` | `meros-equivalent-control` | 是 | `publish = false` | 通过 `meros-core` 公开 API；不成为 Core 依赖 |
| 工程编排器 | `xtask/` | `xtask` | 是 | `publish = false` | 不依赖 `meros-core`；可使用 `serde`/`toml` 等成熟解析库 |
| 专用维护工具 | `tools/` | `meros-uah` | **否，独立 Cargo workspace 与独立 `Cargo.lock`** | `publish = false` | 独立依赖树（`jsonschema` 等）；有意隔离于产品 workspace |

- `crates/` 只放可复用库；`apps/` 放真实应用；`benchmarks/` 放研究/等价/性能项目；`tools/` 放专用维护工具；`xtask/` 放工程任务编排入口。
- **UAH 保持独立 Cargo workspace**：它验证 Agent Harness，不属于计算产品，依赖树（`jsonschema`）与产品/应用/编排器不同。独立锁文件是有意识的依赖隔离，不为了目录整齐强行合并。根 workspace 不包含 UAH；其清单保留 `[workspace]`，根清单可显式 `exclude` 以表达边界。
- `docs/engineering/` 只放工程体系设计文档；`.agents/` 只保留声明式 Harness 内容，详见 Q2。
- `apps/meros-repo-index`、`benchmarks/meros-equivalent-control`、`tools/meros-uah` 的迁移已分别在 E2/E3 完成；E0 阶段仅作裁决，不移动文件。

### Q2. Xtask 与 UAH 的最终职责边界是什么？

**裁决**：Xtask 接管工程任务编排、任务定义执行和全仓库文档检查；UAH 只保留 Agent Harness 与结构化协议验证。

| 当前职责/命令 | 迁移后归属 | 说明 |
| --- | --- | --- |
| `uah check`（角色、技能、上下文引用、适配、权限策略、Schema 结构、`.agents` 内部一致性） | **UAH** | 保留验证语义；不再检查 Markdown 全仓库链接，不再读取任务注册表 |
| `uah validate task\|result\|handoff\|evidence` | **UAH** | JSON Schema、`$id`、Draft 2020-12 与 `$ref` 解析、协议输出保持兼容 |
| `uah verify` / 从注册表读取 Cargo 命令并执行 | **Xtask** | UAH 已移除任务执行能力；`xtask` 按任务 ID 执行，UAH 的 `verify` 仅返回指向 `cargo xtask` 的迁移提示 |
| 全仓库 Markdown 链接与文档检查 | **Xtask** | 实现于 `xtask/src/commands/docs.rs`（作为 xtask 包内检查目标）；UAH 不再遍历仓库 Markdown |
| 工程任务注册与命令参数 | **Xtask** | 唯一权威为 `xtask/tasks.toml`；`.agents/checks/registry.toml` 已删除 |
| 角色/技能/权限/适配配置验证 | **UAH** | 保留 `.agents/` 声明式权威与原生客户端一致性检查 |
| Cargo 构建/测试/缓存 | **Cargo** | Xtask 只调用 Cargo，不重写构建机制 |

UAH 已在 E2 迁至 `tools/meros-uah`，保留独立 Cargo workspace/lock，并按职责拆分内部模块（`cli`、`config`、`discovery`、`validation/{roles,skills,policies,adapters,schemas}` 等）；不要求每个功能拆成独立 crate。`.agents/harness.toml` 移除 `discovery.checks` 与 `discovery.tool` 这类工程工具路径，Harness 配置只描述 `.agents/` 内部内容。Agent 技能、规则与权限说明同步改为 `cargo xtask` + `tools/meros-uah` 入口；Harness Schema `$id` 与协议字段不因 E2 改变。

### Q3. 工程任务的唯一权威定义放在哪里？

**裁决**：`xtask/tasks.toml` 是工程任务、固定顺序 Profile 与 effect 的唯一权威定义。

- 每个任务有唯一 ID、说明、`effect` 和显式 `argv`（字符串数组，不经 shell）。
- 每个 Profile 有固定顺序的任务 ID 列表；v1 不支持条件表达式、任务 DAG、动态插件或并行调度。
- Xtask 在执行前验证整份清单与选中对象；`.agents/checks/registry.toml` 在迁移后删除，UAH 不再读取任何任务注册表。
- Cargo 的构建方式仍由 Cargo 清单决定；Xtask 不重复包发现、编译缓存或目标推导。

详细 schema、验证规则、初始任务目录与 Profile 组合见 [build-system.md](build-system.md)。

### Q4. 本地、CI、性能测试和发布如何共用一套任务体系？

**裁决**：四者只共用 `xtask/tasks.toml` 与同一执行器 `cargo xtask`，差别只在调用哪个 Profile 或任务。

| 场景 | 入口 | 包含内容 | 明确排除 |
| --- | --- | --- | --- |
| 日常开发快速检查 | `cargo xtask check`（Profile `quick`） | 格式、workspace lint、workspace 测试 | 性能基线、发布包检查、仓库写入 |
| 提交前/CI 完整正确性 | `cargo xtask verify` 或 `cargo xtask ci`（Profile `ci`） | 格式、核心依赖边界、workspace/UAH lint 与测试、Harness 检查、文档检查、示例、Codec 验收、Repo Index 漂移检查、等价对照正确性测试 | 性能测量、发布动作、仓库写入 |
| 性能/等价基线 | `cargo xtask benchmark`（Profile `performance`） | release 规模基准、机制基准、等价对照性能测量 | 正确性 Profile 的重复定义、发布动作 |
| 发布前检查 | `cargo xtask release-check`（Profile `release`） | 完整正确性任务 + 许可证/元数据/锁文件/包清单/版本一致性检查 | **不自动执行** `git tag`、`git push`、`cargo publish` 或 GitHub release |

- GitHub Actions 只负责检出代码、按 `rust-toolchain.toml` 准备 Rust 环境/缓存并调用 Profile；`.github/workflows/ci.yml` 调用 `cargo xtask ci`，`.github/workflows/performance.yml` 手动/定期调用 `cargo xtask benchmark`。工作流不再出现检查命令列表。
- 等价对照的**正确性测试**进入普通 CI；**性能测量**只进入 `performance` Profile，避免机器负载波动与正确性验证混在一起。
- 发布检查是只读/产物检查；是否打 tag 或发布由维护者明确决定，Xtask 不提供自动发布任务。
- 任务失败立即停止，退出码非零；本地与 CI 使用同一个工作目录（仓库根）与同一份 argv。

### Q5. 哪些工程配置集中管理，哪些独立存在？

**裁决**：跨包共享的工程元数据与执行配置集中管理；领域模型、独立工具依赖树和声明式 Harness 保持独立。

| 配置 | 归属 | 策略 |
| --- | --- | --- |
| Workspace 成员、包版本、edition、license、repository | 根 `Cargo.toml` | 集中管理；各成员通过 `workspace = true` 继承 |
| 共享外部 crate 版本（根 workspace 成员使用） | 根 `Cargo.toml` `[workspace.dependencies]` | 统一版本，成员按需引用；`meros-core` 不引用任何依赖 |
| Workspace lint 策略 | 根 `Cargo.toml` `[workspace.lints]` | 统一基线；Core 继续要求 Safe Rust；成员显式继承 |
| Cargo xtask 别名 | `.cargo/config.toml` | 只定义 `xtask = "run --package xtask --"`，不承载业务参数 |
| Rust 工具链与组件 | `rust-toolchain.toml`（E3 引入） | 统一 stable 工具链 + `rustfmt`/`clippy`；MSRV 经 Rust 1.88.0 实际编译验证后声明为 `1.88`，不直接把 Edition 2024 最低版本当 MSRV |
| 工程任务与 Profile | `xtask/tasks.toml` | 唯一权威；不在 CI、UAH 或文档中复制命令定义 |
| CI 环境/触发器/权限 | `.github/workflows/` | 只负责运行环境与调用 Xtask |
| 应用模型、StoreId、持久状态 | `apps/meros-repo-index` | 由应用自身维护；`repo-index` 任务只调用其 CLI |
| Harness 配置与验证数据 | `.agents/` + UAH | 独立于 Xtask；UAH 自有 workspace/lock 与依赖版本 |
| 语义契约与设计文档 | `specs/`、`docs/` | 既有权威层级不变；工程文档只负责工程体系 |

## 5. 目标目录与职责边界

结构如下（E2/E3 已完成迁移，为当前实际布局）：

```text
meros/
├── .cargo/
│   └── config.toml                 # Cargo 别名：xtask
├── Cargo.toml                      # 根 workspace：core + apps + benchmarks + xtask
├── Cargo.lock
├── rust-toolchain.toml             # stable + rustfmt + clippy
├── xtask/
│   ├── Cargo.toml
│   ├── tasks.toml                  # 工程任务/Profile/effect 唯一权威
│   ├── src/
│   │   ├── lib.rs
│   │   ├── main.rs
│   │   ├── cli.rs
│   │   ├── manifest.rs
│   │   └── runner.rs
│   └── tests/
│       ├── boundaries.rs
│       ├── docs.rs
│       ├── release_metadata.rs
│       └── runner.rs
├── crates/
│   └── meros-core/                 # 唯一正式可复用语义库
├── apps/
│   └── meros-repo-index/           # 真实持续消费者 CLI
├── benchmarks/
│   └── meros-equivalent-control/   # 功能等价/性能对照
├── tools/
│   └── meros-uah/                  # Agent Harness 校验工具（独立 workspace）
├── .agents/                        # 只保留声明式 Harness 配置、协议与知识
└── .github/
    └── workflows/
        ├── ci.yml                  # 调用 cargo xtask ci
        └── performance.yml         # 手动/定期调用 cargo xtask benchmark
```

边界规则：

- **Xtask 不是 Meros Runtime**：不依赖 `meros-core`，不把工程任务表示为 Object/Scope/Relation，不提供执行器/调度器/Agent Loop。
- **`.agents/` 不含源码**：工程师维护工具必须放在 `tools/`、`crates/`、`apps/` 或 `xtask/`；`.agents/` 只声明 Agent 上下文与 Harness 数据。
- **工具不越权**：UAH 不读取任务注册表；Xtask 不验证 Agent 角色/技能；Cargo 不承载工程策略；CI 不定义检查列表。
- **不预建空目录/空 crate**：`docs/engineering/` 完成本文件、`build-system.md` 与 E5 的 `release.md`；其余文档（workspace/testing/documentation）只有形成真实内容后才补充，不为未来占位。

## 6. Xtask 机制与任务体系摘要

完整 CLI、清单 schema、校验规则、初始任务目录与 Profile 组合见配套文档 [Meros Build System Design](build-system.md)。E0 冻结以下语义底线：

- **CLI ≥ 机制**：`help`、`list`、`doctor`、`run <task>`、`profile <name>` 与便捷入口 `check`/`verify`/`ci`/`docs`/`benchmark`/`repo-index check|update`/`release-check`；所有入口最终落到 `tasks.toml` 定义的任务或固定 Profile。
- **只读优先**：`quick`、`ci`、`release` 不允许包含 `repository-write` 或 `external` 任务；`repo-index update` 等写任务只能显式调用，并支持 `--dry-run`。
- **执行前全量校验**：清单版本、字段、任务 ID、Profile 引用、argv 安全、可执行文件 allowlist（v1 为 `cargo`）、禁止路径逃逸与 shell 元字符，在产生任何子进程副作用前完成；失败即停止。
- **无 shell**：任务通过 `Command` 以 argv 数组直接执行；禁止 `sh -c`、字符串拼接和隐式环境覆盖；工作目录固定为仓库根。
- **可组合但非引擎**：v1 只支持命名任务与固定顺序 Profile；不支持条件表达式、DAG、动态插件、并行任务调度；并行编译仍由 Cargo 负责。
- **显式 effect**：`read-only`、`artifact`、`repository-write`、`external` 四类；发布检查不执行外部写入。

## 7. 阶段化实施与退出门禁

每个阶段单独提交，先保全行为再迁移结构；任何阶段不得改变冻结 Core 语义或应用可观察行为。

### Stage E0 · Engineering Architecture Adjudication（已完成，e2e8479）

- **范围**：建立 `docs/engineering/architecture.md`（MEAS-001）与 `build-system.md`；冻结职责、目录分类、任务权威、工具边界、阶段门禁。
- **不做**：不修改 Rust 源文件、Cargo 清单、现有 UAH 代码、CI 工作流或冻结契约。
- **退出条件**：五个 E0 问题均有明确裁决；八条工程哲学与权威矩阵可审查；E1–E5 范围/门禁明确；导航文档指向本文件；无失效链接。

### Stage E1 · Xtask Foundation（已完成，35c4bcf）

- **范围**：新增 `xtask/` 包与 `.cargo/config.toml` 别名；建立 `xtask/tasks.toml`，将现有检查注册表与 CI 中的命令迁移为任务/Profile/effect；实现清单校验、任务/Profile 执行、失败即停止、`--dry-run`、`doctor`/`list`/`help`；建立 xtask 自身的清单/执行器测试。
- **边界**：不改变任何检查的语义与参数结果；不重排应用/工具目录；`.agents/checks/registry.toml` 不再作为第二权威（迁移后删除，同时更新调用方）；UAH 的 `verify` 移除或改为明确的迁移提示，不再执行任务。
- **退出条件**：`cargo xtask list` 覆盖迁移前所有可用检查；`cargo xtask` 执行结果与迁移前相同；非法任务 ID、重复 ID、未知 Profile、shell 元字符、路径逃逸和写任务混入验证 Profile 在执行前被拒绝；`--dry-run` 不产生副作用；`cargo fmt --check`/clippy/workspace tests 通过，现有检查证据一致。

### Stage E2 · Tool Separation（已完成，7323899）

- **范围**：将 `.agents/tools/uah` 迁至 `tools/meros-uah`，保留独立 Cargo workspace 与独立锁文件；UAH 移除任务执行与 Markdown 全仓库检查，保留 `check` 与 `validate`，按模块拆分源码；将 Markdown/文档检查迁入 `xtask/src/commands/docs.rs` 并在 `tasks.toml` 注册 `docs` 任务；从 `.agents/harness.toml` 移除 `checks`/`tool` 工程路径；同步 `.agents` 规则、技能、角色与策略引用；更新 `.gitignore`。
- **边界**：不改变 Harness JSON Schema `$id`、角色/技能/权限/适配验证语义；不改变 `validate` 输出契约；不改变应用行为；UAH 不再依赖任务注册表。
- **退出条件**：`.agents/` 下无 Rust 源码、无 Cargo 清单或构建产物；UAH 的 `check`、`validate` 及全部单元/集成测试通过；相同 Markdown fixture 在新 `docs` 检查下给出等价接受/拒绝结果；`.agents` 验证与 Xtask 文档检查互不依赖；文档链接检查通过。

### Stage E3 · Workspace Reorganization（已完成，ae7c21e）

- **范围**：将 `meros-repo-index` 迁至 `apps/`、`meros-equivalent-control` 迁至 `benchmarks/`；根 workspace 成员更新为 `crates/meros-core`、`apps/meros-repo-index`、`benchmarks/meros-equivalent-control`、`xtask`（UAH 保持独立）；集中 `[workspace.package]` 元数据、`[workspace.dependencies]` 与 `[workspace.lints]`；新增 `rust-toolchain.toml`；为应用/基准/xtask 设置 `publish = false`；同步任务清单中的路径/包名与文档；运行仓库索引更新任务刷新 `.meros/repo-index.csr`（显式 repository-write 任务）并提交。
- **边界**：不改变 Core 公共 API 与零依赖边界；不改变应用 CLI 行为、StoreId/状态语义或等价对照功能；MSRV 必须先经实际编译验证才写入声明。
- **退出条件**：根 workspace `cargo metadata --locked` 仅包含预期成员；`meros-core` 普通依赖与开发依赖仍为空；workspace tests、UAH 独立 tests、示例、Codec 验收、Repo Index check、等价对照正确性全部通过；目录与 Q1 分类一致；旧路径在文档/工作流/任务中的引用清零；`repo-index check` 对刷新后的状态返回 `ok`。

### Stage E4 · Unified CI（已完成，d2e24a0）

- **范围**：将 `.github/workflows/ci.yml` 缩减为检出、工具链（遵循 `rust-toolchain.toml` 与组件）、缓存/环境设置和 `cargo xtask ci`；新增 `.github/workflows/performance.yml`（`workflow_dispatch` + 定期计划）调用 `cargo xtask benchmark`；发布前检查通过本地或手动 `cargo xtask release-check` 执行；确认 `ci`/`performance` 的 effect 约束与本地一致。
- **边界**：不在 CI 中写命令列表或重复策略；CI 不自动发布/打 tag；不把性能噪声混入每次 push 的正确性检查；不改变 Xtask 任务语义。
- **退出条件**：本地 `cargo xtask ci` 与 CI 运行的是同一清单/同一 Profile；工作流 YAML 合法且只负责环境与调用；CI 的 task effect 校验拒绝写任务；GitHub Actions 账户条件恢复后，远端真实运行成功并记录证据；性能工作流可手动触发且不阻塞常规 CI。

### Stage E5 · Engineering Release（已完成，本次提交；记录见 release.md）

- **范围**：完整验收本地命令链（`help`/`doctor`/`list`/`check`/`verify`/`ci`/`docs`/`benchmark`/`repo-index`/`release-check`）；补全按实际需要形成的工程文档（workspace/testing/documentation/release）；同步 README、AGENTS、`.agents/context`、技能/规则与检查说明；确认发布检查只输出证据且不执行外部写入；记录 Meros Engineering System v1 的验证结果。
- **边界**：不自动创建 tag、发布 crate 或 GitHub release；维护者明确决定发布动作；不回头改变已完成阶段的语义边界；不引入工作流引擎或新 Runtime。
- **退出条件**：新开发环境仅凭工具链文件、Cargo 清单、Xtask 清单与文档即可复现快速/完整验证；`cargo xtask verify`/`ci` 与 CI 一致性已实证；`release-check` 只读且覆盖许可证/版本/包/锁文件/索引/文档条件；所有工程文档与仓库实际布局一致；Agent 技能明确知道用 Xtask 做工程任务、用 UAH 做 Harness 校验、用 Cargo 做直接构建；维护者确认 Engineering System v1。

## 8. 非目标与风险控制

- **不建设 Event Bus、Runtime、Planner、Scheduler**：Xtask 是普通 Rust 开发工具，不是 Meros 计算体系的运行时。
- **不把 Cargo 能力搬进 Xtask**：不重新实现依赖解析、目标发现、缓存、增量编译或并行编译。
- **不把 UAH 变成工程工具总管**：Harness 校验与结构化协议校验继续由 UAH 唯一拥有。
- **不让 Read-only 命令偷偷写入**：`check`/`verify`/`ci` 与 `release-check` 命令对应的 `release` Profile 不得调用 `repository-write` 或 `external` 任务；`repo-index update`/格式化修复/文档生成必须显式调用且可 `--dry-run`。
- **不把 CI 变成第二套构建脚本**：CI 只负责环境与调用；任务清单变更通过 Xtask 校验与测试传播到本地和 CI。
- **不一次性搬迁**：E2/E3 分步完成目录调整；每步保留回滚边界并同步任务路径、文档与仓库索引状态。
- **不虚构远端 CI 证据**：基线及 E4 远端 CI 失败的根因是 GitHub Actions 账户计费/额度条件而非仓库测试错误；E4/E5 区分本地同一 Profile 通过证据与尚未取得的远端绿色证据，并在 release.md 中如实标注外部阻塞。

## 9. 文档维护

- 本文件（MEAS-001）是工程体系架构的入口；[build-system.md](build-system.md) 记录 Xtask/任务体系的详细设计；[release.md](release.md) 记录 Stage E5 最终验证、MSRV/命令证据与 Engineering System v1 结论。
- `docs/philosophy.md` 与 `docs/architecture/meros-dynamic-engineering.md` 不因本裁决修改；计算语义与工程体系各自保持权威边界。
- 后续阶段仅在内容成熟时补充 `docs/engineering/workspace.md`、`testing.md`、`documentation.md`、`release.md` 等文档，不预建空文档。
- 修改工程架构分层/目录分类/工具边界时，先更新本文件并说明依据与阶段门禁；修改任务清单时，同步更新 `xtask/tasks.toml`、其测试与受影响的运维文档，不修改 Core 冻结契约。


## 10. Stage E5 验证与 Engineering System v1 结论

Stage E5 已在提交后的干净工作树与本地工具链上验证：`cargo xtask help/list/doctor/check/verify/ci/docs/benchmark/repo-index/release-check` 均可用，`check`/`verify` 分别对应 `quick`/`ci` 只读 Profile，`docs` 检查全部 Markdown 链接，`benchmark` 运行 Performance Profile，`repo-index` 校验/显式更新持久状态，`release-check` 在干净工作树完成最终只读/产物检查且不执行 tag/publish；UAH 仅保留 `check` 与协议 `validate`，`.agents/` 无工程源码。MSRV `1.88` 已由 Rust 1.88.0 对根 workspace 与 UAH 的实际编译验证确认。完整命令、结果与 CI 外部阻塞记录见 [release.md](release.md)。

**结论**：Meros Engineering System v1 正式确立；后续新增工程任务或工具须遵循本文件的八条工程原则与阶段门禁，更新 `xtask/tasks.toml` 与相应测试，不得重新在 `.agents/` 或 CI 中复制任务定义。
