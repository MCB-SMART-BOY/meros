# 第五批验收 · 从应用入口启动固件，用独立读者检查入边

同一处索引错误在三个入口表现不同。直接读 Store 能找到关系，选定的 76 项测试全部通过。走默认查询引擎的主机程序却发现 192 处差异，最小固件也漏掉了它唯一的入边。现在可以在原程序退出后，凭交付的记录重建这个判断。

[默认依赖](#portable) · [链接与启动](#firmware) · [独立读者](#consumer) · [局部补跑](#refresh) · [复现](#verify)

本文保留第五批实测值。[第六批](budgets-routes.md)已换用可回收分配器，并在主机 CI 中增加树和链的读取入口检查。当前 `firmware-virt` 报告活跃字节与占块峰值，旧的累计游标只用于描述当时的固件。

<a id="portable"></a>

## 默认应用入口需要什么？

从[第四批的十六个库](store-refresh.md#portable)开始。先迁移 [`meros-core`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/meros-core/src/lib.rs)，保留默认实现的组合与能力检查。再迁移 [`meros`](../../crates/meros/src/lib.rs)，显式导入 `alloc` 中的集合、字符串与宏，错误链使用 `core::error::Error`。这两步各自先在目标上复现缺少 `std` 的编译错误，再分别验证目标构建。

第五批测量时，`meros` 默认普通依赖树含自身共十八个库，均使用 `no_std + alloc`，需要堆和指针宽度原子操作。当前三个包的结构见[分层说明](architecture.md#从-18-个包到-3-个包)。当时没有新增 Core 第三方依赖或更改冻结规范。[`runtime`](runtime.md) 仍是需要显式启用的主机功能。打开它会引入 `std`，原有所有者线程、有限队列与票据继续工作。在该裸机目标上显式开启该功能，编译器报告找不到 `std`。

| 实际检查 | 结果 |
| --- | --- |
| `riscv64gc-unknown-none-elf` 库构建和目标 Clippy | 十八个库通过，两个新迁移包的目标 Rustdoc 也通过 |
| 主机默认 `meros-core` 与 `meros` | 171 项通过，默认跳过的 1 项长回放另行通过 |
| 主机 `cargo test --locked -p meros --features runtime` | 19 项通过，其中 [8 项](../../crates/meros/tests/runtime.rs)直接检查跨线程行为 |
| 主机示例 | `quickstart`、`facade_helpers`、`readme_demo`、`modular_architecture` 均运行成功 |

各组覆盖有重叠，不能相加作为独立测试总数。`meros-conformance` 属于主机验证工具，不在默认应用的普通依赖树内。

<a id="firmware"></a>

## 链接成功以后能执行什么？

[独立固件](../../tools/meros-virt/README.md)只直接依赖默认 `meros`。先写入载荷 11、22，再写入从对象 1 到对象 2 的关系 3。分别用应用的 `Query` 读视图和默认组合的 `IndexedQuery`，按角色 `to` 读取对象 2 的入边。两条路径分别与写入返回的 ID 比较。故障版只在临时副本里让 [`IndexedQuery::involving_role`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/implementations/meros-query-indexed/src/lib.rs) 对每次读取跳过第一项。

| QEMU virt 单核 | 直接读视图匹配 | 索引返回条数 | 分配游标 | 退出码 |
| --- | --- | ---: | ---: | ---: |
| 默认入口 | 是 | 1 | 4,904 B | 0 |
| 注入 `skip(1)` | 是 | 0 | 4,872 B | 1 |

正常版的串口输出如下。

```text
from=1 to=2 edge=3 direct=true indexed_count=1
PASS heap_cursor=4904
```

在 Linux aarch64、Rust 1.100.1 下构建 release，用 QEMU 11.1.4 在 M 模式启动。两份 ELF 入口均为 `0x80000000`，无动态段、解释器或未定义符号。正常版 `.text` 为 35,028 B，`.rodata` 为 952 B，二者之间有 4 B 对齐空隙。`.data` 为 0 B，`.bss` 为 65,552 B，包含 64 KiB 堆。[链接脚本](../../tools/meros-virt/virt.x)另留 64 KiB 栈。链接器只保留本次调用可达的代码。

启动汇编、设备访问、分配器与 panic 处理由这个最终程序提供。单调分配器不回收空间，游标是含对齐的累计占用。**这里只验证了一个模拟平台上的一次启动和读写。** 实板、长期运行、内存耗尽后的行为、其他目标和无堆环境都需要各自的验证。

<a id="consumer"></a>

## 怎样在没有 Store 的机器上查出缺失的入边？

[两份测试计划](store-refresh.md#plans)的文件和编号原样保留。原计划 73 项能支持 43 组登记义务，76 项能支持 45 组。选集的查询直接访问 Store，`uncovered_components` 仍列出 `meros-query-indexed`。若只看这两份计划，换成漏掉入边的实现，结果不会变。

1. [第三个生产者](../../benchmarks/meros-equivalent-control/examples/store_evidence.rs)共用 [Store 负载](../../benchmarks/meros-equivalent-control/examples/store_workload/workload.rs)的构图与查询路径。它向 `meros-proto` 交付每个目标的预期和实际关系编号，包含没有入边的叶子。查询返回错误时记录 `error`。
2. [离线读者](../../tools/meros-audit/src/store.rs)按本图角色解析目标、预期和实际列表，再从三叉树构造规则独立重算预期。先发放 N 个节点编号，随后按子节点顺序逐条插入指向父节点的关系。编号为 i 的父节点对应第 3i−2 到第 3i 条关系，最多取到第 N−1 条，关系编号是序号加 N。
3. 两棵树共需 64 + 512 个目标。伪造预期、重复目标、遗漏目标、错用运行名会被拒绝。完整但不匹配的观察会进入失败报告。读者保留实际顺序和重复项。旧观察过期、缺少交付或依据未审也都会阻止联合通过。

第一棵树的根 `64/1` 应收到 `65,66,67`，故障版只交付 `66,67`。两棵树分别有 21 和 171 个非叶节点，每个少一条。其余 384 个叶节点预期为空，实际也为空。这样即使 `summary.open` 仍为 0，读者也能得出 `store.state = failed`、`complete = false`。判断联合验收时使用 **`complete`**。这项独立观察没有占用测试编号，也没有改变 45 条义务的分母。

另在同一份临时副本中运行 `xtask`。注入故障后，`verify-evidence` 和 `verify-evidence-76` 仍分别通过 73 和 76 项。`verify-store-evidence` 与 `firmware-virt` 均返回 1。撤销这一行改动，两者再次返回 0。这个对照同时检查了查询结果和调用方能否根据退出状态停止流程。

<a id="refresh"></a>

## 哪些变化值得补跑？

在隔离副本中，对同一份当前材料分别执行局部与全量方案。全量方案每次重新执行全部 76 项和 576 次独立查询。局部方案先在无 Cargo、无工作树的空目录中调用读者，再严格按 `refresh` 采集，允许只交付 `store`。每轮对比逐例观察、义务状态与有效用例、Store 差异明细、补跑和待审清单、汇总与联合结论。

| 相对基线的变化 | 补跑测试数 | 重跑消费者 | 有效测试数 | 有证据的义务 | 联合判断 |
| --- | ---: | --- | ---: | ---: | --- |
| 只有原 73 项 | 3 | 是 | 76 | 45 | 通过 |
| 已有 76 项，缺独立观察 | 0 | 是 | 76 | 45 | 通过 |
| 仅改消费者源码末尾空行 | 0 | 是 | 76 | 45 | 通过 |
| 快照规范多一个末尾空行 | 0 | 否 | 76 | 45 | 通过 |
| 真实历史快照规范换回现行版 | 3 | 否 | 76 | 45 | 通过 |
| 只改 CSR 源码末尾空行 | 1 | 否 | 76 | 45 | 通过 |
| 只改传递推导源码末尾空行 | 35 | 否 | 76 | 45 | 通过 |
| 默认查询丢失首条入边 | 0 | 是 | 76 | 45 | 192 处不符 |
| 内存 Store 公共入口多一个末尾空行 | 75 | 是 | 76 | 45 | 通过 |
| 动态 Scope 导出错误类型不对 | 1 | 否 | 75 | 44 | `c074` 失败 |
| 空计划错误地报告新增一条 | 35 | 否 | 58 | 35 | 18 项失败 |
| 事务内错误地读共享热缓存 | 7 | 否 | 75 | 44 | `c075` 失败 |
| 在动态 Scope 创建时触发断言 | 7 | 否 | 69 | 40 | 7 项失败 |
| 未经审查地反转编解码 C05 | 0 | 否 | 75 | 44 | `c074` 待审 |

**14 组局部与全量判断逐组一致，8 组通过，6 组保留故障或待审结论。** 共补跑 167 项具名测试和 5 次消费者。仓库外的 SQLite 读者按四元测试身份与图内角色复算，逐组核对真实回执、差异和裁决。两种读者共用登记的测试与义务清单。结论的适用范围受这些人工选择限制。

**为什么缓存故障要跑七项？** [`dynamic.rs`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/implementations/meros-store-memory/src/dynamic.rs)还负责创建动态 Scope。[七项调用清单](../../tools/meros-audit/store.json)包含来源 `c059、c060`，快照 `c068、c069`，导出 `c074` 与事务 `c075、c076`。在共同创建入口加入必然失败的断言后，完整重跑恰好只有这七项失败。于是同一个热缓存故障从[上一轮](store-refresh.md#changes)的 75 项缩到 7 项，仍能定位 `c075`。若只跑两个缓存用例，就无法发现创建路径上的另外五项失败。

此处按已核对的文件职责选取测试，未做自动调用图推断。若增加跨模块入口、改变共享缓存类型或移动职责，需重审依赖并用全量执行核对。其他 Store 源码仍保守地牵动 75 项和独立消费者。共同构建输入变化时停用整批旧结果。未审规范即使重跑全绿也要人工复核。

<a id="verify"></a>

## 在仓库根目录复现

| 命令 | 范围 |
| --- | --- |
| `cargo xtask profile portable` | 十八包构建与 Clippy，固件格式、Clippy 和最终链接。需安装 `riscv64gc-unknown-none-elf` |
| `cargo xtask smoke firmware-virt` | 需 `timeout` 和 `qemu-system-riscv64`，单独启动正常固件 |
| `cargo xtask smoke runtime` | 主机所有者线程、队列与取消 |
| `cargo xtask run verify-evidence verify-evidence-76` | 原有两份计划 |
| `cargo xtask smoke verify-store-evidence` | 独立复现第五批的 76 项与 576 次查询。当前 CI 用 [verify-route-evidence](budgets-routes.md#verify) 同时检查这部分和两个新调用方 |
| `cargo xtask smoke audit-refresh` | 单独执行表中除历史换版外的 13 组，包括故障对照 |

完整的历史对照需要相应 Git 对象。沿用[第四批的历史来源](store-refresh.md#verify)，在仓库外的新目录保留结果。

```sh
tmp=$(mktemp -d)
git show d8ddb899547e13438851155dea462532e4064aad:specs/snapshot-semantics.md >"$tmp/old.md"
cargo run --locked -q --manifest-path tools/meros-audit/Cargo.toml --example refresh -- --historical "$tmp/old.md" --out "$tmp/results"
```

[采集和离线合并命令](../../tools/meros-audit/README.md) · [验证指南](verification.md) · [下一步](../roadmap.md#refactor)
