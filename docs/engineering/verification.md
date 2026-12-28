# 怎样验证一次修改

如果改的是链接，就检查读者能不能打开它；如果改的是事务，就要检查写到一半出错后还能查到什么。先挑一项能暴露这次错误的检查，确认它实际跑到了，再决定还要覆盖哪些调用方。

本仓库的 [`meros`](../../crates/meros/Cargo.toml)、[`meros-core`](../../crates/meros-core/Cargo.toml) 和 [`meros-conformance`](../../crates/meros-conformance/Cargo.toml) 共用 crates.io 的 `libmeros 0.2.0`。先在根目录执行 `cargo +stable metadata --locked --format-version 1`，随后运行 `cargo +stable xtask verify`。常规检查含同仓图应用的 `impact-dev`，独立归档检查另外要求上游已发布。[依赖检查](dependencies.md#检查一次变更)核对实际选中的来源和功能。在 [libmeros 的独立仓库](https://github.com/MCB-SMART-BOY/libmeros)里可运行 `cargo xtask quick` 检查计算库自身，用 `cargo xtask portable` 验证两种裸机配置。

## 第一次运行

按[贡献指南](../../CONTRIBUTING.md)准备最新稳定版 Rust。根工作区和独立的图应用都使用 `stable` 通道。在其他工具目录工作时，从仓库根目录执行对应的 `cargo xtask` 任务。打开同时包含 `Cargo.toml` 和 `xtask/tasks.toml` 的仓库根目录。Cargo 是 Rust 的构建和测试工具；`cargo xtask` 是仓库[预设的简写](../../.cargo/config.toml)，用来运行项目自己的检查。

```sh
cargo xtask doctor
```

它会核对仓库文件、编译器、Cargo、格式工具 rustfmt 和代码检查工具 Clippy。若找不到 `xtask`，先确认所在目录和 `.cargo/config.toml`；若缺少 rustfmt 或 Clippy，可用 `rustup component add rustfmt clippy` 补齐。环境检查通过后，按改动选择下面一条路径。

**改了文档或示例。** 运行 `cargo xtask docs`。它检查仓库 Markdown 中能识别的行内链接，看目标文件或目录是否存在、是否越出仓库；跳过围栏代码块、网页地址和 `#` 后的章节名。若提示目标缺失，按报告中的**来源文件和行号**打开链接，从该文件所在目录计算相对路径。改过标题还要手动点开指向该节的链接。

文档检查还会逐字比较项目首页、门面包 README 的第一段 Rust 程序与 [links.rs](../../crates/meros/examples/links.rs)。该文件同时进入门面的 Rustdoc。改动后运行 `cargo +stable test --locked -p meros --doc`，在主线根目录运行 `cargo +stable run -q --locked -p meros --example links`，再用空目录按首页从 crates.io 试一次。`v0.5.0` 标签的 `links` 示例只查单次引用，读者复验新版教程请复制首页程序。

修改[标准索引](../../specs/README.md)时，先核对八份冻结文件、规范条款和测试映射。仅更新导航也会改变输入摘要。复核后用 `sha256sum specs/README.md` 重算，逐项检查[登记表](../../tools/meros-audit/obligations.json)差异，运行 `cargo +stable xtask smoke verify-store-evidence`。摘要相符只证明输入未变，不能替代语义复核。

`xtask docs` 本身不会运行示例。比如改了[任务示例](../../crates/meros/examples/readme_demo.rs)，再运行 `cargo run --locked -q -p meros --example readme_demo`，逐字核对引用的输出。要核对 Rust 源码注释生成的接口文档，运行 `cargo xtask run docs-build`，警告也会导致失败。

**改了应用入口或升级了计算库。** 运行 `cargo test --locked -p meros --test shared_store`。这组[跨入口测试](../../crates/meros/tests/shared_store.rs)把 `libmeros::Store` 交给 `meros::Links`，保留同一对端点上的两条关系，核对按角色查询、失败后整笔回滚和重试时编号不复用。

**改了写入行为。** 例如，任务创建了，分配给不存在的负责人却失败了。把两步放在同一笔事务里，失败后应撤销这笔修改。要查回滚时查询索引、修订号是否一起恢复，可以单跑[事务测试](../../crates/meros-core/tests/transaction.rs)中的一项。

```sh
cargo test --locked -p meros-core --test transaction explicit_rollback_restores_objects_indexes_and_revision -- --exact
```

`-p` 选包，`--test transaction` 选该包的 `tests/transaction.rs`，后面是测试名。`--` 把余下选项传给测试程序，`--exact` 要求名字完全匹配。这个测试主动要求撤销，检查数据、索引、修订号和已发编号；要覆盖写入出错后的自动撤销，去掉测试名和 `-- --exact`，运行整个文件。

<a id="replay"></a>

## 模型、业务键和五个仓库的联合复验

只改 Meros 时，在当前开发版根目录运行 `cargo xtask replay`。任务来自 [replay 检查清单](../../xtask/tasks.toml)。[五项任务](verification.generated.md)中的第一项 `model-contracts` 执行模型、业务键和共享 Store 三个测试目标，再运行 [keyed](../../crates/meros/examples/keyed.rs)、[shift_handoff](../../crates/meros/examples/shift_handoff.rs)、[review](../../crates/meros/examples/review.rs) 和 [recover](../../crates/meros/examples/recover.rs) 四个示例。常规 CI 通过工作区测试覆盖这些目标，另行执行示例各一次。无需检出其他仓库。

要一起复验底层库和三个独立程序，在 Linux 上准备含各自 `xtask` 的可信开发版检出、Git、tar 和一个旧版 mcbtodo 可执行文件。以下示例在 Meros 根目录运行，假定 `libmeros`、`meros-repo-index`、`meros-collections` 与 `mcbtodo` 都在上一级目录。首次获取旧程序可下载 [0.7.2 发行包](https://github.com/MCB-SMART-BOY/mcbtodo/releases/tag/v0.7.2)并核对同名校验文件，或用第一行安装到独立目录。旧程序保留在候选构建目录之外即可重复使用。

```sh
cargo install --locked --version '=0.7.2' --root target/baseline-0.7.2 mcbtodo
cargo xtask replay --projects .. --before v0.4.2 --after v0.4.3 \
    --baseline target/baseline-0.7.2/bin/mcbtodo
```

加 `--candidate 文件路径` 可复验已构建的 mcbtodo，否则由 mcbtodo 仓库构建候选程序。用 `--dry-run` 检查参数、解析 Git 版本并打印计划，不启动测试或调用方。两个 Git 版本取自当前 Meros 仓库，先固定为提交再交给两个工具。请选有同键事实冲突的版本，例如上面的包版本变化。检出要含对应历史。当前流程不会自动下载历史、切换分支或改写索引。

| 在哪个仓库执行 | 复用的检查 | 单独重跑 |
| --- | --- | --- |
| meros | 模型、业务键、共享 Store、换班时的订阅身份、人审提议与恢复 | `cargo xtask replay` |
| [libmeros](https://github.com/MCB-SMART-BOY/libmeros) | 跨进程恢复、快照读取和事务回滚 | `cargo xtask replay` |
| [meros-repo-index](https://github.com/MCB-SMART-BOY/meros-repo-index) | 拒绝事实冲突且不动输入，更新后合并的 CSR 和 JSON 要与新建索引逐字节相同 | `cargo xtask replay --repo ../meros --before v0.4.2 --after v0.4.3` |
| [meros-collections](https://github.com/MCB-SMART-BOY/meros-collections) | 用 Git 的文件路径和内容标识核对集合运算、抽样收录路径及双向撤回影响 | `cargo xtask replay --repo ../meros --before v0.4.2 --after v0.4.3` |
| [mcbtodo](https://github.com/MCB-SMART-BOY/mcbtodo) | 在隔离的样例库中核对过期提交、依赖解锁、重启与投影记录 | `cargo xtask replay --baseline ../meros/target/baseline-0.7.2/bin/mcbtodo` |

上述 `replay` 命令沿用各仓库的依赖。验证未发布的库改动时，用下一节的 `candidates`。两条命令都在失败时停止，都不会上传软件。

<a id="candidates"></a>
## 发布前用三个调用方验证本地库

先用每个调用方的锁文件确认实际选中的包、版本和来源。记录每个仓库的提交，逐仓执行完整的 `cargo +stable metadata --locked --format-version 1` 和相应的 `cargo +stable xtask quick`。运行 `cargo +stable xtask replay` 复核本地组合，外部输入对照见 `cargo +stable xtask replay --help`。

以下 `candidates` 流程只适用于仍锁定注册表版本、且源码能同时编译两组接口的历史调用方。在**升级下游锁文件之前**运行。基线取自每个调用方当前的 `Cargo.lock`。先用同一份应用源码构建锁定的 crates.io 版本，再换入本地 `libmeros`、`meros` 和 `meros-dag`。无需预先安装旧版程序。三个调用方的回放程序各用独立构建目录，避免同名的 `xtask` 可执行文件被另一仓库覆盖。

在 Linux 上准备 Rust、Git、tar 及各应用的构建依赖。使用可信的五个 Git 工作区，目录并列，保留 Meros 的这两个标签。使用带有回放入口的 [索引工具 0.2.3](https://github.com/MCB-SMART-BOY/meros-repo-index/tree/v0.2.3)、[集合工具 0.1.2](https://github.com/MCB-SMART-BOY/meros-collections/tree/v0.1.2)、[mcbtodo 0.7.4](https://github.com/MCB-SMART-BOY/mcbtodo/tree/v0.7.4) 或兼容源码。进入 `meros`，将 `--projects` 指向包含另四个目录的父目录。

```sh
cargo xtask candidates --projects .. --before v0.4.2 --after v0.4.3
```

- `--before` 和 `--after` 指定两个工具要读取的 Git 数据。任务先把它们固定为不同的提交。选择有同键事实冲突的版本，才能验证拒绝错误合并。加 `--dry-run` 只检查输入路径和引用。
- [任务实现](../../xtask/src/commands/candidates.rs)逐个复制调用方已跟踪和未被忽略的未跟踪文件。运行期间保持源码不变。两个构建各用独立的目标目录，只有临时副本会追加 `[patch.crates-io]` 并离线更新锁文件。候选版本必须满足现有版本约束，所需依赖应已缓存。
- 本地 `meros` 通过路径引用 `meros-dag`，mcbtodo 也直接使用它。两者必须使用同一份本地 DAG。任务分别报告三个库的锁定版本、候选版本和 `src/` 目录是否有变化。拒绝降级。DAG 同版时仍须核对原始清单和源码，测试修改过的 DAG 要先提高包版本。只有版本号变化时，按同一实现复跑记录。任务读取 Cargo 的实际构建消息，核对二进制用到的这三个库的来源、Rust 版次和特性。发现重复版本、未生效的补丁、无关的锁文件变动或三个库的构建特性变化时，任务会报错。
- 两侧都运行调用方测试，再把构建出的程序交给各自的 `xtask replay`。索引和集合工具通过 `--bin` 选择程序，索引还用 `--out` 导出文件。mcbtodo 在隔离目录中分别运行两份程序。

### 首次对照结果

升级锁文件前使用 `libmeros 0.1.0` 和 `meros 0.4.3` 作为基线，候选为尚未上传的 `libmeros 0.1.1` 和 `meros 0.4.4`。两边都使用 `meros-dag 0.1.1`。仅 mcbtodo 开启 `meros/runtime`。每侧共通过 79 项，集合工具各跳过一项需另备输入的计时实验。

| 固定的应用版本 | 每侧通过 | 核对结果 |
| --- | ---: | --- |
| meros-repo-index 0.2.2 | 19 | 两侧均拒绝冲突。更新后合并与重建一致。两侧的 before、after、updated、merged 四份 CSR 及 merged.json 逐字节相同 |
| meros-collections 0.1.1 | 10 | 从 434 到 437 个文件，411 个不变，23 个修改，3 个新增，0 个删除。输出相同，抽查的收录路径和双向撤回影响均与 Git 一致 |
| mcbtodo 0.7.3 | 50 项适配器测试 | 待办与阻塞查询、拒绝过期提交、完成后解锁、重启和 8 条投影记录均一致 |

三个工作区的根清单和锁文件校验值在对照前后完全相同。另将临时副本中的 `libmeros` 版本改成不满足约束的 9.0.0，Cargo 忽略补丁后任务报告 `libmeros did not resolve locally`。

本轮两份库的实现源码与上一版相同。结论限于以上版本组合和输入。升级下游锁文件后再运行，会比较新发行包和本地源码。三个调用方都单独保留了加入回放工具、尚未升级依赖的提交。要重现上表，可在含完整历史的五个仓库旁另建临时副本。下面从 Meros 根目录开始，不切换原工作区。

```sh
trial=$(mktemp -d)
for repo in meros libmeros meros-repo-index meros-collections mcbtodo; do
    git clone --no-hardlinks --no-checkout "../$repo" "$trial/$repo"
done
git -C "$trial/meros" checkout --detach v0.4.4
git -C "$trial/libmeros" checkout --detach v0.1.1
git -C "$trial/meros-repo-index" checkout --detach 57de5d8f87c3e360817996206d5e8ee604a0f573
git -C "$trial/meros-collections" checkout --detach fa758d121176484fb905f0193b1bc035d44bf17e
git -C "$trial/mcbtodo" checkout --detach 9473a4fae149b36d68dcd3ab6492d0d1875a1a65
(cd "$trial/meros" && cargo xtask candidates --projects .. --before v0.4.2 --after v0.4.3)
```

复验后可移除 `$trial` 下的五个临时副本。

## 怎样读结果和重跑失败项

- **找实际运行的测试名。** 上面的单项命令应有 `test explicit_rollback_restores_objects_indexes_and_revision ... ok`。`filtered out` 是被筛掉的测试，`ignored` 是本次跳过的测试。命令成功但没有运行目标测试，只能说明构建通过。检查名字、选中的包和需要开启的功能。
- **找第一个失败的任务。** `xtask` 在每项开始前打印任务名和底层命令，失败时停止。向上找首条编译错误或失败测试的文件、行号与断言；核对测试源码里哪边是预期值。后续任务还没运行。修好后先用 `cargo xtask run` 加任务名重跑，例如 `cargo xtask run dependency-graph`，再补完原来的检查。
- **区分计划与结果。** 例如 `cargo xtask quick --dry-run` 只展开任务。`cargo xtask list` 列出[任务清单](../../xtask/tasks.toml)里的参数、影响范围和顺序。交付时写明实际命令、结果、未执行的检查与原因，保留对应日志。
- **找出缺少结果的用例。** 先用同一构建配置保存预计运行的完整名字。把通过、失败和明确忽略的名字都与清单核对。若只有成功列表、汇总与具名行不符或上游未正常结束，将没有记录的项标为未知。[八项测试的小例子](test-result-gaps.md#replay)演示命令成功后怎样发现缺口。
- **核对重试。** 保留每次发起的运行、批次、尝试序号、构建和结束状态。先按约定找出哪次尝试支撑当前结论，再检查它的结果是否收齐。首次失败不能被重试抹掉。同一消息送到两次也不能算执行两次。[六批回放](batch-replay.md#validity)分别核对了计划完成、全部通过和历史完整。
- **跨副本运行时核对实际读取路径。** [发布信息测试](../../xtask/tests/release_metadata.rs#L134-L146)现在从 Cargo 运行时的包目录定位仓库。旧实现曾在 B 读取 A 的文档。新检查用[连同构建目录复制、只破坏 B 的许可证](evidence-verification.md#roots)验证了修复。涉及其他测试时仍需核对它们各自的路径来源。

## 先固定可观察行为

项目把一组围绕同一操作的检查叫作 `smoke` 场景。用 `cargo xtask smoke --list` 查看说明。下表列当前源码可运行的场景，需要旧实现源码的六项另见[历史源码实验](#历史源码实验)。

| 要防止的问题 | 单独运行 | 怎样核对 |
| --- | --- | --- |
| 改了一个链接，别的链接也换了编号 | `cargo xtask smoke relation-identity` | [被引用的关系](../../crates/meros/tests/relation_identity.rs)必须保留编号。检查整组替换遭拒后完全回滚、精确修改成功、空提交不增版本。两个存储实现还对照重建结果，核对同批增减抵消、最后一条直接引用、联合删除和漏收的更新 |
| 测试命令成功却没有覆盖计划 | `cargo xtask run verify-evidence` | [独立测试清单](../../tools/meros-evidence/cases.json)覆盖六个集成目标共 73 项。查 `failed`、`ignored`、`missing`，按[工具说明](../../tools/meros-evidence/README.md)保存和重放回执 |
| 测试全过，默认索引是否漏掉入边 | `cargo xtask smoke verify-store-evidence` | [联合复核](facade-store.md#consumer)需要 45 组义务全部有支持，并独立核对 576 组实际入边。检查 `complete`，不能只看具名测试数 |
| 树和链是否经过登记的入口 | `cargo xtask smoke verify-route-evidence` | 主机 CI 的[当前联合检查](budgets-routes.md#routes)包括上一行的范围，再加树的 64 次和链的 32 次读取。检查 `routes`、`calls` 和 `complete` |
| 怀疑调用方或测试依赖漏登记 | `cargo xtask smoke verify-guard` | 需要 `rustup component add llvm-tools`。核对可执行清单和实际解析到的 `libmeros` 中索引、推导会话两个文件的逐项命中记录。查看 `guard.unregistered`、`guard.undeclared`、`review` 和 `complete` |
| 源码和程序都没改，配置与输入改变了什么 | `cargo xtask smoke audit-runtime` | 对照三组独立缓存和三位读者，复核[有序入边和共享代价](unknown-runtime.md#runtime)。不需要 LLVM 插桩 |
| 从源码和二进制附件能否复现依赖图 | `cargo xtask impact-app` | 在[发行标签](#如何解读发布证据)从独立锁文件构建[图应用](../../tools/cargo-impact-map/README.md)，解包后复算样本并执行下面两项。用 `--out DIR` 保留两份附件。解压源码后，可在应用根目录执行 `cargo xtask verify` |
| 复验外部程序的依赖图 | `cargo xtask smoke graph-impact` | 用 `CARGO_IMPACT_MAP_BIN` 或 PATH 提供[独立应用](../../tools/meros-proto/README.md#impact)。按 Cargo 原始编号重算正反依赖，对照局部记录 |
| 两版依赖图有哪些变化 | `cargo xtask smoke graph-diff` | 提供与样本配套的外部应用，当前发行版为 0.3.0，`CARGO_IMPACT_MAP_DIR` 指向其源码根目录。见[双快照验收](../../tools/meros-proto/README.md#diff) |
| 计划通过但怀疑漏掉某个实现 | `cargo xtask smoke store-workload-check` | 直接调用四个默认实现，核对入边编号、推导、事务、缓存及快照。用 `cargo xtask bench store-workload` 对同一负载计时 |
| 文件改名后，更新旧索引和从头建索引的结果不同 | `cargo xtask smoke evidence-index` | 在[真实文档副本](../../tools/evidence-index/tests/evidence.rs)上移动目标、修复断链、重复更新。每次保存后重新加载，对比完整导入结果及未变关系的编号 |
| 更新和重建共用同一个解析错误 | `cargo xtask smoke evidence-reference` | 用[独立解析器与关系模型](../../tools/evidence-index/examples/plain_equivalence.rs)扫描当前 `docs/`、`specs/`，检查文档、链接、反向引用、增删改和恢复 |
| 工作依赖成环、顺序改变或旧计划被误用 | `cargo xtask smoke dag-edits` | [独立排序算法](../../crates/mechanisms/meros-dag/tests/order.rs)每次从已就绪的项里取最小者，核对每步顺序、位置、环和旧计划拒绝 |
| 删掉一条路径就误判终点不可达 | `cargo xtask smoke derivation-reference` | [独立算法（Warshall）](../../crates/meros-core/tests/derivation_reference.rs)核对两条路径先后中断的结果。重新计算时最后一条路径消失才不可达；原库仍保留曾经推导出的关系和依据 |
| 跨线程写入后收不到答复 | `cargo xtask smoke runtime` | [排队执行测试](../../crates/meros/tests/runtime.rs)检查队满、同线程重复进入、放弃接收结果、独立队列互不阻塞和工作线程异常退出 |
| 很多次操作后结果才出错 | `cargo xtask smoke state-machine-long` | [重复同一组随机操作](../../crates/meros-core/tests/state_machine.rs)，每步与独立参考模型比对，按操作和错误类型确认覆盖。普通测试跳过的长回放在完整检查中以优化构建（release）运行 |

<a id="portable"></a>

## 换环境或数据来源时，分别验证什么？

先用 `rustup target add riscv64gc-unknown-none-elf` 安装目标，再运行 `cargo xtask profile portable`。它对 `meros-dag`、`meros-core` 和 `meros` 做目标构建和 Clippy 检查，编译它们依赖的 `libmeros`，并[链接最小固件](../../tools/meros-virt/README.md)。只链接用 `cargo xtask smoke firmware-link`。有 `timeout` 和 `qemu-system-riscv64` 时可用 `cargo xtask smoke firmware-virt` 单独启动。

`meros-conformance` 和 `meros` 的可选线程功能 `runtime` 在主机验证。主机 `cargo xtask verify` 包含两份测试计划、独立 Store 查询和联合复核，无需裸机目标、模拟器或 Git 历史。下列固件实验的规模和观察值来自[既有实验记录](../../tools/meros-virt/README.md)。换用新的计算库或构建环境后，请以重新执行的串口记录为准。

主机检查 `cargo xtask run firmware-heap-tests lint-budget-runner` 覆盖分配器和驱动。安装模拟器后另跑 `cargo xtask smoke firmware-budgets`。它检查[九档预算和一次追加增长](budgets-routes.md#heap)，成功运行须释放全部活跃分配，预期终止须在对应阶段报告同一申请失败并退出 1。三次终止均不能证明事后状态。`portable` 单独检查默认固件和压力固件的 Clippy。

写入预算用 `cargo xtask run firmware-admission-tests lint-admission-runner` 做主机检查，`portable` 还检查启用 `admission` 的目标固件。`cargo xtask smoke firmware-admission` 在模拟器中核对[216 组有限堆事务](admission-coverage.md#heap)。拒绝时的原状态和后续小事务是两个独立的断言。模拟器和 LLVM 覆盖任务都在普通主机 CI 之外。

`cargo xtask run firmware-allocation-tests lint-allocation-runner` 检查主机端能否识别错误退出或漏掉的恢复步骤。`cargo xtask smoke firmware-allocation` 针对[三种分配策略](allocation-history.md#heap)逐例启动模拟器。注入失败后，必须在原来那次启动中查到旧状态并成功提交，才记录为恢复。`portable` 还会检查启用 `allocation` 的固件，以及[独立图包](allocation-history.md#split)的默认构建和只启用 `serde` 的构建。单独检查图包运行 `cargo xtask run check-proto-graph check-proto-serde`。

`cargo xtask smoke firmware-planned` 校准 24 条轨迹，再逐项对照[216 组提交或拒绝](reservations-reuse.md#heap)。`cargo xtask smoke firmware-recovery` 通过 `meros/fallible-writes` 开启计算库的预留检查，在 QEMU 上逐点注入失败。主机上的 `cargo xtask run fallible-store-tests` 单独验证启用该功能时的应用入口、兼容包和一致性测试。`portable` 另查可恢复写入的交叉构建，以及规划和恢复两种固件的 Clippy。

`cargo xtask smoke firmware-joint` 在同一固件启用轨迹规划和可恢复写入，另测历史、主区连续拒绝与[回滚再次失败](rollback-evolution.md#recovery)。主机核对使用 `cargo xtask run firmware-heap-tests firmware-allocation-tests lint-allocation-runner`，交叉检查用 `cargo xtask run lint-firmware-joint`。对照样本中有预期终止，判断依据包括固件退出码、在哪一步耗尽以及是否在同次启动完成重读和再提交。

`cargo xtask smoke firmware-endurance` 运行八次校准、十八条持续故障链和 576 组四种策略的[未知历史对照](unknown-runtime.md#history)，共 2,330 次启动。需 QEMU 支持 `-icount` 及指令计数器。`cargo xtask run lint-firmware-endurance` 已纳入 `portable`。报告规划代价时要把写前拒绝和实际完成的工作分开。

```sh
cargo xtask profile portable
cargo xtask run fmt-proto lint-proto proto-tests evidence-index evidence-tests verify-evidence verify-evidence-76
cargo xtask run fmt-audit lint-audit audit-tests verify-route-evidence
```

[首批验收](reference-handoff.md)记录四轮回放和逐页对照。修改 [Store 试验工具](../../tools/composition-trial/src/main.rs)时另跑以下命令，再用[独立 jq 查询](joint-trial.md#replay)复算。

```sh
manifest=tools/composition-trial/Cargo.toml
cargo fmt --manifest-path "$manifest" -- --check
cargo clippy --locked --manifest-path "$manifest" --all-targets -- -D warnings
cargo test --locked --manifest-path "$manifest"
```

| 要支持的判断 | 至少要留下的证据 | 容易漏掉的对照 |
| --- | --- | --- |
| 计算库可以脱离 `std` 编译 | 提交与补丁、编译器、目标、所选包和特性、普通依赖、实际构建结果 | 先用同一个目标构建原始代码。再构建调用方，避免宿主测试或额外特性引入 `std`。另在主机复查默认行为和可选线程入口 |
| 可以在指定设备运行 | 最终链接、分配器和原子操作要求、目标执行记录、体积与内存峰值 | 对照实际容量，检查资源不足时是否会截断、返回错误或终止。单看库构建无法判断 |
| 改用另一份只读视图仍能正确计算 | 明确输入版本、读取范围、身份对应和可跟随的角色，对每种来源单独核对预期 | 保留平行实例、多值角色、空集和环，加入记录消失与版本中途变化。集合、计数和有序连接分别比较 |
| 接收方可以独立重算 | 保存同一原始输入在[两条路径](joint-trial.md#results)的输出和预期，分别比较全量记录、筛选结果和最终报表 | [故意删掉零次的引用](joint-trial.md#coverage)，确认即使筛选结果不变，全量对照仍能发现缺失 |

[可移植性与只读视图试验](portable-computation.md)分别记录了已跑过的步骤及缺口。测成本时把初始化、转码、往返次数、临时分配与重复调用分开计量，见[直接读取与建库对照](api-friction.md#view-cost)。

<a id="interop"></a>

## 如何验证两个程序不需要为对方写代码

[对接试验](../proposals/proto-trial.md#task)是提案验证，尚无对应的 xtask 任务。先保存双方共同读到的约定。分别实现，固定源码和样本，再允许互读。把**连接时额外加入的每一段转换**记下来。直接相连、应用自有投影、针对某个程序的翻译是三种不同证据。

- 更换一个角色时，保持另两端不变。对照文件交付和直接管道。检查成功状态、结果、全部保留的实例和未选记录。仅看最终查询可能漏掉错误回显。
- 加入独立编写的预期值和负例。记录错误能否被识别、标准输出是否残留、任何业务状态是否变化。涉及写入时加测上游先输出再失败、旧输入重放和结果丢失。
- 交付记录写清语言、版本、数据范围、谁先看到什么、替换矩阵、对照算法、仍需映射的内容和未验证项。只有独立实现没有真实应用，仍不能通过[新增抽象的准入条件](../philosophy.md#3-三条补充原则)。

维护指南时，实跑 [Compose 示例](../guides/compose.md)并核对输出。题面里的参考数据只验证一组已知答案。文档检查通过不代表有了产品级协议。

[第一阶段的实测](read-only-composition.md)记录了一次从反向链接追到具体断言的过程。保留目标入口、完整用例名、运行选择和逐例结果。遇到零匹配、忽略、静默输出、旧输入或缺少对应依据，就只报告已经取得的证据。

维护分批试验时先用[单批样本](batch-replay.md#try)核对输出。完整复跑需要[外部实验包](batch-replay.md#replay)。对照时既要改变到达顺序，也要保持事件完全相同、只更换调度清单。前者检查重复和迟到是否影响答案，后者检查读者能否察觉已发出但尚无结果的重试。

维护[计划回放](plan-replay.md#evidence)时，先运行[仓库内的 jq 对照](plan-replay.md#try)。构造本地输入逐字节相同、调度方实际要求不同的两次查询。核对读者报告的时点、缺失版本和各用例采纳的尝试。补取后与完整重建对照。窗口能否补取、快照可否恢复、答复是否来自本次查询分别检查。

## 什么时候跑整套检查

Cargo 把一起构建和测试的一组包叫作工作区。[根工作区](../../Cargo.toml)之外的工具与基准各有自己的依赖版本记录（`Cargo.lock`），只测根工作区会漏掉它们。

| 目的 | 命令 | 范围 |
| --- | --- | --- |
| 改代码时快速检查相关行为 | `cargo xtask quick` | 格式、核心依赖限制、模块间依赖、关系编号、依赖排序、传递推导和文档索引。文档链接要另跑 `cargo xtask docs` |
| 同端点的两条引用能否独立被评审 | `cargo xtask run composition-trial` | 按[组合实验](../../tools/composition-trial/README.md)的[测试](../../tools/composition-trial/tests/joint.rs)核对评审指向的关系实例、原始记录和选出的记录 |
| 替换模块 | `cargo xtask run dependency-graph conformance` | 核对依赖方向，用[一致性测试](../../crates/meros-conformance/README.md)比较不同实现对同样操作的结果。留意跳过的可选能力 |
| 交付前完整检查 | `cargo xtask verify` 或 `cargo xtask ci` | 两者等价。检查格式、Clippy、全特性工作区测试、两份测试计划、默认 Store 行为、不开启线程的应用入口、严格接口文档、[协作配置工具](../../tools/meros-uah/README.md)、示例、文档索引、等价对照和 10,000 步回放 |
| 复核发布包 | `cargo xtask release-check` | [手动触发的 CI](../../.github/workflows/ci.yml)分步执行这些检查。完整检查后验证根工作区的四个公开包、独立图包 `meros-graph` 和图应用的两份归档。`libmeros` 只作为依赖参与构建。[已发物只在对应标签复核](#如何解读发布证据)，不会自动打标签或上传 |

[生成清单](verification.generated.md)列出本次源码的任务组合与库包版本，不记录测试通过数。`cargo xtask evidence --check` 只检查清单与[兼容矩阵](../architecture/compatibility.md)，不重跑测试。改动组合或版本后用 `cargo xtask evidence --write` 更新清单，检查差异。已发布的版本查[变更记录](../releases/changelog.md)。

## 基准、历史复现和日志

只有需要比较开销时才跑计时实验。先用 `cargo xtask bench --list` 选一项，`cargo xtask profile performance` 会运行常用组合。计时结果不决定常规检查是否通过。纯算法使用 Rust 的基准目标，跨工具测量由独立 Rust 工程承担。

`cargo xtask bench relation-updates` 检查关系编号与修订号；`cargo xtask bench relation-propagation` 在不同形状的图上核对每次编辑和逆向恢复，分开记录直接引用计数、是否仍有引用、回执容量和版本查找；`cargo xtask bench runtime-cost` 比较交付成本；`cargo xtask bench evidence-update` 在私有副本上比较正文、链接和无变化更新。详见[性能矩阵](performance-matrix.md)。

记录实际命令、编译器、来源提交、未提交状态、机器和样本。计时用例输出到标准输出，xtask 运行信息写入标准错误。构建目录由 Cargo 解析。

[旧投影原型](../../tools/projection-prototype/docs/l2-validation.md)依赖已发布的 `meros-core 0.3.0`。需要复现时单独执行 `cargo xtask smoke projection-history` 或 `cargo xtask bench dependency-strategies`。两者不参与当前源码的默认验证与计时。

### 历史源码实验

下表六项会在临时副本中修改旧实现包以注入故障。这些源码和对应的读者保存在 `meros-preview-wave11`。按[旧版工作树复现步骤](../../tools/meros-audit/README.md#重放旧版源码实验)切换到该标签，再运行表中的命令。当前分支执行这六项会提示使用旧标签并退出。当前的 `verify-guard` 和 `audit-runtime` 仍按[上表](#先固定可观察行为)执行。

| 要复核的问题 | 仅在 `meros-preview-wave11` 运行 | 怎样核对 |
| --- | --- | --- |
| 已有回执，改动后哪些要重跑 | `cargo xtask smoke audit-refresh` | [隔离对照](facade-store.md#refresh)先算补跑范围，与完整 76 项和独立查询逐项比对。包含 13 组，另可指定历史文件 |
| 替换实现、改调用方或推导会话 | `cargo xtask smoke audit-routes` | 在临时副本执行[13 组对照](budgets-routes.md#refresh)，逐组比较局部和完整重跑。指定故障必须被找出，失败结果不能退回旧通过记录 |
| 判断扩大补跑是否足够 | `cargo xtask smoke audit-guard` | 需要 `llvm-tools`。[14 组隔离对照](admission-coverage.md#refresh)，对照执行增加的测试、覆盖进程和读取。新登记、未登记、条件绕行以及变更后的断言需要分别核对 |
| 换输入或分批次会漏选吗 | `cargo xtask smoke audit-history` | 需要 `llvm-tools`。先按两版测试的覆盖图选择，再跑[六组真实故障](allocation-history.md#history)，核对各项漏选、额外补跑、回执大小与采集用时。用[保存命令](../../tools/meros-audit/README.md#history)做离线复查 |
| 未采集过的输入会漏选吗 | `cargo xtask smoke audit-reuse` | 需要 `llvm-tools`。先冻结七种选择，再用五种[新输入](reservations-reuse.md#holdout)轮换重跑。保留[从未读取覆盖的对照](../../tools/meros-audit/README.md#reuse)，计时不设通过门槛 |
| 测试文件没改，哪些结果仍相符 | `cargo xtask smoke audit-evolution` | 需要 `llvm-tools`。逐版保留独立缓存，对照[16 次转换和完整 76 项](rollback-evolution.md#versions)。用[保存命令](../../tools/meros-audit/README.md#evolution)复核开销 |

## 如何解读发布证据

**验证开发改动**用 `cargo +stable xtask verify`，与 push 和 PR 的常规 CI 一致。只改图应用可先运行 `cargo +stable xtask run impact-dev`。本地成批验证五个库的打包结果用 `cargo +stable xtask run package-check package-graph`。这些检查可以接受开发中的文档，不证明源码和已发包逐字相同。

**把门面样包带出工作区**时，还要核对包内的 `Cargo.lock`。`package-check` 用 Cargo 的临时注册表一起验证工作区成员。只改 README 也会改变归档摘要。若门面样包锁定本批重打的 `meros-dag` 和 `meros-conformance`，离开临时注册表后直接用 `--locked` 会与同版本已发包的校验值冲突。

要用正式上游验证本地门面说明，在干净的源码根目录用 Bash 单独打包。前提是依赖版本已发布且能提供所需接口。下例将本地 `meros 0.5.0` 的样包与正式上游配对，在新目录里运行包内示例。

```sh
(
  set -eu
  tmp=$(mktemp -d)
  cargo +stable package --locked -p meros --target-dir "$tmp/build"
  tar -xzf "$tmp/build/package/meros-0.5.0.crate" -C "$tmp"
  cd "$tmp/meros-0.5.0"
  cargo +stable run --locked -q --example links
)
```

本页配套的开发版示例输出与[首页](../../README.md#快速开始)相同。遇到校验值差异先查两边的来源、版本和真实归档，保留原锁，不要手工替换摘要。这个样包只用于本地验证。

**回验 0.5.0 已发物**只在全新 `v0.5.0` 标签检出中运行。手动触发 CI 时也要选择该标签。`published-audit` 把 README 纳入源码对照，`impact-app` 在组装附件前核对正式图包。即使只改了图包说明，主线上的 `impact-app`、包含它的 `release-check` 与手动归档步骤也会拒绝。保留差异报告，回到对应标签复验。开发新版本时要先发布并核对相配的上游图包，不能把未发布的变更标为旧版本通过。

用 Bash 在仓库外的空目录逐行执行。需要 Git、Cargo、访问 crates.io 和构建主机应用的环境。先让 Cargo 获取正式包并更新索引，再从检出的根目录运行检查。

```sh
for pkg in meros@0.5.0 meros-dag@0.2.0 meros-core@0.6.0 meros-conformance@0.5.0 meros-graph@0.2.0
do
  cargo +stable info --registry crates-io "$pkg" || break
done
git clone --depth 1 --branch v0.5.0 https://github.com/MCB-SMART-BOY/meros.git
cd meros
git rev-parse HEAD
cargo +stable xtask published-audit
cargo +stable xtask release-check
```

提交应为 `a129299a30b91c6927b4e4f29ac9a12bde10522f`。本次发行时，离线审计汇总为 `5 checked, 0 drifted, 0 unverified`。它还比较索引中最新稳定版。以后有新版本时，旧标签可能出现版本差异。此时按 [0.5.0 发布页](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0)逐件核对附件和对应的 SHA-256 清单，保留版本差异，不能将附件校验等同于最新版本审计通过。

反复验证同一个未发布版本时，Cargo 的临时注册表可能复用之前解开的同名依赖。若工作区编译通过而解包后缺少新接口，给这一轮 `cargo xtask release-check` 设置一个空目录作为 `CARGO_TARGET_DIR`，同时核对归档中的锁文件和依赖版本。

[v0.3.0 的 CI](https://github.com/MCB-SMART-BOY/meros/actions/runs/50301927587)对应发布提交 `96ba0c6`。发布核验中，全特性工作区有 250 项通过、4 项默认忽略，后者另在 release 模式通过。复查时以当前提交、特性和命令为准。

`cargo xtask published-audit --versions-only` 在本地 crates.io 索引缓存中核对五个包的最新稳定版本，忽略预发行和已撤下版本。完整的 `cargo xtask published-audit` 还会按索引里的 SHA-256 核对各个 `.crate` 文件，再逐字节比较包内原始清单 `Cargo.toml.orig`、`README.md` 与 `src/` 下的 Rust 源文件。可用 `--archive-dir` 提供下载的归档。缺少所需索引或归档、条目冲突或内容不同都会报错。这项离线检查适合在发布后刷新官方索引并下载归档后执行。它无法证明缓存新鲜，也不比较生成的清单、测试和示例。

2026-12-17 对旧发布包的比较得到 11 项相同、7 项差异，彼时 `meros 0.2.0` 尚无新的 prelude。该结果只适用于当时的源码与归档。

[CI 定义](../../.github/workflows/ci.yml) · [早期发布验收](../archive/evidence/v0.1-release-gate.md) · [跨领域验证](../archive/evidence/m-009-cross-domain-validation.md) · [文档目录](../README.md)
