# Meros Engineering System v1 — Stage E5 验证记录

> **状态**：**Meros Engineering System v1 已确立**（2026-12-14，基线 `c73b8ac`）。本记录汇总 Stage E0–E5 的独立提交、退出条件、本地实测命令与结果、MSRV 验证、CI 状态与已知外部阻塞，作为 [MEAS-001](architecture.md) 与 [build-system.md](build-system.md) 的发布前验收证据。本记录不修改 Core 语义、冻结 `specs/`、Agent Harness 外部 Schema 或应用行为。

## 1. 阶段记录与独立提交

| 阶段 | 提交 | 内容摘要 | 退出验证 |
| --- | --- | --- | --- |
| **E0** | `e2e8479` | 建立 `docs/engineering/architecture.md`（MEAS-001）与 `build-system.md`；八条工程哲学、五个裁决问题与 E0–E5 门禁 | MEAS-001 文档、导航与链接检查通过；无 Rust/Cargo/CI/specs 改动 |
| **E1** | `35c4bcf` | 新增 `xtask/`、`.cargo/config.toml` 别名与 `xtask/tasks.toml`；清单/Profile/effect/argv 校验与 CLI | `cargo xtask` 任务/Profile 执行、dry-run、失败即停与非法清单拒绝测试通过 |
| **E2** | `7323899` | UAH 迁至 `tools/meros-uah` 并拆分为 cli/config/discovery/validation 模块；只保留 `check` 与 `validate`；文档检查迁入 Xtask；删除旧检查注册表；`.agents/` 回归声明式 Harness | UAH 单元/协议测试、Harness check、Xtask docs、workspace/PoC/Codec 验收与 repo-index check 通过 |
| **E3** | `ae7c21e` | Workspace 重组为 `crates/`、`apps/`、`benchmarks/`、`tools/`、`xtask/`；集中 workspace 元数据/依赖/lints；新增 `rust-toolchain.toml` 与 MSRV 1.88；刷新仓库索引 | `cargo metadata` 成员符合预期、Core 零依赖、`cargo +1.88.0 check` 通过、workspace/UAH 测试与 `xtask verify` 通过 |
| **E4** | `d2e24a0` | CI 缩减为环境 + `cargo xtask ci`；新增 `performance.yml` 手动/定期运行 `cargo xtask benchmark`；发布前检查不自动 tag/publish | `cargo xtask ci` 与 `cargo xtask benchmark` 通过；工作流 YAML 解析合法；repo-index check 通过 |
| **E5** | 本记录提交 | 完成最终命令链验收、MSRV/文档/索引/发布前检查记录与 Engineering System v1 文档收敛 | 见 §3–§5；`cargo xtask release-check` 在干净工作树通过 |

## 2. 工程体系最终形态

- **计算库**：`crates/meros-core`（Safe Rust、零普通依赖、零开发依赖、MIT；公开语义与冻结 [`specs/`](../../../specs/) 未变）。
- **应用**：`apps/meros-repo-index`（持续消费者，`publish = false`，`serde_json`/`toml`，持久状态 `.meros/repo-index.csr`）。
- **研究/性能对照**：`benchmarks/meros-equivalent-control`（`publish = false`，功能正确性进入普通 CI，release 性能测量只进入 Performance Profile）。
- **工具**：`tools/meros-uah`（独立 Cargo workspace 与独立 `Cargo.lock`，有意隔离 `jsonschema` 依赖树；只做 Harness `check` 与协议 `validate task|result|handoff|evidence`）。
- **工程编排**：`xtask/`（不依赖 `meros-core`；读取并校验 [`xtask/tasks.toml`](../../../xtask/tasks.toml)；28 个任务、4 个 Profile：`quick`/`ci`/`performance`/`release`；只使用 `cargo` argv、无 shell、执行前校验、失败即停、`--dry-run`）。
- **声明式 Harness**：`.agents/` 仅保留 context、rules、roles、skills、workflows、protocols、schemas、policies、evals、knowledge、adapters 配置与文档；无 Rust 源码或 Cargo 清单。Harness Schema `$id`（`https://meros.dev/uah/v1/...`）与 `validate` 契约保持兼容。
- **工具链与配置**：`.cargo/config.toml` 只定义 `xtask = "run --package xtask --"`；`rust-toolchain.toml` 固定 stable、`rustfmt`、`clippy`；根 `Cargo.toml` 集中 `[workspace.package]`（version、edition 2024、MIT、repository、`rust-version = "1.88"`）、`[workspace.dependencies]`、`[workspace.lints.rust]`/`clippy`；`tools/meros-uah` 显式 exclude 并保留独立配置。
- **文档权威**：工程体系裁决与设计在 `docs/engineering/`；`docs/philosophy.md` 未修改；既有七份冻结与 `codec-and-identity.md` 均未修改；Agent Skills/规则/上下文已指向 `cargo xtask` 与 `tools/meros-uah`。

## 3. 最终命令链实测记录（E5 干净工作树）

| 命令 | 结果 | 证据摘要 |
| --- | --- | --- |
| `cargo xtask help` | 成功 | 输出统一入口与子命令；仅打印帮助，不执行任务 |
| `cargo xtask list` | 成功 | 列出 28 个任务与 4 个 Profile、effect、完整 argv；只读 |
| `cargo xtask doctor` | 成功 | `doctor: ok (28 tasks, 4 profiles)`；报告 rustc/cargo/rustfmt/clippy 版本；校验清单与必需文件 |
| `cargo xtask check` | 成功 | 执行 `quick`：`format` → `lint-workspace` → `test-workspace`；退出后工作树无修改（无 `.meros/` 等写入） |
| `cargo xtask verify` | 成功 | 执行 `ci` 完整只读验证；见下条相同 Profile |
| `cargo xtask ci` | 成功 | 同一 `ci` Profile：fmt/workspace 与 UAH clippy、Core 依赖边界、workspace/UAH 测试、Harness check、docs、repo-index check/summary、6 示例、Codec Acceptance、Equivalent Control 正确性；全部 exit=0 |
| `cargo xtask docs` | 成功 | `docs` 任务运行 `xtask` 文档测试 3 项通过；全仓库 Markdown 链接无缺失/逃逸/符号链接违规 |
| `cargo xtask benchmark` | 成功 | 执行 `performance`：`scaling-bench`、`scaling-mechanisms`、`equivalent-control-bench`；两档等价规模各 44,490 次断言一致通过，release 性能输出正常 |
| `cargo xtask repo-index check` | 成功 | `ok store=meros-repo-index-v1 revision=10 entities=153 facts=12 relations=93` |
| `cargo xtask repo-index update --dry-run` | 成功（未执行） | 打印显式 `[repository-write] repo-index-update` 计划命令并 `dry-run`，不修改 `.meros/repo-index.csr` |
| `cargo xtask repo-index`（无子命令） | 按显式条件失败 | 非零退出并给出 `repo-index <check\|update>` 用法；不会默认写入 |
| `cargo xtask release-check` | 成功（干净工作树） | 执行 `release`：完整 `ci` 任务 + `release-metadata` + `package-check`；`package-check` 列出 `meros-core` 包内容，exit=0；不执行 tag/publish |
| `cargo package --list`（清单/Cargo.toml 有未提交改动时） | 按显式条件失败 | Cargo 拒绝包含未提交改动的包内容（E1 实测 Cargo.toml dirty 时 exit 101）；发布前应保持包相关改动已提交；仅包外文档变更时本次实测仍可通过 |
| `cargo xtask run format check-core --dry-run` | 成功（未执行） | 多个任务 ID 在执行前全部校验并按序打印；`--dry-run` 无副作用 |
| `cargo xtask run unknown --dry-run` | 按显式条件失败 | 在任何子进程前报 `unknown task id before side effects` |
| UAH `check` | 成功 | `cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- check` → `check: ok` |
| UAH `validate` | 成功/按预期拒绝 | 对 task/result/handoff/evidence 正例输出 `validate <kind>: ok`；非法证据负例非零退出；UAH 自身 9 项单元测试 + 1 项协议集成测试通过 |
| UAH `verify` | 按迁移提示失败 | 不读取任务清单、不执行命令；提示迁移到 `cargo xtask verify` / `cargo xtask run <task-id>` |
| `cargo test --locked --workspace` | 成功 | **234 passed / 0 failed / 3 ignored**（ignored 为 release scaling/mechanism/既有状态机项）；含 Core、repo-index 5 项、equivalent-control 6 项、xtask 15 项测试 |
| `cargo clippy --locked --workspace --all-targets -- -D warnings` | 成功 | 根 workspace 全 targets 无警告；UAH 独立 workspace 同样通过（`lint-harness`） |
| `cargo fmt --all -- --check` | 成功 | 根 workspace 与 UAH 独立 workspace（`fmt-harness`）格式一致 |
| `export-json` | 成功 | `meros-repo-index export-json` 输出确定性 JSON，`python3 -m json.tool` 校验通过；repo-index 5 项测试通过 |

### MSRV 与工具链验证

```sh
cargo +1.88.0 check --locked --workspace --all-targets   # 成功
cargo +1.88.0 check --locked --manifest-path tools/meros-uah/Cargo.toml --all-targets   # 成功
cargo +1.87.0 check --locked --workspace --all-targets   # 按 rust-version 拒绝（EXIT 101）
```

声明 `rust-version = "1.88"` 前已用实际 Rust 1.88.0 编译验证根 workspace 与 UAH；未直接把 Edition 2024 的最低版本当成 MSRV。当前 stable 工具链（1.100.1）也通过全部检查。

## 4. CI 与发布边界

- **CI 配置**：[`.github/workflows/ci.yml`](../../../.github/workflows/ci.yml) 只包含检出、stable + `rustfmt`/`clippy` 环境、最小权限与单一 `cargo xtask ci` 调用；不含 fmt/clippy/tests/examples/bench 命令定义。
- **Performance 配置**：[`.github/workflows/performance.yml`](../../../.github/workflows/performance.yml) 仅 `workflow_dispatch` 与每周计划触发 `cargo xtask benchmark`，不阻塞每次 push/PR。`equivalent-control` 正确性测试 `equivalent-control-test` 在普通 CI 中；release 性能测量 `equivalent-control-bench` 只属于 Performance。
- **发布检查**：`cargo xtask release-check` 使用只读/产物任务，不包含 `repository-write`/`external` 任务；不自动创建 Git tag、不 `git push`、不 `cargo publish`、不创建 GitHub release。维护者确认检查通过后再自行执行发布动作。
- **agent 工作流**：UAH `check`/`validate` 负责 Agent Harness 与协议验证；工程任务统一通过 `cargo xtask`（`tasks.toml`）与 Cargo 直接构建；Skills、Rules、Context、README 已同步。

### 已知外部阻塞：GitHub Actions 运行环境

- 基线运行 `49317489145`（`c73b8ac`）在步骤开始前失败，check-run 注解为 GitHub 账户计费/额度条件（非仓库检查失败），该运行没有代码失败日志。
- E4 工作流推送后的运行 `49325462950`（`d2e24a0`）在步骤开始前同样被 GitHub 以相同账户计费/额度条件拒绝；因此**尚未取得远端 GitHub Actions 绿色运行**。工作流本身只调用本地已通过的同一 `cargo xtask ci` 命令；远端执行环境恢复后需重新触发并记录绿色证据。本记录不把本地通过冒充远端 CI 通过。

## 5. 结论与后续约束

1. **Meros Engineering System v1 确立**：工程分层、Workspace 分类、任务唯一权威、Xtask/UAH 边界、本地/CI/性能/发布共用机制均由 MEAS-001 与实现/测试固定。
2. **不变量保持**：`meros-core` 零依赖、Safe Rust、冻结语义/既有 `specs/` 未改；`tools/meros-uah` 协议 Schema `$id` 与 validate 契约保持兼容；`.agents/` 不再包含工程源码或任务执行器。
3. **唯一权威维护**：新增/修改工程任务只改 `xtask/tasks.toml` 并运行 `cargo xtask` 清单/执行器测试；新增工程工具先按 MEAS-001 八条原则判断归属，禁止把命令列表复制回 CI 或 `.agents/`。
4. **发布纪律**：维持 tag/publish 由维护者显式执行；发布前运行 `cargo xtask release-check`（干净工作树），性能基线按需运行 `cargo xtask benchmark`；不得把本地验证记录写成未经实测的远端 CI 结果。
5. **后续工作**：仅在真实需求出现时按 MEAS-001 阶段/E 系列变更流程新增工程文档（workspace/testing/documentation）或工具；计算语义演进仍走 `specs/` 的 Stage A/B 流程。
