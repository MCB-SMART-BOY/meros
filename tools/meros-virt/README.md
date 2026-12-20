# Meros 在不同堆预算下的读写与回滚

这个独立程序只依赖 [`meros` 默认入口](../../crates/meros/Cargo.toml)。`firmware-virt` 保留[第五批的查询检查](../../docs/engineering/facade-store.md#firmware)。写入对象 1、2 和关系 3，再比较 `Query` 与 `IndexedQuery` 查到的入边。两条路径必须都找到关系 3，载荷也必须匹配。`firmware-budgets` 在同一检查上增加持续读写和资源耗尽实验。

## 从仓库根目录复现

```sh
cargo xtask run firmware-heap-tests lint-budget-runner
rustup target add riscv64gc-unknown-none-elf
cargo xtask profile portable
cargo xtask smoke firmware-virt
cargo xtask smoke firmware-budgets
```

- 第一行只用主机工具链，检查分配对齐、释放复用、邻接空闲块合并、扩容失败后的内容与错误诊断。
- `portable` 构建并检查十八个库，检查固件并链接默认的 release ELF。若只需链接，用 `cargo xtask smoke firmware-link`。
- 最后两行要求 `timeout` 和 `qemu-system-riscv64` 可执行。[启动配置](qemu.toml)只使用一个 hart，每次启动最多 15 秒。默认 ELF 在 `tools/meros-virt/target/riscv64gc-unknown-none-elf/release/meros-virt`，设置 `CARGO_TARGET_DIR` 会改变路径。预算检查将压力固件构建在该输出目录的 `budgets` 子目录中。
- [主机驱动](examples/budgets.rs)按档位分别构建和启动。它核对串口阶段、分配失败记录和退出码。默认的读取错误、意外 panic、编译错误和超时都会使验证失败。预期耗尽的三次启动应退出 1。

## 固件怎样观测内存和状态

[分配器](src/heap.rs)在静态堆中按 16 B 分块，从低地址找满足长度与对齐的连续空闲块，每块用一位记录占用。释放后相邻空间可共同用于更大的申请。`live` 是当前活跃分配的请求字节数，`occupied` 计入块内尾部填充，`peak` 与 `peak_occupied` 分别取各自的高水位。位图、计数器、代码和栈另外占用空间。总空闲量无法保证能找到足够长的连续区间。

[压力负载](src/stress.rs)保留两对象和一条原始关系，执行 512 轮。

1. 开启事务，修改载荷和来源，插入临时对象及指向对象 2 的临时关系。确认能读到自己的写入，修订号仍保持原值。
2. 偶数轮显式回滚。奇数轮在事务未提交时通过 `Vec::try_reserve_exact` 请求 8,192 B 应用缓冲，成功时触及首尾，失败时核对分配器拒绝计数，随后丢弃事务。两条路径都核对载荷、来源、对象清单、关系绑定、直接与索引查询、旧修订号以及临时编号已不存在。
3. 开新事务，更新计数并插入新对象和关系，确认新编号没有复用，提交后核对全部读取。再用一笔事务移除新关系和对象，检查两次提交各推进一个修订号。每轮结束的两种活跃占用必须回到起点。最后释放 Store，要求两种活跃占用都为零且成功分配和释放次数相等。

## 本次 QEMU 对照

Linux aarch64、Rust 1.100.1、QEMU 11.1.4、`riscv64gc-unknown-none-elf`、release。每个档位的预算都是编译进 ELF 的堆大小。

| 堆预算 | 观察 | 峰值请求 / 占块，B | 程序退出 |
| --- | --- | ---: | ---: |
| 2 KiB | 初始化申请 1,072 B 失败 | 1,228 / 1,280 | 1 |
| 5 KiB | 初始状态已核对，第一轮事务申请 480 B 失败 | 4,876 / 4,976 | 1 |
| 6、8、12 KiB | 每档 256 次缓冲申请返回错误，512 轮全部通过 | 5,908 / 6,032 | 0 |
| 14、16、32、64 KiB | 每档 256 次缓冲申请成功，512 轮全部通过 | 14,068 / 14,192 | 0 |
| 16 KiB 追加增长 | 512 轮后再打开事务，持续插入，申请 7,680 B 失败 | 14,068 / 14,192 | 1 |

七次正常结束的运行中，修订号从 5 增至 1,029，载荷从 11 增至 523。每轮结束时活跃申请为 4,844 B、占块 4,944 B。三档返回错误的运行各成功分配并释放 8,213 次，另四档各 8,469 次，终点均为 0 B。

**能返回错误的缓冲申请发生在应用层。** 这里检查了特定写入序列的回滚与后续提交。Core 内部普通分配耗尽时会进入 panic 处理并终止本次运行。追加增长场景最后看到修订号 1,029 和事务内的临时关系 2,053。终止之后没有得到 Store 的观察，无法据此承诺回滚、持久恢复或任意内存压力下的原子性。

单独更改压力负载的预算可在仓库根目录执行下列命令，`MEROS_HEAP_BYTES` 接受 1 至 64 KiB 之间的整 KiB 字节数。使用 `--features exhaust` 会在持续读写后故意耗尽内存。

```sh
MEROS_HEAP_BYTES=12288 cargo run --locked --release --target riscv64gc-unknown-none-elf --manifest-path tools/meros-virt/Cargo.toml --config tools/meros-virt/qemu.toml --features stress
```

[链接脚本](virt.x)使用 `0x80000000` 起的 1 MiB RAM 窗口，另外预留 64 KiB 栈。[启动、设备访问和 panic 处理](src/main.rs)及分配器的 `unsafe` 都在本独立程序中。实验限定 QEMU virt 单核、无中断。分配器使用自旋锁保护位图，不支持中断重入。不同工具链和目标的布局或耗尽位置可能变化。这里的预算是选定的实验档位，未测定最低可用内存，也未验证实板、任意长时间运行或实时性。
