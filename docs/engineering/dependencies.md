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

[固件检查](../../tools/meros-virt/README.md)在独立工作区中仅依赖 `meros`。该最终程序提供可回收的分配器、设备访问、启动代码与链接脚本。`portable` 包含最终链接。用 `cargo xtask run firmware-heap-tests` 在主机上测试分配器，用 `cargo xtask smoke firmware-budgets` 在 QEMU 中复测[持续读写和分配失败](budgets-routes.md#verify)。

[写入预留试验](admission-coverage.md#verify)沿用同一个固件工作区。`cargo xtask smoke firmware-admission` 需要裸机目标、`qemu-system-riscv64` 和 `timeout`。预算估计和空间预留都在固件中，计算库无需依赖具体分配器。

在 [libmeros 的候选设计](../proposals/libmeros.md#host)中，借用式操作先检查能否只用 Rust `core`，需要动态内存的实现再使用 `alloc`。带 `std` 的宿主按需接入工作线程、文件、管道和其他系统能力。先分别编译和测试这些组合，避免宿主或测试依赖掩盖计算库对 `std` 的需求。

[`meros-proto`](../../tools/meros-proto/Cargo.toml) 是使用 `std`、`serde` 和 `serde_json` 的本地参考库，拥有独立工作区及锁文件。它不依赖计算库，计算库也不引入参考库。应用可以同时调用两端。[最早的联合试验](joint-trial.md)中的 Store 导出器继续只加载可信样本，新参考库另验[重复键、预算和跨程序失败](reference-handoff.md)。根工作区的可发布包和 Core 依赖限制不变。

[对照基准](../../benchmarks/meros-equivalent-control/Cargo.toml)的主程序直接依赖 `meros-core`。示例另用开发依赖。关系传播示例使用本地 `meros`，[Store 消费者](../../benchmarks/meros-equivalent-control/examples/store_evidence.rs)和[查询路径示例](../../benchmarks/meros-equivalent-control/examples/route_evidence.rs)用 `serde` 定义回执，通过本地 `meros-proto` 输出查询结果。示例测试用本地 `meros-conformance` 检查 `ScanQuery` 与两种存储的组合。

[`meros-evidence`](../../tools/meros-evidence/Cargo.toml) 使用本地 `meros-proto`、`serde` 和 `serde_json`。它独立构建，执行时由 Cargo 驱动测试，离线读取不需要 Cargo 或 Store。

[`meros-audit` 工作区](../../tools/meros-audit/Cargo.toml)复用这三个依赖，并用 `sha2` 计算输入摘要。`meros-materials` 用 `walkdir` 枚举本地文件，用 `tempfile` 隔离索引状态，通过 Cargo 按需调用文档索引、测试采集器和查询示例。离线的 `meros-audit` 按运行标签和内置清单核对执行材料与当前材料。[第五批补跑](facade-store.md#refresh)可以只调用 Store 消费者，保留仍有效的 76 项结果。[第六批补跑](budgets-routes.md#refresh)进一步区分调用方、实际读取入口和用到的实现。上述工具依赖均留在各自工作区。

[第七批采集](admission-coverage.md#discovery)另用 [`meros-trace`](../../tools/meros-audit/src/bin/meros-trace.rs) 以 `-C instrument-coverage` 构建测试，逐项执行，从当前 Rust 工具链调用 `llvm-profdata` 和 `llvm-cov`。先用 `rustup component add llvm-tools` 安装工具，再单独运行 `cargo xtask smoke verify-guard` 和 `cargo xtask smoke audit-guard`。前者检查当前材料，后者[对照局部与完整重跑](admission-coverage.md#refresh)。常规 CI 与离线读者均不要求安装 LLVM 工具。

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
