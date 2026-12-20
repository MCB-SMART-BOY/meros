# 用默认 Meros 入口启动一份 RISC-V 固件

这是独立的验证程序。它只依赖 [`meros` 默认入口](../../crates/meros/Cargo.toml)，运行时用真实的内存 Store 写入两个对象和一条关系，再通过 `Query` 与 `IndexedQuery` 分别查询入边。两次查询都必须得到插入时返回的关系 ID，载荷也必须匹配。

## 从仓库根目录复现

```sh
rustup target add riscv64gc-unknown-none-elf
cargo xtask profile portable
```

`portable` 构建并检查十八个库，再检查本程序的格式、Clippy 并链接 release ELF。只需要最终链接时用 `cargo xtask smoke firmware-link`。未另设 Cargo 输出目录时，可执行文件在 `tools/meros-virt/target/riscv64gc-unknown-none-elf/release/meros-virt`。

有 `timeout` 和 `qemu-system-riscv64` 的主机可单独运行 `cargo xtask smoke firmware-virt`。[启动配置](qemu.toml)把模拟器限制为一个 hart，直接加载 ELF，15 秒超时。程序通过串口给出查询结果和分配游标，通过虚拟测试设备退出。核对正常输出与[故障对照](../../docs/engineering/facade-store.md#firmware)。

## 运行范围

[链接脚本](virt.x)在 `0x80000000` 起的 1 MiB 窗口放置代码、数据和 64 KiB 栈。[固件](src/main.rs)负责机器模式启动、堆、panic 处理和设备访问。所有汇编和 `unsafe` 都留在该独立工程。它假设 QEMU virt 的地址布局，使用单核、无中断的执行环境。64 KiB 单调分配器只向前分配，释放不收回空间。游标包含对齐开销，无法说明长期运行的峰值或最小可用内存。
