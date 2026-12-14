# Meros Build System Design

> **定位**：MEAS-001 的配套工程文档，记录 Xtask、`xtask/tasks.toml`、任务/Profile 执行模型与本地/CI/性能/发布入口的设计与最终状态。**状态**：Stage E0–E5 已完成，Engineering System v1 已确立（验证记录见 [release.md](release.md)）；E1 实现 Xtask Foundation，E2 完成工具分离，E3 完成 Workspace 重组，E4 统一 CI，E5 完成发布前验证。本文不改变 Core 语义、冻结 `specs/` 或应用行为。

## 1. 职责边界

| 组件 | 负责 | 不负责 |
| --- | --- | --- |
| Cargo | 包/目标发现、依赖解析、构建缓存、并行编译、测试执行、格式化/裁剪等底层工具调用、profile 与 feature | 项目级验证组合、文档链接检查、Harness 校验、发布策略 |
| Xtask | 读取并验证 `xtask/tasks.toml`；按固定顺序执行任务/Profile；校验 argv/effect/路径安全；`doctor`/`list`/`help`；内置文档与依赖边界检查入口 | 重新实现 Cargo；计算 Runtime；Agent Harness 校验；自动发布/打 tag |
| UAH | `.agents/` 声明式 Harness 的校验（`check`）与结构化协议校验（`validate`） | 读取/执行工程任务；全仓库 Markdown 检查；Cargo 命令编排 |
| CI 工作流 | 检出、工具链/缓存环境、触发器、最小权限、调用 `cargo xtask` | 维护任务命令列表、重复测试/示例/基准定义、自动发布 |
| 专用工具（`tools/`） | 各自工具职责（当前为 UAH） | 变成工程任务总管或通用工作流引擎 |
| 应用/基准（`apps/`、`benchmarks/`） | 通过自身 CLI/测试和 Core 公开 API 提供产品行为与对照证据 | 注册工程任务、驱动 Xtask 或 UAH 的内部流程 |

## 2. 文件布局与配置

E1–E3 逐步形成以下结构：

```text
.cargo/config.toml          # [alias] xtask = "run --package xtask --"
Cargo.toml                  # 根 workspace 元数据/共享依赖/共享 lints
Cargo.lock                  # 根 workspace 锁文件，纳入版本控制
rust-toolchain.toml         # stable + rustfmt + clippy；MSRV rust-version = 1.88
xtask/
├── Cargo.toml              # publish = false；不依赖 meros-core
├── tasks.toml              # 工程任务/Profile/effect 唯一权威
├── src/
│   ├── lib.rs              # 供内置检查与测试复用的库入口
│   ├── main.rs             # 最小入口，调用 CLI/runner
│   ├── cli.rs              # 参数解析与命令分派
│   ├── manifest.rs         # tasks.toml schema、校验与任务/Profile 解析
│   ├── runner.rs           # 顺序执行、dry-run、退出状态、失败即停止
│   └── commands/
│       ├── doctor.rs       # 环境/清单诊断（只读）
│       ├── check.rs        # 任务/Profile/便利入口
│       ├── docs.rs         # 全仓库 Markdown 链接/文档检查（已从 UAH 迁入）
│       ├── benchmark.rs    # 性能/基准 Profile 入口
│       ├── repository.rs   # 仓库索引任务入口（check/update 分离）
│       └── release.rs      # release-check 只读组合与证据输出
└── tests/
    ├── docs.rs             # 文档检查目标（调用 commands::docs）
    ├── boundaries.rs       # Core 依赖边界检查目标
    ├── release_metadata.rs # 发布元数据检查目标
    └── runner.rs           # 清单校验/dry-run/失败即停集成测试
```

- **不预建空模块**：目录是目标边界，具体文件在对应阶段按实际职责创建；`commands/*` 只承载 CLI 编排与内置检查，不另起工作流引擎。
- **内置检查仍用显式 argv**：`docs`、`core-dependency-boundary`、`release-metadata` 等由 xtask 自身实现的检查放在 xtask 库/测试目标中，`tasks.toml` 以 `cargo` argv 调用（例如 `cargo test --locked -q -p xtask --test docs`），因此 v1 不需要增加 `builtin` 任务类型、`sh -c` 或递归调用运行中的 xtask 二进制。
- `.cargo/config.toml` 只放 Cargo 别名，不写任务参数或业务策略。
- `xtask` 可使用成熟解析库（如 workspace 管理的 `serde`、`toml`，需要时 `serde_json`），但**不得依赖 `meros-core`**，也不得依赖 `meros-repo-index`/`meros-equivalent-control`/`meros-uah` 的代码。Xtask 不是 Meros 计算体系的消费者或 Runtime。
- 根 workspace 的 `[workspace.dependencies]` 只共享根成员（core、apps、benchmarks、xtask）使用的 crate 版本；`meros-core` 永远不引用这些依赖。UAH 保持独立 workspace/lock，独立管理其依赖版本。

### 工具链与 MSRV

- `rust-toolchain.toml` 声明 `channel = "stable"` 及 `components = ["rustfmt", "clippy"]`，与仓库根 `AGENTS.md` 的 rustup stable 约定一致。
- CI 与本地都从该文件和 `Cargo.lock` 出发；任务使用 `--locked`，避免解析漂移。
- **MSRV 必须经过真实构建/测试验证后再声明**，不得直接把 Edition 2024 的最低编译器版本当作项目 MSRV。E3 使用 Rust 1.88.0 实际 `cargo check --locked --workspace --all-targets` 与 UAH 独立检查通过后声明 `rust-version = "1.88"`；Cargo 1.87.0 会按 `rust-version` 拒绝该工作区。

## 3. CLI 契约

所有命令从仓库根运行；`cargo xtask ...` 由 `.cargo/config.toml` 别名展开。便捷命令是 `tasks.toml` 中任务/Profile 的稳定映射，不另藏逻辑：

| 命令 | 行为 | effect 约束 |
| --- | --- | --- |
| `cargo xtask help [command]` | 显示总览或某命令用法 | 只读；不执行任务 |
| `cargo xtask list` | 列出全部任务/Profile、说明、effect 与参数数组 | 只读；不执行任务 |
| `cargo xtask doctor` | 诊断仓库根、Cargo/rustc/组件、锁文件、`tasks.toml` 校验状态 | 只读；不得写仓库文件 |
| `cargo xtask check [--dry-run]` | 执行 Profile `quick` | 仅只读任务 |
| `cargo xtask verify [--dry-run]` | 执行 Profile `ci` | 仅只读任务 |
| `cargo xtask ci [--dry-run]` | 执行 Profile `ci`（CI 与本地同一入口） | 仅只读任务 |
| `cargo xtask docs [--dry-run]` | 执行任务 `docs` | 只读 |
| `cargo xtask benchmark [--dry-run]` | 执行 Profile `performance` | 只读/产物任务；不写仓库状态 |
| `cargo xtask repo-index check [--dry-run]` | 执行任务 `repo-index-check` | 只读 |
| `cargo xtask repo-index update [--dry-run]` | 执行任务 `repo-index-update` | `repository-write`，只能显式调用 |
| `cargo xtask release-check [--dry-run]` | 执行 Profile `release` | 只读/产物任务；不发布、不打 tag |
| `cargo xtask run <task-id>... [--dry-run]` | 执行一个或多个任务（全部校验后按序执行） | 按任务 effect；写任务也需显式调用 |
| `cargo xtask profile <name> [--dry-run]` | 执行任意已定义 Profile（`quick`/`ci`/`performance`/`release`） | 按 Profile 的 effect 约束校验 |

规则：

1. 未指定 `--dry-run` 时，先完成整份清单与选中目标的校验，再开始执行第一个任务；任何校验错误都在产生子进程副作用前返回非零。
2. `--dry-run` 打印将执行的完整 `argv`、任务 ID、effect、工作目录与顺序，然后退出 0；**不执行任何任务**。
3. 任务按 Profile 列表顺序**串行**执行；任务失败（非零退出、信号或启动失败）立即停止并返回非零，不运行后续任务。Cargo 内部的并行编译不受影响。
4. 所有子进程使用 `Command` + argv 数组直接启动，**禁止 `sh -c`、字符串拼接、shell 展开和隐式环境覆盖**；工作目录固定为仓库根，`tasks.toml` 不允许自定义 `cwd`/`env`。
5. `repo-index` 子命令没有默认动作；缺少 `check|update` 时报用法错误并非零退出，避免误触发写入。
6. `release-check`（Profile `release`）、`ci`、`verify` 永远不调用 `repository-write` 或 `external` 任务；`git tag`、`cargo publish`、GitHub release 不由 Xtask 执行，由维护者在检查通过后自行决定。

## 4. `xtask/tasks.toml` 清单协议（v1）

清单是工程任务与固定顺序 Profile 的唯一权威定义。v1 保持最小：

```toml
version = 1

[tasks.format]
description = "Check Rust formatting"
argv = ["cargo", "fmt", "--all", "--", "--check"]
effect = "read-only"

[tasks.repo-index-update]
description = "Update repository relation index"
argv = ["cargo", "run", "--locked", "-q", "-p", "meros-repo-index", "--", "update", "--state", ".meros/repo-index.csr", "--repo", "."]
effect = "repository-write"

[profiles.quick]
description = "Fast development checks"
tasks = ["format", "lint-workspace", "test-workspace"]
```

### 4.1 字段

任务：

| 字段 | 要求 |
| --- | --- |
| 任务 ID | `[tasks.<id>]` 键；非空，唯一，建议小写 kebab-case |
| `description` | 非空字符串，说明任务职责与验证目标 |
| `argv` | 非空字符串数组；`argv[0]` 在 v1 必须是 `cargo`（唯一可执行文件 allowlist）；参数原样传递 |
| `effect` | 必须为 `read-only`、`artifact`、`repository-write`、`external` 之一 |

Profile：

| 字段 | 要求 |
| --- | --- |
| Profile ID | `[profiles.<name>]` 键；非空，唯一 |
| `description` | 非空字符串 |
| `tasks` | 非空任务 ID 数组；固定执行顺序；ID 必须存在且不得重复；不支持嵌套 Profile、条件表达式、DAG、插件或并行调度 |

### 4.2 effect 定义

| effect | 含义 | 允许的产物/行为 | 典型任务 |
| --- | --- | --- | --- |
| `read-only` | 验证/检查，不有意修改仓库文件、提交状态或外部系统 | 可写 Cargo `target/` 缓存与系统临时文件；可读取仓库与工具链；不写 `.meros/`、文档或源文件，不发外部写操作 | `format`、`lint-*`、`test-*`、`docs`、`harness`、`repo-index-check`、`example-*`、`poc-codec-acceptance` |
| `artifact` | 生成本地构建/基准/打包产物，但不修改仓库源文件或提交状态，也不执行外部写入 | 可写 Cargo `target/`、release 基准输出、本地包检查产物；不得更新 `.meros/`、文档或 git | `scaling-bench`、`scaling-mechanisms`、`equivalent-control-bench`、`package-check` |
| `repository-write` | 有意修改仓库内文件（包括已提交的派生状态或生成文档） | 必须显式调用；不进入任何内置验证 Profile；必须支持 `--dry-run`；不得隐藏于 `check`/`verify`/`ci`/`release-check` | `repo-index-update`；未来文档生成任务 |
| `external` | 对外部系统产生写入/不可逆副作用（发布 crate、推送 git、创建 tag/release、修改远端配置） | v1 不实现；所有内置 Profile 禁止包含；若未来加入必须单独立项与审批，不能由 Xtask 默认或发布检查自动触发 | 无（由维护者在 Xtask 之外执行） |

补充：`read-only` 允许 Cargo 因编译/测试写 `target/` 缓存，这是构建系统行为，不等同于仓库状态写入；任务是否改变当前仓库文件以文件系统检查与评审为准。`repo-index-update` 是唯一修改已提交状态的内置任务，单独显式调用。

### 4.3 执行前校验

Xtask 在启动任何子进程前必须完成并报告全部校验错误：

- `version == 1`；未知字段拒绝（严格 schema），缺失/类型错误拒绝；
- 任务 ID 与 Profile ID 合法且唯一；`description` 非空；`argv` 非空、元素非空且不含 NUL/换行；
- `argv[0] == "cargo"`；所有参数拒绝 shell 元字符 `; | & \` $ < >` 与换行；
- **路径不逃逸**：不允许 argv 参数是绝对路径或含 `..` 路径组件，不允许 `cwd`/`env` 覆盖；所有相对路径从仓库根解析（`--repo .`、`.meros/...`、`tools/...` 等合法）；
- Profile 引用的任务 ID 全部存在且无重复；Profile 自身不循环（v1 不支持嵌套）；
- Profile effect 规则：`quick`/`ci` 仅允许 `read-only`；`performance`/`release` 仅允许 `read-only` 与 `artifact`；任何内置 Profile 不得包含 `repository-write` 或 `external`；
- 内置入口/任务映射完整：`check`/`verify`/`ci`/`docs`/`benchmark`/`repo-index`/`release-check` 引用的 Profile/任务必须存在，否则在运行前报错。

运行器还必须：

- 打印任务摘要（ID、effect、实际 argv、退出码）；失败信息包含任务 ID 与退出状态；
- 不根据环境变量改变任务选择或 effect 校验；不自动重试；不吞掉子进程退出码；
- 保持 `xtask` 自身测试覆盖所有上述拒绝分支，以及 `--dry-run` 零副作用（fixture 临时仓库）。

## 5. 初始任务目录与 Profile 组合

以下为冻结并已落地的任务分类与 Profile 组合；`xtask/tasks.toml` 是完整命令参数的唯一权威（当前 28 个任务、4 个 Profile），本文不再复制完整 argv 以防止漂移。迁移时已为旧 ID 提供显式文档映射（例如 `repo-index` → `repo-index-check`，`equivalent-control` → `equivalent-control-test` / `equivalent-control-bench`；`test-core`、`lint-core`、`check-core`、`harness*`、示例/基准任务 ID 保持语义对应），并同步所有引用和文档。

### 5.1 任务清单（按职责）

| 任务 ID | effect | 职责/对应行为 |
| --- | --- | --- |
| `format` | `read-only` | `cargo fmt --all -- --check` |
| `fmt-harness` | `read-only` | 独立 workspace 的 `tools/meros-uah` 格式检查（已更新至新路径，ID 保持用于迁移） |
| `check-core` | `read-only` | `cargo check -p meros-core`（供定向验证使用） |
| `lint-core` | `read-only` | `cargo clippy -p meros-core --all-targets -- -D warnings` |
| `lint-workspace` | `read-only` | 根 workspace 全 targets clippy `-D warnings` |
| `lint-harness` | `read-only` | UAH 独立 workspace clippy `-D warnings` |
| `test-core` | `read-only` | `cargo test -p meros-core`（定向使用） |
| `test-workspace` | `read-only` | 根 workspace 全部测试（含 Core、消费者、等价对照、xtask） |
| `harness-tests` | `read-only` | UAH 独立 workspace 测试 |
| `core-dependency-boundary` | `read-only` | 验证 `LICENSE` 存在且 `meros-core` 普通/开发依赖表均为空；由 xtask 的 `boundaries` 检查目标经显式 `cargo` argv 实现，替代 CI 中 Python 内联检查 |
| `docs` | `read-only` | 全仓库 Markdown 链接/文档检查；从 UAH 迁移到 `xtask/src/commands/docs.rs`，由 xtask 的 `docs` 测试目标经显式 `cargo` argv 调用，保留原有接受/拒绝语义 |
| `harness` | `read-only` | `cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- check` |
| `example-tour` | `read-only` | `examples/tour.rs` 运行检查 |
| `example-poc` | `read-only` | `examples/poc.rs` 运行检查 |
| `example-poc-knowledge` | `read-only` | M-009 PoC A 真实文件运行检查 |
| `example-poc-collab` | `read-only` | M-009 PoC B 真实文件运行检查 |
| `example-poc-analysis` | `read-only` | M-009 PoC C 真实文件运行检查 |
| `example-plain-baseline` | `read-only` | 历史普通 Rust 基线示例运行检查（仅运行，不扩展） |
| `poc-codec-acceptance` | `read-only` | 三个 PoC 独立进程 save/load 验收测试 |
| `repo-index-check` | `read-only` | 从提交的 `.meros/repo-index.csr` 检查仓库索引未漂移 |
| `repo-index-summary` | `read-only` | 对持久化状态执行 `query summary` 输出（CI 证据） |
| `repo-index-update` | `repository-write` | 显式刷新 `.meros/repo-index.csr`；不在任何内置 Profile 中 |
| `equivalent-control-test` | `read-only` | 等价对照正确性测试（普通 CI 使用） |
| `scaling-bench` | `artifact` | release 规模性能基线（`scaling` ignored 测试） |
| `scaling-mechanisms` | `artifact` | release 机制级基线（`scaling_mechanisms` ignored 测试） |
| `equivalent-control-bench` | `artifact` | 等价对照 release 性能测量（仅 Performance Profile） |
| `release-metadata` | `read-only` | 许可证、版本、workspace/包元数据、锁文件与发布边界一致性检查；由 xtask 的 `release_metadata` 检查目标经显式 `cargo` argv 实现 |
| `package-check` | `artifact` | 本地包清单/打包检查（不访问或修改外部 registry，不执行发布） |

说明：`check-core`/`lint-core`/`test-core` 保留用于聚焦验证；完整 Profile 使用 workspace 级任务以避免遗漏其他成员。`fmt-harness`/`lint-harness`/`harness-tests` 在 E2 后仍指向 UAH 工具，路径在 `tasks.toml` 唯一维护。

### 5.2 Profile 组合（固定顺序）

| Profile | 任务列表（按执行顺序） | 说明 |
| --- | --- | --- |
| `quick` | `format` → `lint-workspace` → `test-workspace` | 日常快速检查；不含 UAH/文档/性能/写入；与用户提出的 quick 语义一致，约等于现有 `cargo xtask check` |
| `ci` | `format` → `fmt-harness` → `lint-workspace` → `lint-harness` → `core-dependency-boundary` → `test-workspace` → `harness-tests` → `harness` → `docs` → `repo-index-check` → `repo-index-summary` → `example-tour` → `example-poc` → `example-poc-knowledge` → `example-poc-collab` → `example-poc-analysis` → `example-plain-baseline` → `poc-codec-acceptance` → `equivalent-control-test` | 完整正确性/集成验证；包含现有 CI 缺少的 UAH 自身检查/测试与文档检查；不包含性能测量与发布动作 |
| `performance` | `scaling-bench` → `scaling-mechanisms` → `equivalent-control-bench` | release 性能与等价性能测量；手动/定期运行，不阻塞普通 push |
| `release` | 与 `ci` 相同的正确性任务（保持顺序）→ `release-metadata` → `package-check` | 由 `cargo xtask release-check` 调用；发布前只读/产物检查；不执行 `git tag`、`git push`、`cargo publish` 或 GitHub release |

- Profile 组合在 `tasks.toml` 中显式列出，不通过隐式嵌套或插件生成；Xtask 校验 `release` 必须包含全部 `ci` 任务且不包含被禁止 effect。若后续要避免重复清单，必须在保持单一来源与校验不变的前提下作为显式设计变更，不在 v1 引入 DAG。
- 对同一 Cargo 目标可能被 Profile 中多个任务重复调用（如 workspace 测试与具名验收测试），这是明确、可观察的验证证据，不通过隐藏的跳过机制优化；如实际耗时成为问题，由后续裁决拆分目标或在明细中记录去重，而非在 CI 另写命令。
- `quick` 与 `ci` 的差别只在覆盖范围，不改变任务/effect 定义；`verify` 与 `ci` 是同一 `ci` Profile 的两个调用名称，确保本地与远端一致。

## 6. CI 与 Profile 映射

### 6.1 `.github/workflows/ci.yml`（E4 已落地，当前配置）

```yaml
name: CI
on:
  push:
    branches: [master]
  pull_request:
  workflow_dispatch:

jobs:
  verify:
    runs-on: ubuntu-latest
    permissions:
      contents: read
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
      - name: Verify Meros
        run: cargo xtask ci
```

- 工具链步骤必须与仓库 `rust-toolchain.toml` 一致（若工具链文件已存在，CI 配置不得覆盖为不同版本）；YAML 只保留检出、环境/工具链、缓存（若使用）和单一 Xtask 调用。
- 不再出现 Python heredoc、`for` 示例循环、直接 `cargo test/clippy/fmt` 命令或性能基准命令。
- 权限最小化（`contents: read`）。

### 6.2 `.github/workflows/performance.yml`（E4 已落地，当前配置）

- 触发：`workflow_dispatch` 与定期 `schedule`（例如每周一次）；不绑定每次 push/PR。
- 步骤同样准备工具链/环境后调用 `cargo xtask benchmark`；输出/保存基准记录可作为工作流 artifact，但不得修改仓库状态或触发发布。

### 6.3 本地与 CI 的一致性

- 本地 `cargo xtask ci` 与 CI 调用的 `cargo xtask ci` 读取同一 `xtask/tasks.toml`、同一锁文件、同一工作目录；CI 不设置改变任务选择的额外环境变量。
- `cargo xtask doctor` 在本地诊断工具链/清单/锁文件；CI 失败仍以实际 `cargo xtask ci` 退出码为准。
- 发布前检查由维护者在本地或手动工作流执行 `cargo xtask release-check`（Profile `release`）；即使通过，也不自动执行 tag/publish/release。`package-check` 使用 `cargo package --list`，按 Cargo 语义要求包内容无未提交改动（影响包的清单/源码 dirty 时按预期失败，干净工作树通过）。远端 CI 绿色证据是 E4/E5 门禁的一部分；GitHub Actions 账户/计费条件恢复前，只能记录本地实测证据并明确标注远端未验证。

## 7. Xtask 测试与验收要点（已实现并验证）

- **清单解析/校验单测**：合法最小清单；缺失/未知字段；重复任务/Profile ID；空 argv；非 `cargo` 可执行文件；shell 元字符；绝对路径/`..` 路径；未知 Profile 引用；重复/空 Profile 任务；写任务混入 `quick`/`ci`；`external` 任务被任何内置 Profile 引用。
- **执行器单测/集成测试**：成功任务顺序执行；失败立即停止且后续任务未启动（用临时 fixture 和可观察文件/退出码）；`--dry-run` 只打印、零副作用；`doctor`/`list`/`help` 只读；错误在副作用前返回非零。
- **迁移回归**：现有全部检查任务可通过 Xtask 运行且结果与迁移前一致；UAH 的 `check`/`validate` 测试仍通过；`docs` 检查移植自 UAH 的 Markdown 正反 fixture；`repo-index-check` 对提交状态返回 `ok`，`repo-index-update` 只在显式调用时更新状态；`equivalent-control-test` 保持等价断言数，`equivalent-control-bench` 只在 `performance` Profile。
- **工程体系自身**：`cargo fmt --all -- --check`、workspace clippy `-D warnings`、workspace tests（234 passed / 3 ignored）、UAH 独立 tests 均通过；CI/Performance YAML 解析合法；文档链接检查通过；`cargo xtask release-check` 在干净工作树通过。实际记录见 [release.md](release.md)。
