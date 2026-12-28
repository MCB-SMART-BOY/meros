# 参与 Meros 开发

在[本周计划示例](crates/meros/examples/readme_demo.rs)的输出里，「写设计文档」为什么会出现两次？一次是因为 Lin 负责它，另一次是因为「实现核心」要等它完成。可以从改这一个标题开始，看看两处结果怎样跟着变，再去找读取它们的代码。

如果只想了解 Meros 能做什么，从[首页](README.md)和[上手指南](docs/guides/getting-started.md)读起。下面用的是你下载的仓库源码；只需会在终端运行命令、用编辑器查找文字，第一次练习用不到 Rust 语法。

本仓库维护 `meros` 的应用接口、DAG、兼容导出、一致性测试、规范和参考工具。底层实现与类型在 [libmeros](https://github.com/MCB-SMART-BOY/libmeros) 维护。修改底层行为时先在独立库补回归测试，在并列检出的工作区运行[下游对照](docs/engineering/verification.md#candidates)，按[职责划分](docs/engineering/architecture.md#modules)和[迁移对照](docs/guides/library-choice.md#migration)复核调用方。

<a id="report"></a>

## 报告问题

一般问题可在 [Issues](https://github.com/MCB-SMART-BOY/meros/issues) 提交最小复现。写清包版本或提交号、`rustc +stable -V`、运行目录、命令、预期和实测结果。用合成的两个对象和一条关系代替真实工作数据。涉及安全或隐私时，公开区只请求私下联络方式，等维护者提供渠道后再交细节。不要公开令牌、存档、私人路径或未脱敏日志。

## 在本地试一次小改动

用 [rustup](https://rustup.rs/) 安装 Rust。仓库的 [rust-toolchain.toml](rust-toolchain.toml) 选择 `stable` 通道，包含 rustfmt 和 Clippy。用 `rustup update stable` 获取最新稳定版，用 `cargo xtask doctor` 查看实际版本。开发和 CI 使用同一套 Cargo 任务。

练习请跟随[入门指南](docs/guides/getting-started.md)使用固定版本 `v0.5.0`。准备贡献改动时，用 [Git](https://git-scm.com/downloads) 检出主分支。已有源码可从检查提交号开始。

```sh
git clone --branch master https://github.com/MCB-SMART-BOY/meros.git meros
cd meros
git rev-parse HEAD
cargo +stable metadata --locked --format-version 1 > /dev/null
cargo +stable xtask quick
```

单独检出本仓库即可。根工作区和四个独立调用方的锁文件都记录了 crates.io 上 `libmeros 0.2.0` 的校验值。保留上面输出的提交号，方便复验。常规 CI 运行 `cargo +stable xtask verify`。打包前另按[发布检查](docs/engineering/verification.md#如何解读发布证据)准备图包缓存。

在仓库根目录（同时能看到 `Cargo.toml` 和 `xtask/tasks.toml` 的那一层）运行示例：

```sh
cargo run --locked -q -p meros --example readme_demo
```

`-p meros` 选中应用使用的包，`--example readme_demo` 选中其中的任务示例。`--locked` 使用仓库已记录的依赖版本，`-q` 减少构建日志。首次运行可能需要联网下载依赖。

1. 在输出中找 Lin 负责的两项工作和「实现核心」的前置任务。最后一行是 `一次失败的事务回滚后，任务数仍是 3`。示例故意把临时任务分给不存在的人，整组修改（事务）被撤销了，这就是回滚。
2. 打开 `crates/meros/examples/readme_demo.rs`，在第 4 步找到 `title: "写设计文档"`。只改引号里的标题，保存后重跑同一命令。检查两处是否都显示新标题、本周计划是否仍为三项。
3. 到第 7 步找两处 `query.get::<Task>`：两次查询各自找到任务编号，再用编号读同一项任务。想反过来查「改设计直接影响谁」，沿[查询路径](docs/engineering/architecture.md)往下看。

练习结束，用编辑器撤销自己刚才的改动。若正式修改示例，请一并更新引用它的文档，按实际运行结果逐字核对输出。

## 先决定改哪一层

| 你想改什么 | 从哪里开始 | 怎样判断改对了 |
| --- | --- | --- |
| 验证未发布的库 | 在升级下游锁文件前运行 [`cargo xtask candidates`](docs/engineering/verification.md#candidates)，核对两个构建实际使用的来源与特性 |
| 模型注册、业务键或恢复 | `cargo xtask replay` 先做本仓验证。手头有底层库和三个调用方时，可选[跨仓复验](docs/engineering/verification.md#replay) |
| 让同一项计算换环境或换数据来源 | 先看[可嵌入计算的设计范围](docs/proposals/libmeros.md)和[已有对照](docs/engineering/portable-computation.md) | 按[验证方法](docs/engineering/verification.md#portable)分别说明构建、执行、行为和成本。需要新包或新接口时，先比较现有写法 |
| 让另一个独立程序使用一项输出 | 先试[已有输出](docs/guides/compose.md)，再看[本地参考实现](tools/meros-proto/README.md) | 运行 `cargo xtask run fmt-proto lint-proto proto-tests evidence-index evidence-tests verify-evidence`，按[验证指南](docs/engineering/verification.md#interop)记录拒绝用例和接入成本 |
| 改动具名测试或观察格式 | [证据工具与两份清单](tools/meros-evidence/README.md) | `cargo xtask run verify-evidence verify-evidence-76`。保留原 73 项身份，用扩展清单核对额外 3 项 |
| 修改已映射的规范、测试或交付 | [义务表](tools/meros-audit/obligations.json)、[扩展映射](tools/meros-audit/plan76.json)、[Store 依赖](tools/meros-audit/store.json)与[采集说明](tools/meros-audit/README.md) | 核对条款、实际断言和实现调用后再登记摘要。运行 `cargo xtask run fmt-audit lint-audit audit-tests verify-route-evidence` 和 `cargo xtask smoke audit-refresh` |
| 改动查询路径或推导会话 | [调用方](tools/meros-audit/routes.json)、[会话依赖](tools/meros-audit/route-policy.json)与[对照](docs/engineering/budgets-routes.md#refresh) | 核对实现装配和实际读取入口，运行 `cargo xtask smoke audit-routes`。新增调用方要补齐采集、范围与独立预期值 |
| 修改实际调度表、调用声明或测试依赖 | [覆盖验证与补跑](docs/engineering/admission-coverage.md#discovery) | 安装 Rust 的 `llvm-tools`，运行 `cargo xtask smoke verify-guard` 和 `cargo xtask smoke audit-guard`。分别检查补跑清单和仍需复核的声明，保留测试版本审查 |
| 补说明、修链接 | [文档目录与维护位置](docs/README.md)；改文件名前用[文档索引](tools/evidence-index/README.md)反查 `docs/`、`specs/` 里的引用，其他位置用编辑器搜索 | 从原入口跟着做一遍，核对示例、版本和链接，保留历史测量条件 |
| 让应用更容易查数据或定位错误 | [`meros`](crates/meros/src/lib.rs) 把常用操作集中在一个入口，项目里也叫 facade。查[接口分工](docs/engineering/api-friction.md) | 运行对应示例和实际使用它的工具，检查返回值和错误信息 |
| 修复或替换底层实现 | 从[工程架构](docs/engineering/architecture.md)定位模块，对照[兼容矩阵](docs/architecture/compatibility.md)和[架构决策 MMAS-001](docs/architecture/mmas-001-modular-architecture.md) | 用测试先复现问题，再检查依赖方向，用[同一套行为测试](crates/meros-conformance/README.md)核对不同实现 |

**想改变规则本身？** 例如，让上面失败的事务仍然留下临时任务，会改变所有调用者可以依赖的结果。Meros 的核心（Core）把这类共同保证写在[冻结规范](specs/README.md)里。改变保证要先写清新旧行为、反例和受影响的调用方，形成正式决定（Stage A 裁决）；决定后再实现、测试并登记对应条款（Stage B）。修复实现使它符合已有规则时，直接用该规则和能复现的用例说明问题。

## 在仓库根目录验证

`cargo xtask` 是仓库[给 Cargo 配好的简写](.cargo/config.toml)，会运行仓库自带的 Rust 工具。[任务清单](xtask/tasks.toml)列出每项检查实际调用的命令。工程工具、测试和基准都用 Rust 编写。

- **改了文档**：运行 `cargo xtask docs` 检查仓库内的链接目标。另行点开章节链接；有示例就实际运行。
- **改了代码**：先跑能复现这次问题的测试，再用 `cargo xtask quick` 看关联功能是否仍正常。`cargo xtask smoke --list` 列出可单独运行的行为场景，`cargo xtask bench --list` 列出计时实验。
- **可移植性与主机线程**　修改[默认入口或其普通依赖](docs/engineering/facade-store.md#portable)时，安装 `riscv64gc-unknown-none-elf` 并运行 `cargo xtask profile portable`。它还会链接最小固件。有模拟器时用 `cargo xtask smoke firmware-virt` 启动。主机线程用 `cargo xtask smoke runtime` 核对。四个默认实现的综合检查和计时分别用 `cargo xtask smoke store-workload-check` 与 `cargo xtask bench store-workload`。
- **固件堆与回滚**　先用 `cargo xtask run firmware-heap-tests lint-budget-runner`。再用 `cargo xtask smoke firmware-budgets` 验证[连续读写和失败处理](docs/engineering/budgets-routes.md#failures)，核对每次终止前最后可读的状态。
- **写前预算**　运行 `cargo xtask run firmware-admission-tests lint-admission-runner` 和 `cargo xtask smoke firmware-admission`，检查[空闲总量、最大连续空间、拒绝后的状态及小提交](docs/engineering/admission-coverage.md#heap)。
- **定点失败**　运行 `cargo xtask run firmware-allocation-tests lint-allocation-runner` 和 `cargo xtask smoke firmware-allocation`。逐例核对[恢复条件](docs/engineering/allocation-history.md#recovery)，保留退出码，切勿用重启后的空库判断上次已经回滚。
- **写前预留与 Store 内部错误**　运行 `cargo xtask run fallible-store-tests check-fallible-store`。在模拟器分别运行 `cargo xtask smoke firmware-planned` 和 `cargo xtask smoke firmware-recovery`，逐例核对[拒绝、错误和终止](docs/engineering/reservations-reuse.md#heap)。
- **跨输入覆盖**　使用 `cargo xtask smoke audit-history` 验证历史组合，`cargo xtask smoke audit-reuse` 将采集和留出输入分开。保留[不读取覆盖的对照](docs/engineering/reservations-reuse.md#cost)以及完整重跑的回执。
- **联合固件和跨版补跑**　运行 `cargo xtask smoke firmware-joint`、`cargo xtask smoke audit-evolution`。对照同一次启动恢复后的索引、编号和后续提交。补跑须保留每个策略自己的历史，记录漏掉的修复和失败。计时前确认[测试产物目录相同](docs/engineering/rollback-evolution.md#cost)。
- **未知历史和运行时请求**　用 `cargo xtask smoke firmware-endurance` 检查保留组和连续拒绝，用 `cargo xtask smoke audit-runtime` 核对固定源码、可执行文件和[多位读者的总成本](docs/engineering/unknown-runtime.md#cost)。
- **准备交付**：`cargo xtask verify` 与 `cargo xtask ci` 运行同一套完整检查，包括独立工具。如果改动了任务组合或包版本，先运行 `cargo xtask evidence --write`，复查生成差异。

命令没跑起来或测试失败时，按[验证指南](docs/engineering/verification.md)找出失败的具体任务并单独重跑。提交修改时说明原问题、改后的可见结果、实际命令与结果、未跑的检查和原因。每个 Git 提交都要用 `git commit -s` 签署贡献者证明，含义见[许可条款](#licensing-and-contributions)。与代码助手协作时另见 [AGENTS.md](AGENTS.md)。

## 发布前

正常开发按上面的 `verify` 检查。复验 **0.5.0 已发物** 请[另行检出 `v0.5.0`](docs/engineering/verification.md#如何解读发布证据)。`published-audit` 比较已发源码和 README，图应用的打包还要求图包与注册表原件一致。主线编辑过图包 README 后，手动发行检查报告差异是预期行为。不要覆盖已发包，也不要跳过比对。

主线允许破坏性变更。切换接口时同步迁移调用方、测试和示例，删除旧实现、别名和双写路径。在[变更记录](docs/releases/changelog.md)写明替换方式。历史复现实验标明依赖来源。需要保留用户数据时由应用提供可核验的一次性转换，运行路径只维护当前格式。

Rust 把独立编译的库或程序叫作 crate。本仓库每个正式发布的库包各有版本，分别维护 README、CHANGELOG 和标准元数据。`cargo xtask release-check` 运行完整检查并验证打包结果。打标签、上传 crate 和创建 GitHub Release 由维护者分别执行。

[图包与主机库](docs/engineering/reservations-reuse.md#graph)在独立工具工作区。`meros-graph` 独立发布，主机包仍为 `publish = false`。变更时执行 `cargo xtask run graph-tests proto-tests check-proto-graph check-proto-serde package-graph`。发布前另用外部项目验证裸机图包和主机读写，确保传递 Rust 类型的两端使用同一依赖来源。

开发[独立 Cargo 应用](tools/cargo-impact-map/README.md)用 `cargo xtask run impact-dev`。验证发行附件时在对应标签运行 `cargo xtask impact-app`。任务从源码归档构建，解压主机二进制附件后，用两种命令入口检查同一批样本，再执行 `graph-impact` 与 `graph-diff`。用 `--out DIR` 保存通过检查的两个归档。已有同名文件时会拒绝写入。

复验旧版独立程序时，可按[单快照说明](tools/meros-proto/README.md#impact)和[双快照说明](tools/meros-proto/README.md#diff)指定 `CARGO_IMPACT_MAP_BIN` 及 `CARGO_IMPACT_MAP_DIR`。

## Licensing and contributions

- **Source code** under `crates/`, `xtask/`, `benchmarks/`, `tools/`, and code examples is licensed under **MIT OR Apache-2.0** (`LICENSE-MIT`, `LICENSE-APACHE`).
- **Standards and documentation** under `specs/` and `docs/` are licensed under **CC-BY-4.0** (`specs/LICENSE`).
- Contributions are accepted under those same licenses. Please sign off every commit with the Developer Certificate of Origin (DCO), using `git commit -s` (or adding `Signed-off-by: Your Name <you@example.com>` to the commit message):
  ```sh
  git commit -s -m "your message"
  ```
  Your sign-off certifies that you have the right to submit the contribution under the applicable project license. By submitting a pull request or patch you agree to license your contribution under the project's current licenses for that path.
- See [`docs/legal/trademark.md`](docs/legal/trademark.md) for the project name and official conformance mark policy.
