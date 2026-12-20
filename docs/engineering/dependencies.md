# 怎样选择依赖

假设要写一个工具，从文件导入任务，能不能引入现成的解析库？先问：只想查 Lin 负责哪些任务的程序，也需要解析这种文件吗？文件格式是导入工具的事，解析库就放在工具里。这样使用 Meros 读写任务的程序不用跟着安装它。

Rust 把独立编译的库或程序称为 crate。一个包使用另一个库，就有了一条依赖。准备修改依赖时，先在[仓库根清单](../../Cargo.toml)里找目标包：`members` 列出一起管理的包（工作区），`exclude` 列出有自己清单和锁文件的独立工程。具体依赖写在使用者的 `Cargo.toml` 里。

## 先找到依赖的使用者

| 需要解决的问题 | 放在哪里 | 原因 |
| --- | --- | --- |
| 保存关系、让一组写入共同成败、推导关系或导出快照 | [核心模块与默认实现](architecture.md) | 默认 `meros`、`meros-core` 及其普通依赖使用 `core`、`alloc` 及 Meros 内部库。禁止 `unsafe`。`meros-core` 不声明开发或构建依赖 |
| 多线程共用一份状态 | 应用入口 `meros` 的可选功能 [`runtime`](runtime.md) | 线程间交接和等待使用标准库，应用可自行选择异步执行环境 |
| 解析 JSON、TOML 或其他文件语法 | 独立工具、基准或应用 | 可以复用成熟 Rust 库。例如负责运行仓库任务的 [`xtask`](../../xtask/Cargo.toml) 用 `serde` 和 `toml` 读取配置 |
| 写文件或数据库、远程传输 | 独立存储实现或应用 | 应用决定怎样可靠保存、出错后怎样恢复以及谁能访问。Meros 的快照字节格式（CSR）单独版本化 |

[文档索引](../../tools/evidence-index/Cargo.toml)直接引用当前源码中的 `meros`、`meros-proto` 及 `serde`。前两项是本地路径依赖，第三项派生索引自己的交付结构。[对应测试](../../tools/evidence-index/tests/evidence.rs)核对直接依赖和锁文件。索引、[对照基准](../../benchmarks/meros-equivalent-control/Cargo.toml)和[协作配置工具](../../tools/meros-uah/Cargo.toml)各自维护依赖。

## 可移植计算与交付分别依赖什么？

执行 `cargo xtask profile portable`，可在 `riscv64gc-unknown-none-elf` 上构建并检查[十八个库](facade-store.md#portable)。默认入口 [`meros`](../../crates/meros/src/lib.rs) 与 [`meros-core`](../../crates/meros-core/src/lib.rs) 都启用 `#![no_std]`。开启 [`runtime`](../../crates/meros/Cargo.toml) 才显式引入 `std`，需在支持线程的主机上另行验证。[最小固件](facade-store.md#firmware)由最终程序提供分配器，在 QEMU 上完成了链接后的执行检查。

[固件检查](../../tools/meros-virt/README.md)使用独立工作区，默认仅依赖本地 `meros`。该最终程序提供可回收的分配器、设备访问、启动代码与链接脚本。`portable` 包含最终链接。用 `cargo xtask run firmware-heap-tests` 在主机上测试分配器，用 `cargo xtask smoke firmware-budgets` 在 QEMU 中复测[持续读写和分配失败](budgets-routes.md#verify)。

[写入预留试验](admission-coverage.md#verify)沿用同一个固件工作区。`cargo xtask smoke firmware-admission` 需要裸机目标、`qemu-system-riscv64` 和 `timeout`。预算估计和空间预留都在固件中，计算库无需依赖具体分配器。

`cargo xtask run firmware-allocation-tests` 在主机检查实验驱动。`cargo xtask smoke firmware-allocation` 沿用上述环境，在模拟器中逐项比较[三种分配策略](allocation-history.md#heap)，再[逐个拒绝申请](allocation-history.md#recovery)核对能否继续提交。

`cargo xtask smoke firmware-planned` 在固件中按[每次申请与释放](reservations-reuse.md#heap)安排写入。`cargo xtask smoke firmware-recovery` 另启用[固件清单](../../tools/meros-virt/Cargo.toml)中的 `recovery` 功能，通过可选的 `meros-store-memory` 直接依赖启用 [`fallible-writes`](../architecture/fallible-reservations.md)。这项功能默认关闭，验证时要使用同一份源码中的 `meros-types`、`meros-schema` 与 `meros-store-memory`。`cargo xtask run fallible-store-tests` 在主机上检查这条路径，`cargo xtask profile portable` 另查裸机编译。

`cargo xtask smoke firmware-joint` 通过固件的 `joint` 同时启用 `planned` 和 `recovery`。[备用区与回滚验证](rollback-evolution.md#recovery)使用固件自身的同一块堆。

[持续失败固件](../../tools/meros-virt/README.md#endurance)的 `endurance` 依赖 `joint`。`cargo xtask smoke firmware-endurance` 另用 RISC-V 指令计数器和 QEMU `-icount`，常规计算库不读取这些计数。

独立发行的 [libmeros](https://github.com/MCB-SMART-BOY/libmeros) 默认采用 `no_std + alloc`，无其他 Cargo 依赖。它的 [CI](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/.github/workflows/ci.yml) 和发行版本由独立仓库维护。本工作区的 `xtask` 覆盖本地包。两边的入口和类型边界见[选库指南](../guides/library-choice.md)。

在[更小的只读接口提案](../proposals/libmeros.md#host)中，借用式操作先检查能否只用 Rust `core`，需要动态内存的实现再使用 `alloc`。带 `std` 的宿主按需接入工作线程、文件、管道和其他系统能力。先分别编译和测试这些组合，避免宿主或测试依赖掩盖计算库对 `std` 的需求。

[记录图与主机读写](reservations-reuse.md#graph)共用[独立工作区](../../tools/meros-proto/Cargo.toml)与锁文件。依赖方向为 `meros-proto` → `meros-graph`。两个包和计算库之间没有相互依赖。应用可以同时调用两端。

- [`meros-graph 0.1.0`](https://crates.io/crates/meros-graph/0.1.0) 已独立发布到 crates.io。[默认配置](../../tools/meros-proto/graph/Cargo.toml)使用 `no_std + alloc`，没有第三方依赖。启用可选的 `serde` 仍可脱离 `std` 编译。`cargo xtask profile portable` 检查这两种目标构建。`cargo xtask run graph-tests package-graph` 分别测试独立图包和验证本地打包结果，不上传。
- [`meros-proto`](../../tools/meros-proto/README.md) 保持 `publish = false`。它按版本和本地路径引用 `meros-graph`，启用图包的 `std` 和 `serde`，并重新导出原有图类型。主机输入输出使用 `serde` 与 `serde_json`。`cargo xtask run proto-tests` 检查主机组合。[早期联合试验](joint-trial.md)只加载可信样本，参考库另验[重复键、预算和跨程序失败](reference-handoff.md)。
- [独立 Cargo 应用](../../tools/meros-proto/README.md#impact)有自己的清单和锁文件，使用注册表图包。`cargo xtask smoke graph-impact` 从 `PATH` 调用 `cargo-impact-map`，无需给主工作区增加依赖。
- `cargo xtask smoke graph-diff` 调用同一外部应用的 0.2.0 版，用 `CARGO_IMPACT_MAP_DIR` 定位[两版外部样本及独立核对结果](../../tools/meros-proto/README.md#diff)。

若程序同时使用两个包，可直接沿用 `meros_proto::Delivery`。另行引入 `meros_graph::Delivery` 时要[核对图包来源和版本](../../tools/meros-proto/README.md#选择依赖)。本地路径和 crates.io 上的同名同版本包会产生不同的 Rust 类型。

[对照基准](../../benchmarks/meros-equivalent-control/Cargo.toml)的主程序直接依赖 `meros-core`。示例另用开发依赖。关系传播示例使用本地 `meros`，[Store 消费者](../../benchmarks/meros-equivalent-control/examples/store_evidence.rs)和[查询路径示例](../../benchmarks/meros-equivalent-control/examples/route_evidence.rs)用 `serde` 定义回执，通过本地 `meros-proto` 输出查询结果。示例测试用本地 `meros-conformance` 检查 `ScanQuery` 与两种存储的组合。

[`meros-evidence`](../../tools/meros-evidence/Cargo.toml) 使用本地 `meros-proto`、`serde` 和 `serde_json`。它独立构建，执行时由 Cargo 驱动测试，离线读取不需要 Cargo 或 Store。

[`meros-audit` 工作区](../../tools/meros-audit/Cargo.toml)复用这三个依赖，并用 `sha2` 计算输入摘要。`meros-materials` 用 `walkdir` 枚举本地文件，用 `tempfile` 隔离索引状态，通过 Cargo 按需调用文档索引、测试采集器和查询示例。离线的 `meros-audit` 按运行标签和内置清单核对执行材料与当前材料。[第五批补跑](facade-store.md#refresh)可以只调用 Store 消费者，保留仍有效的 76 项结果。[第六批补跑](budgets-routes.md#refresh)进一步区分调用方、实际读取入口和用到的实现。上述工具依赖均留在各自工作区。

[第七批采集](admission-coverage.md#discovery)另用 [`meros-trace`](../../tools/meros-audit/src/bin/meros-trace.rs) 以 `-C instrument-coverage` 构建测试，逐项执行，从当前 Rust 工具链调用 `llvm-profdata` 和 `llvm-cov`。先用 `rustup component add llvm-tools` 安装工具，再单独运行 `cargo xtask smoke verify-guard` 和 `cargo xtask smoke audit-guard`。前者检查当前材料，后者[对照局部与完整重跑](admission-coverage.md#refresh)。常规 CI 与离线读者均不要求安装 LLVM 工具。

`cargo xtask smoke audit-history` 使用同一套工具采集[跨输入、批次和版本的覆盖记录](allocation-history.md#history)。[比较采集成本](allocation-history.md#cost)时分别记录普通执行和额外的插桩执行。事后的局部补跑与完整重跑另计。离线读者只使用保存的材料。

`cargo xtask smoke audit-reuse` 先按三种输入采集覆盖记录，再用[五种新输入](reservations-reuse.md#holdout)复核。完整对照需要 LLVM。独立的 `source-only` 读者只用声明和源码版本选取用例，无需插桩结果。比较[采集与补跑成本](reservations-reuse.md#cost)时，要保留这个对照。

`cargo xtask smoke audit-evolution` 复用相同的 LLVM 环境。已保存材料可用[离线选择命令](../../tools/meros-audit/README.md#evolution)复算。文件清单对照不需要 LLVM 或覆盖记录。

`cargo xtask smoke audit-runtime` 在隔离副本中构建 `runtime_evidence`，由同一组程序处理独立请求。普通离线读者不访问工作区。复核外部归档时还可用 Python 标准库[独立重算](unknown-runtime.md#verify)。

## 检查一次变更

按[贡献指南](../../CONTRIBUTING.md)准备最新稳定版 Rust，在仓库根目录运行。Cargo 的 `tree` 命令显示依赖来自哪个包；`--depth 1` 只看直接依赖，去掉它可追查间接依赖。

```sh
cargo tree --locked -p meros-core --depth 1
cargo tree --locked -p meros --features runtime --depth 1
cargo xtask run core-dependency-boundary dependency-graph
```

第二棵树中 `meros` 的普通依赖是 `meros-core` 和 `meros-dag`。单独列在 `dev-dependencies` 下的 `meros-conformance` 供测试等开发目标使用。开启 `runtime` 不会带入外部运行库。

最后一条命令运行两项检查：[依赖边界](../../xtask/tests/boundaries.rs)检查是否引入了外部库，[模块依赖图](../../xtask/tests/dependencies.rs)检查成员、依赖方向、循环以及开发和构建依赖。若报告一对包名，先读前者的清单，看代码是否可以改用已公开的接口。独立工具还要在它自己的工作区运行[对应检查](verification.md)。多个应用遇到相同难题时，再查[接口分工](api-friction.md)。

## 工具链和接口变化

跟随 rustup 默认的最新稳定版 Rust，直接调用 Cargo。仓库不固定最低支持版本（MSRV），不设 `rust-version` 或固定工具链文件。工程自动化统一使用 Rust 和 `xtask`，任务见[清单](../../xtask/tasks.toml)。主线只维护当前接口；遇到破坏性改动，同步改调用方、测试、示例和[迁移说明](../releases/changelog.md)。所有实现都要遵守的行为由[规范](../../specs/README.md)单独管理。
