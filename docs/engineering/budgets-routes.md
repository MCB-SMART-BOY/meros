# 第六批验收 · 堆耗尽以后还能读什么，换引擎以后要重查什么？

在 6 KiB 的堆上，事务中的应用缓冲申请失败了 256 次，每次都能核对回滚结果并继续提交。给堆增加到 16 KiB，转而让事务持续增长，Core 仍会在内部分配耗尽时终止。两者能给出的完整性证据不同。

在主机上，链的 32 个答案全对，读取却全部绕过指定引擎。把实际调用次数与入边一起交付，离线读者就能指出这 32 次读取还缺哪项证明。

[堆预算](#heap) · [失败边界](#failures) · [调用方](#routes) · [局部补跑](#refresh) · [复现](#verify)

<a id="heap"></a>

## 回收后的堆占用能回到起点吗？

[第五批](facade-store.md#firmware)用单调增长的分配游标验证了默认入口可以启动。现在[独立固件](../../tools/meros-virt/README.md)用位图管理静态堆，每 16 B 一块，按对齐要求寻找首个可用的连续区间。释放会清除占用位。堆预算按档位编进不同的 ELF，代码、栈、位图和计数器另计。实验使用 Linux aarch64、Rust 1.100.1、QEMU 11.1.4 单核 virt 和 `riscv64gc-unknown-none-elf` release 构建。

[每轮](../../tools/meros-virt/src/stress.rs)在同一个 Store 中修改载荷和来源，再插入一个临时对象和一条指向对象 2 的关系。先检查事务内可见的写入。偶数轮显式回滚，奇数轮申请 8,192 B 缓冲并丢弃未提交事务。随后在新事务中插入并提交，另开事务移除新增关系和对象，再次提交。每轮都检查对象清单、载荷、来源、关系绑定、角色反向索引、直接查询和 `IndexedQuery` 结果、修订号与编号。撤销的编号不再可见，后续插入使用新编号。

| 编入的堆预算 | 每次启动的结果 | 峰值请求 / 实占块，B | 退出码 |
| --- | --- | ---: | ---: |
| 2 KiB | 初始化时无法分配 1,072 B | 1,228 / 1,280 | 1 |
| 5 KiB | 已核对初始修订号 5，第一轮事务无法分配 480 B | 4,876 / 4,976 | 1 |
| 6、8、12 KiB | 各完成 512 轮，缓冲申请各返回 256 次错误 | 5,908 / 6,032 | 0 |
| 14、16、32、64 KiB | 各完成 512 轮，缓冲申请各成功 256 次 | 14,068 / 14,192 | 0 |
| 16 KiB 追加增长 | 完成 512 轮后打开事务持续写入，无法分配 7,680 B | 14,068 / 14,192 | 1 |

七次正常退出的运行，每轮末活跃申请都回到 4,844 B，占块 4,944 B。512 轮中修订号从 5 增至 1,029，载荷从 11 增至 523。缓冲申请失败的三档各成功分配并释放 8,213 次，其余四档各 8,469 次。释放 Store 后活跃占用都归零。这组档位只能给出已测负载的结果。连续区间、对齐、编译器和目标布局都会影响所需空间。

<a id="failures"></a>

## 哪些失败之后还能核对状态？

- **应用收到错误。** `Vec::try_reserve_exact` 在事务写入后返回错误。程序确认分配器确实拒绝了申请，并检查丢弃事务后旧数据恢复、临时记录消失、修订号未变，接下来的写入能提交。三档共 768 次。
- **固件终止。** 初始化失败时尚无已核对的基线。5 KiB 只确认了事务前的状态。追加增长时最后可见修订号 1,029 和事务内临时关系 2,053。普通分配失败后进入 panic 处理，无法取得新的 Store 读数，因而不能宣称 Core 自动回滚或支持断电恢复。
- **检查确实会报错。** 在独立副本中分别省去载荷恢复、阻止分配器释放、让索引漏掉首条入边。第一组在首轮读到错误载荷，第二组耗尽堆，第三组找不到原始关系。恢复代码后 16 KiB 的 512 轮通过。

[分配器](../../tools/meros-virt/src/heap.rs)和设备访问均留在最终程序内。仅测试了单 hart、无中断环境。未验证中断重入、实时性、实板运行或无限时长负载。

<a id="routes"></a>

## 为什么结果相同还要重查？

[原来的 73 项与 76 项计划](store-refresh.md#plans)和 45 组义务保持原样。新增的两个调用方各自交付一份 `meros-proto` 图，继续使用 [Store 入边约定](facade-store.md#consumer)。这些是额外的读取观察。当前联合检查包含以下三组。

| 交付者 | 输入与入口 | 每轮完整采集 |
| --- | --- | ---: |
| [store](../../benchmarks/meros-equivalent-control/examples/store_evidence.rs) | 原来的 64 和 512 节点三叉树，经默认 `IndexedQuery` | 576 |
| [tree](../../benchmarks/meros-equivalent-control/examples/route_evidence/tree.rs) | 64 节点三叉树，按插入顺序读，默认用 `IndexedQuery` | 64 |
| [chain](../../benchmarks/meros-equivalent-control/examples/route_evidence/chain.rs) | 32 节点链，从叶子开始反向读，默认用 `ScanQuery` | 32 |

[扫描实现](../../benchmarks/meros-equivalent-control/examples/route_evidence/scan.rs)遍历对象和关系绑定，独立于角色反向索引。在 `Store` 与 `SnapshotStore` 上运行公开一致性检查。示例用 `MerosCore::builder` 替换查询引擎，保留同一个已填充的 Store。构建器还要核验推导器、编解码器的能力，所以这两个组件的变化也影响装配扫描引擎的调用方。选择直读时直接取出 Store，跳过替换装配。

[调用声明](../../tools/meros-audit/routes.json)说明要查什么。[生产者](../../benchmarks/meros-equivalent-control/examples/route_evidence.rs)在三个具体读取入口分别计数。每份回执绑定本次运行、调用方、引擎、路径、范围和输入版本。离线程序按目标编号和图形重建每条预期入边，比较列表与顺序，并检查三项计数的总和及分布。漏边标为 `failed`，有调用绕路标为 `misrouted`，缺回执标为 `missing`。旧结果保留为历史观察，不能代替新要求。未知的查询规范版本仍需人工复核。

在隔离副本中让链绕过扫描引擎。`verify-store-evidence` 仍通过，`verify-route-evidence` 返回 1，指出 `chain` 的 `direct=32`、`scan=0`。恢复调用后返回 0。另去掉扫描实现声明的 `query.base` 能力，装配引擎时得到 `MissingCapability`，直读的结果仍与修改前逐字节相同。

这里假定采集程序和入口计数可信。读者只能核对已登记的调用方和给定的代码依赖，无法自动发现任意新程序、证明内部每次调用或抵御伪造的整套回执。新增调用方需要同时登记其范围、输入关系和独立的预期值算法。

<a id="refresh"></a>

## 哪些证据仍有效？

[对照程序](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/tools/meros-audit/examples/refresh/routes.rs)在临时源码副本内制造变更。先用当前材料检查旧回执，只为 `refresh` 中的项目补交新回执，随后针对相同源码独立执行完整计划。两个读者分别核对测试结果、义务、入边差异、入口次数和最终判定。运行名和替换来源各自保留。

| 变化 | 需要补跑 | 补跑后与完整重跑共同观察到的结果 |
| --- | --- | --- |
| `unchanged` 保持原样 | 无 | 全部有效 |
| `add` 从预留入口新增并登记链调用方 | chain | 原结果仍有效，补齐 32 次读取后完成 |
| `swap` 树改用扫描引擎 | tree | 重查 64 次，答案相同 |
| `direct` 链改为直读 Store | chain | 32 次直读符合新声明 |
| `idle` 链已直读，未用的扫描实现漏边 | 无 | 当前读数仍有效，不能据此评价扫描实现 |
| `caller` 仅改变链的调用方源码 | chain | 重新采集后通过 |
| `indexed` 默认引擎跳过首条入边 | store、tree | 分别错 192 和 21 个目标，链仍有效 |
| `scan` 扫描实现跳过首条入边 | chain | 错 31 个目标，另外 640 次读取仍有效 |
| `swapped-fault` 树也换到有缺陷的扫描实现 | chain、tree | 链错 31 个，树错 21 个，原 store 仍通过 |
| `drift` 链声明走扫描引擎，实际直读 | chain | 32 个答案正确，32 次读错了入口，阻止完成 |
| `session` 在已填充 Store 上创建推导会话时报错 | `c035` 至 `c038` | 4 项失败，72 项有效，43 组义务有支持 |
| `shared` 改动共享推导实现的空白 | `c024` 至 `c058`、chain | 35 项及新装配的 32 次读取均通过 |
| `mixed` 同时引入会话错误和扫描漏边 | `c035` 至 `c038`、chain | 4 项失败且链错 31 个，两个问题均保留 |

[会话清单](../../tools/meros-audit/route-policy.json)只把 `session.rs` 关联到四个实际构造会话的测试。[同一模块](../../crates/meros-core/tests/derivation.rs)的 `c039` 直接调用 `TransitiveDeriver::plan`。这样，单改会话文件从 35 项缩到 4 项，共享实现仍按更大范围处理。这里手工核过调用关系，路径改变时应当重查清单。

13 组的局部结果与完整重跑逐组一致，7 组完成，6 组保留故障。两组直接沿用，11 组实际补交。计入各组重复执行的次数，局部共跑 **43 项具名测试和 1,024 次读取**，完整重跑为 **988 项和 8,736 次**。这里不计建立基线、编译和采集索引的开销，也没有把执行次数折算成耗时。仓库外的 Python 与 SQLite 程序另行核对了 39 份初查、补跑合并和完整报告。新版 Rust 读者离线重放第三至第五批的 22、33、42 份历史报告，97 份 JSON 内容全部一致。

<a id="verify"></a>

## 如何复现？

在仓库根目录运行。主机 CI 检查当前计划和分配器，单独的变更对照会构建临时源码副本。交叉编译需要对应 Rust 目标，最后两条还需 `qemu-system-riscv64` 与 `timeout`。

```sh
cargo xtask run firmware-heap-tests lint-budget-runner
cargo xtask smoke verify-route-evidence
cargo xtask smoke audit-routes
cargo xtask profile portable
cargo xtask smoke firmware-virt
cargo xtask smoke firmware-budgets
```

[采集和离线组合](../../tools/meros-audit/README.md)说明如何保留原始交付。[固件驱动](../../tools/meros-virt/examples/budgets.rs)对照每次启动的串口记录和退出码，要求三次耗尽都发生在预期阶段。编译错误、意外 panic 或超时均会使检查失败。
