# 关系计算能离开标准库和默认存储吗？

**当前 `meros` 默认入口连同普通依赖共三个包**，可在仓库根运行 `cargo +stable tree --locked -p meros -e normal` 核对。`meros` 依赖 `libmeros` 和 `meros-dag`。三者默认使用 `no_std + alloc`，目标需有指针宽度的原子操作，应用提供分配器。迁移后的[职责划分](architecture.md#从-18-个包到-3-个包)和[固件检查](../../tools/meros-virt/README.md)分别回答依赖来源和编译环境的问题。

下面的分批运行记录使用当时的十八个包。 [首批](#pilot)两个基础库、[第二批](evidence-verification.md#portable)五个语义包、[第三批](obligation-audit.md#portable)五个机制包和[第四批](store-refresh.md#portable)四个默认实现就绪后，[第五批](facade-store.md#portable)依次迁移 `meros-core` 和 `meros`。可选的 `runtime` 仍由支持 `std` 的主机提供线程能力。

运行 `cargo xtask profile portable` 可以复查当前源码的裸机编译、Clippy 和[最小固件链接](facade-store.md#firmware)。主机安装模拟器后可单独运行 `cargo xtask smoke firmware-virt`。实板仍需单独验证。

[第六批](budgets-routes.md#heap)用可回收的分配器反复读写同一个 Store。`cargo xtask run firmware-heap-tests` 在主机上测试分配器和预算检查程序。`cargo xtask smoke firmware-budgets` 在 QEMU 中逐档改变堆预算，核对事务撤销、提交和后续读取。

6、8、12 KiB 三档都完成了 512 轮。每档中，应用在事务内用 `try_reserve_exact` 申请 8192 字节临时空间，256 次申请都失败，回滚后仍可继续提交。14、16、32、64 KiB 四档均能满足同样的申请。另一次试验在事务内持续插入对象，耗尽 16 KiB 堆后固件终止，无法检查[终止后的状态](budgets-routes.md#failures)。

[第七批](admission-coverage.md#heap)在写入前检查空间。16 KiB 堆上已有两个节点，再写四个各带 64 B 载荷的对象和一条关系。固件按这组写入预留 4,352 B。同样剩余 5,264 B，空闲块连成一段时能提交，实际用到的跨度为 2,384 B。交替释放后，最大空闲段只有 1,024 B，固件在开启事务前拒绝该批次。

`cargo xtask smoke firmware-admission` 在 QEMU 中逐组重建初始状态。216 组中，110 组提交原批次，61 组因总量不足被拒，45 组因碎片被拒。[106 次拒绝](admission-coverage.md#refusal)都能回读旧状态，并在保留压力缓冲区的情况下提交一次较小的载荷更新。这一结果只适用于所测写入序列与预算估计。

[第八批](allocation-history.md#heap)复用这 216 组负载。直接分配有 157 组提交原批次、59 组在写入中终止。连续预留仍能在事务开始前拒绝 106 组。若改为分段预留，原先因碎片拒绝的 45 组中，24 组可以提交，另 21 组在写入中终止。用 `cargo xtask smoke firmware-allocation` 复现时要同时看申请尺寸和可用的连续区间。

[逐次注入失败](allocation-history.md#recovery)时，25 次应用申请返回错误，能在原 Store 上核对回滚并继续提交。45 次内部普通申请失败导致终止。每次重新启动都会重建初始状态，无法从下一次成功推断上次已经回滚。

[第九批](reservations-reuse.md#heap)先在 64 KiB 堆上记录 24 种写入的分配顺序、大小、对齐和释放时点。固件用当前堆的空闲区模拟这些申请，再决定能否开启事务。`cargo xtask smoke firmware-planned` 在原来的 216 组中完成 157 笔写入，含上轮直接分配能写完、分段预留却终止的全部 9 笔。其余 59 笔在写入前被拒，其中 12 笔总量不足、47 笔受碎片影响。拒绝后都能提交小事务，全程没有终止。这个结果只覆盖已校准的写入。

[事务中的失败](reservations-reuse.md#recovery)另用 `cargo xtask smoke firmware-recovery` 复现。这次显式启用内存 Store 的 [`fallible-writes`](../architecture/fallible-reservations.md)。在相同的 70 次单点注入中，应用能处理原来的 25 次失败，另有 10 次撤销日志和 5 次关系绑定的预留失败返回给调用者。这 40 次都能在同一个 Store 上回读并继续提交，其余 30 次仍使固件终止。

[第十批联合验收](rollback-evolution.md#recovery)把两种能力放在同一个固件中，再从原堆划出备用区。主区拒绝和分配器最终返回空指针是两件事。若备用区给出了地址，应用检查接管标记后撤销。若逆操作也要申请空间，须保证这部分容量一直可用到回滚完成。实验只覆盖指定的单 hart 负载。

[第十一批](unknown-runtime.md#resources)在未标注历史下比较写前预留。按占用缩小范围后，直接能写的 400 笔中完成 389 笔，放行后没有失败。共同成功的 200 笔仍需直接写的 4.54 倍指令。固件还验证了[跨事务持续拒绝](unknown-runtime.md#recovery)，不改变默认库的分配约定。

[记录图的交叉编译](reservations-reuse.md#graph)记录了当时的 0.1.0。复验现有 [`meros-graph 0.2.0`](https://crates.io/crates/meros-graph/0.2.0) 请在仓库根运行 `cargo +stable xtask profile portable`。这个包独立于应用入口，默认和启用 `serde` 两种配置都可用 `no_std + alloc`。上述固件没有链接或运行记录图包。

两种注册表分别测量。[类型注册表](evidence-verification.md#cost)有两种普通查询变慢，部分规模的内存占用增加。[编解码注册表](obligation-audit.md#registry)在 512 种类型、无捕获闭包时，建表峰值从 166,792 降到 110,752 字节。同一负载下，整份快照的恢复时间在首次测量中略增，在复测中略降。

<a id="portability"></a>

## 不启用线程运行时，库还需要什么？

从提交 `080ef70ca083aeee1ded6f1ed90af9eaf4a96b2f` 导出 Cargo 清单、锁文件、`crates/` 和 `xtask/`，不带本地修改。主机为 `aarch64-unknown-linux-gnu`，rustc 与 Cargo 均为 1.100.1。对照组和实验组都在副本根目录执行下列命令。

```sh
cargo build --locked --lib -p meros --no-default-features --target riscv64gc-unknown-none-elf
```

**原始提交报 E0463，找不到 `std`。** 关闭默认特性本身无法移除源码对标准库的依赖。[应用入口](../../crates/meros/Cargo.toml)的 `runtime` 特性只控制[线程运行时](runtime.md)。

实验补丁改动 44 个源文件，增加 199 行，删除 106 行，没有新增产品依赖。库在非测试构建中使用 `no_std`，入口启用 `runtime` 时仍用标准库。除从 `core` 和 `alloc` 显式导入类型与宏外，还把[类型注册表](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/semantics/meros-object/src/types.rs)和[编解码注册表](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/mechanisms/meros-codec/src/lib.rs)里的 `HashMap` 换成了 `BTreeMap`。前者为名称另存一份字符串，枚举时可以直接按键序读取，省去收集再排序的步骤。这份隔离补丁当时没有测量内存与速度。两种注册表的正式实现分别在第二批和第三批接受了测量。

| 应用补丁后检查了什么 | 结果 |
| --- | --- |
| 裸机目标编译与 Clippy | `meros` 连同依赖共 18 个库编译通过，Clippy 将警告视为错误也通过 |
| 主机工作区测试，排除 `xtask` | 245 项通过，默认忽略 1 项 |
| 单独以 release 模式运行[状态机长测 `gated_ten_thousand_steps_per_tick_identity`](../../crates/meros-core/tests/state_machine.rs) | 10,000 步逐步对照通过 |
| 主机上为 `meros` 启用 `runtime` | 19 项通过，与默认测试有重叠 |

这次早期试验只生成库，未链接固件或在设备上执行。`no_std + alloc` 仍使用[堆分配](https://doc.rust-lang.org/alloc/)，最终程序须提供分配器。[类型键](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/foundation/meros-types/src/type_key.rs)等处保留了 [`Arc`](https://doc.rust-lang.org/alloc/sync/struct.Arc.html)，还要求目标支持指针宽度的原子操作。确认设备支持前，需在目标上核对链接、体积、峰值内存及分配失败时的行为。完全无堆的实现另需验证容量上限与临时空间。

<a id="pilot"></a>

## 首批迁移与早期试改的区别

[第四轮](plan-replay.md#evidence)另取含当时本地修改的副本，只应用前述补丁中 [`meros-types`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/foundation/meros-types/Cargo.toml) 和 [`meros-dag`](../../crates/mechanisms/meros-dag/Cargo.toml) 的八个源文件改动。二者都没有普通依赖。这一步不换注册表、不改包名，也不引入新依赖。

两个库的 `riscv64gc-unknown-none-elf` 构建和 Clippy 均通过。主机两包 11 项测试、启用 `runtime` 的 19 项、六批 73 项及 `cargo xtask verify` 的 20 项检查分别通过，覆盖范围有重叠。再次编译整个 `meros` 入口，当时的下一处 E0463 出现在 `meros-provenance`，已在[第二批](evidence-verification.md#portable)移除。此前的 18 库实验使用完整补丁，这次只验证第一步能否独立交付。

先前外部 `meros-plan-lab` 的 `readiness/leaf.patch` 只用于还原当时的隔离试改。当前源码已经正式移植 [`meros-types`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/foundation/meros-types/src/lib.rs) 和 [`meros-dag`](../../crates/mechanisms/meros-dag/src/lib.rs)。两包都无条件启用 `#![no_std]`，测试中需要的宏也从 `alloc` 引用。运行 `cargo xtask profile portable` 核对当前源码，勿叠加旧补丁。仍需宿主分配器和指针宽度原子操作。见[迁移顺序和后续工作](../roadmap.md#refactor)。

<a id="views"></a>

## 不先导入 Store，能选中同一批材料吗？

[评审样本](../proposals/examples/citation-review.json)里，A 两次引用 B。两份评审 `v1`、`v2` 都指向第二次引用 `r2`。从所有评审出发，沿角色引用取到全部材料，叫作本次计算的**引用闭包**。能否正确排除 `r1` 且同时保留两份评审，比只核对总数更能检验实例身份。

实验函数只接收起点和一个按编号查找目标的操作。它用集合记录已见的编号，用栈保存待访问项。每个编号最多入栈一次，遇环能终止，查找失败则返回错误。返回的集合保留可达实例，不能据此恢复每个角色上的引用次数。

| 固定视图 | 起点和可跟随的引用 | 实际核对 |
| --- | --- | --- |
| 内存 Store | 用 [`relations_of`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/implementations/meros-store-memory/src/relation.rs#L83) 取评审，用 [`bindings_of`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/implementations/meros-store-memory/src/relation.rs#L265) 读角色。非关系对象到此为止，找不到对象仍报错 | 按本库 `ObjectId` 核对七个对象，排除 `r1`，保留 `r2`、`v1`、`v2` |
| 文件中的评审 | 用本份局部名建索引，从 `review` 跟随 `roles` | 恰好选出 A、B、E、P、r2、v1、v2 |
| [分工与交接](../proposals/examples/work-handoff.json) | 单独识别这份样本的约定，起点换为 `handoff` | 选出 link1、note1、person1、work1 |

另建允许多人的 `team_review`，同一 `reviewer` 角色绑定的两人都被保留。[评审试题](../proposals/proto-trial.md#task)规定每个角色恰好一个目标，无法无损表达这个实例。若要求保留全部参与者，就应拒绝这种导出或另选双方支持的约定。

含 Store 适配的实验库通过了同一裸机目标的编译，主机上四项测试通过，含二元环和悬空引用。文件测试关闭 Store 适配，计算库没有普通依赖，测试端用 `serde_json` 读取已知样本。它检查局部名唯一和引用完整，未覆盖重复键、资源上限或完整领域约束。本轮分别构造 Store 和文件，验证同一段代码可以读取两种视图。后续[联合试验](joint-trial.md#replay)改用同一份源数据，验证不同程序能否得到同一答案。

## 如何复查

仓库根目录下可用 Bash 和 jq 独立复算两个文件的预期集合。下列查询只适用于这两份已核过的无环样本，递归本身不检测环，也不做输入校验。

```sh
meros_trial_closure() {
  jq -c --arg root "$1" '
    INDEX(.records[]; .id) as $by_id
    | [.records[] | select(.kind == $root)
       | recurse((.roles // {})[] | $by_id[.]) | .id]
    | unique
  ' "$2"
}
meros_trial_closure review docs/proposals/examples/citation-review.json
meros_trial_closure handoff docs/proposals/examples/work-handoff.json
```

```text
["A","B","E","P","r2","v1","v2"]
["link1","note1","person1","work1"]
```

原始补丁、实验源码和日志保存在仓库外的 `meros-nostd-lab` 实验包中。持有该包时，在包目录运行 `./replay.sh`，把 Meros 仓库路径作为第一个参数，即可从指定提交复跑两组对照。需要安装上述 Rust 目标和 Clippy。补丁 `nostd.patch` 的 SHA-256 为 `acefc1b4f7db72acf090fb6ab6131e99b66fe8b15a95604497461fbd5f8c90be`。仓库的常规验证不自动重做这两项试验。

后续试验用当时依赖 `std` 的 Store 实际导出，提供者退出后由封存的 Python 和 Rust 程序重算。两者都拒绝了未入选记录中的悬空引用。多人绑定无法用单值表示时，[发送端在交付前拒绝](joint-trial.md#failures)。这组主机结果不能外推为裸机运行证据。
