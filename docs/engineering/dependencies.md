# 怎样选择依赖

假设要写一个工具，从文件导入任务，能不能引入现成的解析库？先问：只想查 Lin 负责哪些任务的程序，也需要解析这种文件吗？文件格式是导入工具的事，解析库就放在工具里。这样使用 Meros 读写任务的程序不用跟着安装它。

Rust 把独立编译的库或程序称为 crate。一个包使用另一个库，就有了一条依赖。准备修改依赖时，先在[仓库根清单](../../Cargo.toml)里找目标包：`members` 列出一起管理的包（工作区），`exclude` 列出有自己清单和锁文件的独立工程。具体依赖写在使用者的 `Cargo.toml` 里。

## 先找到依赖的使用者

| 需要解决的问题 | 放在哪里 | 原因 |
| --- | --- | --- |
| 保存关系、让一组写入共同成败、推导关系或导出快照 | [计算库与应用入口](architecture.md) | `libmeros` 提供接口与默认实现，使用 `core` 和 `alloc`，不依赖其他包。四个工作区库和计算库都禁止 `unsafe` |
| 多线程共用一份状态 | 应用入口 `meros` 的可选功能 [`runtime`](runtime.md) | 线程间交接和等待使用标准库，应用可自行选择异步执行环境 |
| 解析 JSON、TOML 或其他文件语法 | 独立工具、基准或应用 | 可以复用成熟 Rust 库。例如负责运行仓库任务的 [`xtask`](../../xtask/Cargo.toml) 用 `serde` 和 `toml` 读取配置 |
| 写文件或数据库、远程传输 | 独立存储实现或应用 | 应用决定怎样可靠保存、出错后怎样恢复以及谁能访问。Meros 的快照字节格式（CSR）单独版本化 |

[根工作区](../../Cargo.toml)包含四个公开包和不发布的 `xtask`。应用入口 `meros`、`meros-core` 和 `meros-conformance` 从工作区继承 `libmeros = "0.2.0"`。三个包由同一份[锁文件](../../Cargo.lock)解析到 crates.io 上同一版本的计算库。

| 包 | 普通依赖 | 用途 |
| --- | --- | --- |
| [`meros`](../../crates/meros/Cargo.toml) | `libmeros`、本地 `meros-dag` | 应用入口，另有仅供测试和示例使用的开发依赖 `meros-conformance` |
| [`meros-core`](../../crates/meros-core/Cargo.toml) | `libmeros` | 保留 `meros_core::` 导入路径，重导出 `libmeros::composition` |
| [`meros-conformance`](../../crates/meros-conformance/Cargo.toml) | `libmeros` | 在主机上通过公开接口比较默认实现与替代实现 |
| [`meros-dag`](../../crates/mechanisms/meros-dag/Cargo.toml) | 无 | 独立排序与无环检查 |

`meros` 直接导出计算库的类型。只要 Cargo 解析到同一份 `libmeros`，同一个 `Store` 就能交给两个入口使用。额外添加不同版本、Git 或路径来源的计算库，可能让同名类型不能互传。见[共享存储测试](../../crates/meros/tests/shared_store.rs)和[迁移说明](../architecture/compatibility.md#从旧接口升级时查什么)。

[文档索引](../../tools/evidence-index/Cargo.toml)直接引用当前源码中的 `meros`、`meros-proto` 及 `serde`。前两项是本地路径依赖，第三项派生索引自己的交付结构。[对应测试](../../tools/evidence-index/tests/evidence.rs)核对直接依赖和锁文件。索引、[对照基准](../../benchmarks/meros-equivalent-control/Cargo.toml)和[协作配置工具](../../tools/meros-uah/Cargo.toml)各自维护依赖。

## 可移植计算与交付分别依赖什么？

运行 `cargo xtask profile portable`，会在 `riscv64gc-unknown-none-elf` 上为 [`meros`](../../crates/meros/src/lib.rs)、[`meros-core`](../../crates/meros-core/src/lib.rs) 和 `meros-dag` 构建库并运行 Clippy。Cargo 同时为该目标编译它们依赖的 `libmeros`。默认组合使用 `no_std + alloc`，最终程序提供堆分配器。启用 [`runtime`](../../crates/meros/Cargo.toml) 后，`meros` 需要支持 `std` 和线程的主机。

[固件检查](../../tools/meros-virt/README.md)使用独立工作区，默认仅依赖本地 `meros`。该最终程序提供可回收的分配器、设备访问、启动代码与链接脚本。`portable` 包含最终链接。用 `cargo xtask run firmware-heap-tests` 在主机上测试分配器，用 `cargo xtask smoke firmware-budgets` 在 QEMU 中复测[持续读写和分配失败](budgets-routes.md#verify)。

[写入预留试验](admission-coverage.md#verify)沿用同一个固件工作区。`cargo xtask smoke firmware-admission` 需要裸机目标、`qemu-system-riscv64` 和 `timeout`。预算估计和空间预留都在固件中，计算库无需依赖具体分配器。

`cargo xtask run firmware-allocation-tests` 在主机检查实验驱动。`cargo xtask smoke firmware-allocation` 沿用上述环境，在模拟器中逐项比较[三种分配策略](allocation-history.md#heap)，再[逐个拒绝申请](allocation-history.md#recovery)核对能否继续提交。

`cargo xtask smoke firmware-planned` 在固件中按[每次申请与释放](reservations-reuse.md#heap)安排写入。`cargo xtask smoke firmware-recovery` 启用[固件的 `recovery` 功能](../../tools/meros-virt/Cargo.toml)，由 `meros/fallible-writes` 转发到 `libmeros/fallible-writes`。这项[预留检查](../architecture/fallible-reservations.md)默认关闭，只涉及撤销日志和关系绑定。`cargo xtask run fallible-store-tests` 在主机上检查开启后的应用入口、兼容包和一致性测试。`cargo xtask profile portable` 另查裸机编译。

`cargo xtask smoke firmware-joint` 通过固件的 `joint` 同时启用 `planned` 和 `recovery`。[备用区与回滚验证](rollback-evolution.md#recovery)使用固件自身的同一块堆。

[持续失败固件](../../tools/meros-virt/README.md#endurance)的 `endurance` 依赖 `joint`。`cargo xtask smoke firmware-endurance` 另用 RISC-V 指令计数器和 QEMU `-icount`，常规计算库不读取这些计数。

[libmeros 的 CI](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/.github/workflows/ci.yml)和发行版本由独立仓库维护。本工作区的 `xtask` 通过使用方验证实际选中的版本。更改其他仓库里的源码不会改变这里的锁定版本。按[验证指南](verification.md#candidates)区分源码回放和发行基线对照。临时目录、Cargo 构建消息解析和错误上下文由 `xtask` 的 `tempfile`、`serde_json` 与 `anyhow` 提供。离线发行核对只在 `xtask` 引入 `semver` 和 `sha2`，分别用于稳定版本排序和校验归档。两种使用入口见[选库指南](../guides/library-choice.md)。

在[更小的只读接口提案](../proposals/libmeros.md#host)中，借用式操作先检查能否只用 Rust `core`，需要动态内存的实现再使用 `alloc`。带 `std` 的宿主按需接入工作线程、文件、管道和其他系统能力。先分别编译和测试这些组合，避免宿主或测试依赖掩盖计算库对 `std` 的需求。

[记录图与主机读写](reservations-reuse.md#graph)共用[独立工作区](../../tools/meros-proto/Cargo.toml)与锁文件。依赖方向为 `meros-proto` → `meros-graph`。两个包和计算库之间没有相互依赖。应用可以同时调用两端。

- [`meros-graph 0.2.0`](https://crates.io/crates/meros-graph/0.2.0) 已独立发布。主机使用同仓图包，可以从图错误取出记录位置和结构化原因。[默认配置](../../tools/meros-proto/graph/Cargo.toml)使用 `no_std + alloc`，没有第三方依赖。启用可选的 `serde` 仍可脱离 `std` 编译。`cargo xtask profile portable` 检查这两种目标构建。`cargo xtask run graph-tests package-graph` 分别测试独立图包和验证本地打包结果，不上传。
- [`meros-proto`](../../tools/meros-proto/README.md) 保持 `publish = false`。它按版本和本地路径引用 `meros-graph`，启用图包的 `std` 和 `serde`，并重新导出原有图类型。主机输入输出使用 `serde` 与 `serde_json`。`cargo xtask run proto-tests` 检查主机组合。[早期联合试验](joint-trial.md)只加载可信样本，参考库另验[重复键、预算和跨程序失败](reference-handoff.md)。
- [cargo-impact-map](../../tools/cargo-impact-map/README.md) 有独立清单和锁文件，开发时使用同仓图包，运行 `cargo xtask run impact-dev`。生成独立源码归档时先核对注册表图包与本地源码，再移除路径并验证解压后的程序和样本。复验正式归档只在[对应发行标签](verification.md#如何解读发布证据)运行 `cargo xtask impact-app`，无需在系统安装命令。
- 单独调用 `cargo xtask smoke graph-impact` 或 `cargo xtask smoke graph-diff` 时，用 `CARGO_IMPACT_MAP_BIN` 指定可执行文件，缺省从 `PATH` 寻找。后者还要用 `CARGO_IMPACT_MAP_DIR` 指向[配套样本目录](../../tools/meros-proto/README.md#diff)所在的应用源码根目录。

若程序同时使用两个包，可直接沿用 `meros_proto::Delivery`。另行引入 `meros_graph::Delivery` 时要[核对图包来源和版本](../../tools/meros-proto/README.md#选择依赖)。本地路径和 crates.io 上的同名同版本包会产生不同的 Rust 类型。

[对照基准](../../benchmarks/meros-equivalent-control/Cargo.toml)的主程序直接依赖 `meros-core`。示例另用开发依赖。关系传播示例使用本地 `meros`，[Store 消费者](../../benchmarks/meros-equivalent-control/examples/store_evidence.rs)和[查询路径示例](../../benchmarks/meros-equivalent-control/examples/route_evidence.rs)用 `serde` 定义回执，通过本地 `meros-proto` 输出查询结果。示例测试用本地 `meros-conformance` 检查 `ScanQuery` 与两种存储的组合。

[`meros-evidence`](../../tools/meros-evidence/Cargo.toml) 使用本地 `meros-proto`、`serde` 和 `serde_json`。它独立构建，执行时由 Cargo 驱动测试，离线读取不需要 Cargo 或 Store。

[`meros-audit` 工作区](../../tools/meros-audit/Cargo.toml)复用这三个依赖，并用 `sha2` 计算输入摘要。`meros-materials` 用 `walkdir` 枚举本地文件，用 `tempfile` 隔离索引状态，通过 Cargo 按需调用文档索引、测试采集器和查询示例。升级 `libmeros` 时要核对[每个使用方实际解析的包](../../tools/meros-audit/README.md)并重新采集整批结果。离线读者按运行标签和内置清单核对执行材料。

- `cargo xtask smoke verify-guard` 另需 `rustup component add llvm-tools`。[`meros-trace`](../../tools/meros-audit/src/bin/meros-trace.rs) 以 `-C instrument-coverage` 构建测试，逐项执行，用 `llvm-profdata` 和 `llvm-cov` 核对已解析的计算库中 `src/indexed.rs` 与 `src/transitive/session.rs` 的命中记录。常规 CI 和离线读者均无需安装 LLVM 工具。
- `cargo xtask smoke audit-runtime` 在隔离副本中构建 `runtime_evidence`，比较不同配置和输入。普通离线读者不访问工作区。复核外部归档时还可用 Python 标准库[独立重算](unknown-runtime.md#verify)。
- 第五至第十批的六个[故障注入实验](verification.md#历史源码实验)会修改临时副本中的旧实现包。复现时要使用 [`meros-preview-wave11` 的驱动与读者](../../tools/meros-audit/README.md#重放旧版源码实验)。当前采集器只读 Cargo 选中的注册表计算库源码。

## 检查一次变更

按[贡献指南](../../CONTRIBUTING.md)准备最新稳定版 Rust，在仓库根目录运行。Cargo 的 `tree` 命令显示依赖来自哪个包；`--depth 1` 只看直接依赖，去掉它可追查间接依赖。

```sh
cargo tree --locked -e normal -p meros -p meros-core -p meros-conformance
cargo tree --locked -p meros --features runtime --depth 1
cargo tree --locked -p meros -p meros-core -p meros-conformance --features meros/fallible-writes -e features -i libmeros
cargo xtask run core-dependency-boundary dependency-graph
```

第一条命令核对上表的普通依赖。第二条命令还会显示 `meros` 的开发依赖 `meros-conformance`。开启 `runtime` 不会带入外部运行库。第三条从 `libmeros` 反查使用者，确认 `meros/fallible-writes` 启用了计算库的同名功能。

最后一条命令运行两项检查。[依赖边界](../../xtask/tests/boundaries.rs)核对三个包对 `libmeros` 的声明和五份锁文件中一致的版本、注册表来源和校验值。[工作区依赖图](../../xtask/tests/dependencies.rs)核对成员、依赖方向、无环性、本地路径、功能转发以及开发和构建依赖。独立工具还要在各自工作区运行[对应检查](verification.md)。多个应用遇到相同难题时，再查[接口分工](api-friction.md)。

## 工具链和接口变化

[根工具链](../../rust-toolchain.toml)与[独立应用](../../tools/cargo-impact-map/rust-toolchain.toml)均选择浮动的 `stable` 通道，CI 也跟随最新稳定版。`edition` 描述语言版次，`Cargo.lock` 锁定依赖，`rust-version` 用于声明最低支持版本（MSRV）。本仓库未承诺 MSRV。工程自动化统一使用 Rust 和 `xtask`，任务见[清单](../../xtask/tasks.toml)。主线只维护当前接口；遇到破坏性改动，同步改调用方、测试、示例和[迁移说明](../releases/changelog.md)。所有实现都要遵守的行为由[规范](../../specs/README.md)单独管理。
