# 第三批重构验收 · 规范变了，哪些测试结果还能用？

**第三批的 73 项全部通过，仍有两条验证义务缺少证据。** 我们把六个测试目标中的断言与规范逐项核对，列出 45 条要检查的规则。这份选集能支持 43 条。把一份真实的旧版快照规范换回现行版本后，按当时的文件级规则，旧回执中仍可沿用 65 项通过结果，支持 37 条规则。

[第四批](store-refresh.md#plans)保留了这份清单，并用原先选集外的三项测试组成另一份 76 项计划。扩展计划覆盖全部 45 条登记义务。针对同一次规范修订，[审查过的版本规则](store-refresh.md#changes)还允许沿用其中四组快照检查。

[第五批](facade-store.md#consumer)保留两份计划，另行接收索引查询的实测结果。76 项均通过时，独立消费者仍发现了故意漏掉的入边。测试对登记义务的支持和具体实现路径的覆盖需要分别核对。

[组合复核](#live) · [版本变化](#versions) · [十二包交叉编译](#portable) · [编解码注册表实测](#registry) · [复跑](#verify)

<a id="live"></a>

## 谁说应当检查什么？

文档索引知道哪些页面引用了规范。测试采集器知道哪个函数在哪次执行中通过。两者都不能单凭函数名判断它断言了哪条规则。第三个程序需要一份可以检查、可以质疑的对应表。

1. [测试清单](../../tools/meros-evidence/cases.json)在执行前给出 73 个身份。包、集成目标、源码路径、函数全名共同标识一项测试。五个 Core 目标各有 23、27、8、6、8 项，另有一项发布检查。
2. [义务表](../../tools/meros-audit/obligations.json)保留规则原意、依据文件和所需用例。72 个行为测试各归入一个主要分组，共 42 组。其中有些同时依赖多份规范，如快照集合运算还依赖 [Scope 语义](../../specs/scope-semantics.md)。组内缺一项就不能认定整组有证据。另有 1 条文件清点和 2 条选集外的规则。表中共 11 份规范目录文件和 6 份测试源码有已复核的版本。
3. [采集器](../../tools/meros-audit/src/bin/meros-materials.rs)从真实工作树调用 `evidence-index` 和 `meros-evidence`。把索引、输入摘要与测试回执保存在一起，复核时再采一份当前材料。原有两种交付格式都保留。执行前后文件变化就放弃该次采集。
4. [独立程序](../../tools/meros-audit/README.md)只带上述清单和映射，读取两份文件。它借助 `meros-proto` 分别解析图中的角色和引用，按路径连接规范，按完整测试身份连接观察。它列出新旧引用文档、缺失结果、需要复核的依据和仍可用的通过项。局部编号只在各自的图中使用。

例如 [Schema 标准](../../specs/schema/standard.md)和[推导标准](../../specs/derivation/standard.md)可以被很多文档引用。增加链接不会增加一次测试。`c073` 的[这段断言](../../xtask/tests/release_metadata.rs#L318-L332)只要求八份冻结文件存在。它还检查许可证、文档布局和生成的检查计划等，所以发布材料变动也要重跑它。

| 这份选集无法回答的问题 | 已另行执行通过的仓库测试 |
| --- | --- |
| [动态 Scope 是否导致整笔导出被拒绝](../../specs/codec-and-identity.md) | [拒绝导出](../../crates/meros-core/tests/codec.rs#L543)，计划外 1 项 |
| [活动事务是否绕过共享缓存，回滚后原缓存是否仍可用](../../specs/transaction-read-consistency.md) | [已有热缓存](../../crates/meros-core/tests/read_consistency.rs#L138)和[尚无缓存](../../crates/meros-core/tests/read_consistency.rs#L535)，计划外 2 项 |

这三项没有追加到旧清单。基线报告仍显示 `dynamic-export` 和 `transaction-cache` 为 `unmapped`。**43/45 只描述这张人工选定的表。** 未逐条审查的规范、未列出的例外及未运行的目标都在这个分母之外。

<a id="versions"></a>

## 用真实旧规范检验时间边界

从提交 `d8ddb899547e13438851155dea462532e4064aad` 取出 `specs/snapshot-semantics.md`，只在独立副本中替换这一份。旧文允许事务内复用同一修订号的热缓存。[现行规则](../../specs/snapshot-semantics.md)要求活动事务内绕过共享缓存，读取自己的未提交写入。两次都用第三批的实现和测试，因而可以单独观察规范变化。没有重建该历史提交的整套工程。

两次执行各有 73 项通过。复核旧执行时，`c065` 至 `c072` 的八条通过记录仍然存在。它们依赖的规范版本已经变化，六组旧判断转为 `stale`。其余 65 项仍有效。再以旧规则作为当前材料，尚未核对过的版本会得到 `review`，即使在它下面重新跑过测试也一样。

| 对照条件 | 观察到通过 | 可用通过 | 有证据的义务 | 原因 |
| --- | ---: | ---: | ---: | --- |
| 原样执行及还原后复核 | 73 | 73 | 43 | 两条无映射 |
| 旧快照规范下执行，按现行版本复核 | 73 | 65 | 37 | 快照版本变化 |
| 仅在快照规范末尾加空行 | 73 | 65 | 37 | 文件级判断保守，索引图逐字段不变 |
| 移除快照规范 | 73 | 64 | 36 | 另有文件清点失效 |
| 仅改变[来源与推导](../../specs/provenance-and-derivation.md)文件版本 | 73 | 35 | 23 | 20 组直接或交叉依赖它 |
| 仅改变 Scope 文件版本 | 73 | 66 | 38 | 同时影响快照分组 |
| 改掉概念指南中的一个链接 | 73 | 72 | 42 | 读者能指出来源页面，发布材料需重查 |
| 只改查询实现文件 | 73 | 0 | 0 | 尚未按实现依赖细分 |
| 破坏副本的 MIT 许可再执行 | 72 | 72 | 42 | `c073` 真实失败 |
| 用条件编译排除 `c070` 后运行 | 72 | 65 | 37 | 漏跑被发现，同文件其他七项需要复核 |
| 只从回执移除 `c070`，保持文件版本 | 72 | 72 | 42 | 仅角色连接缺一项结果 |

最后两行解释了为什么不能只数通过项。前者改过测试源码，后者模拟传输丢失。报告在 `observed` 保留缺失事实，同时在 `blocked_by` 列出其余原因。再单独把 `c070` 改为失败或忽略，读者能分别报告。移除 `c058` 时，`historical-products` 组仍保留有效的 `c052`，整组未完成。

在副本删除后，Rust 程序在空工作目录和空 `PATH` 下读取交付。仓库外的 SQLite 实现使用同一张义务表独立关联记录，22 组对照逐项核对了测试状态、文档来源、可用用例和支持数。两者共享人工判据，不能互相证明判据完整。另有 13 组无效输入被拒绝，涵盖错配运行、丢失历史链接、重复结果、悬空角色、旧裸回执、错误策略及畸形文件。

**保留哪些区别由问题决定。** 仅凭路径和链接无法发现正文变化。现在可以发现字节变化，仍需人判断语义是否改变。材料摘要用于防止误配，不能认证提交者或保证收到最新版本。可信采集、所需时点和版本更新方法见[工具边界](../../tools/meros-audit/README.md)。

<a id="portable"></a>

## 从七个库到十二个库

沿普通依赖检查 [Cargo 清单](../../Cargo.toml)，在[前七包](evidence-verification.md#portable)之上依次迁移下列五包。表中仅列这五包彼此的直接依赖，测试依赖和默认实现不计入。

| 模块 | 同批中先要具备的能力 |
| --- | --- |
| [meros-derivation](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/mechanisms/meros-derivation/Cargo.toml) | 无，可先迁移推导契约 |
| [meros-store](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/mechanisms/meros-store/Cargo.toml) | derivation |
| [meros-query](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/mechanisms/meros-query/Cargo.toml) | derivation、store |
| [meros-transaction](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/mechanisms/meros-transaction/Cargo.toml) | derivation、store |
| [meros-codec](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/mechanisms/meros-codec/Cargo.toml) | derivation、store、transaction |

查询和事务可以分别构建。十二包及一个直接依赖它们的外部库在 `riscv64gc-unknown-none-elf` 通过构建和 Clippy。外部库另在主机接入具体 Store，核对写入、推导、查询、事务和 CSR 恢复。目标仍需分配器及指针宽度原子操作。第三批没有链接固件。[第五批](facade-store.md#firmware)完成链接后，在 QEMU 虚拟机中执行了最小固件。

第三批结束时，完整 `meros` 在同一目标的编译首先停在四个仍用 `std` 的默认实现，分别是 `meros-store-memory`、`meros-query-indexed`、`meros-derivation-transitive`、`meros-codec-csr`。这四个库已在[第四批](store-refresh.md#portable)完成迁移。主机的 `runtime` 仍单独验证。本批未改冻结规范或增加 Core 第三方依赖。

<a id="registry"></a>

## 编解码注册表的代价

[CodecRegistry](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/mechanisms/meros-codec/src/lib.rs)原来按键用有序表，反向按类型用哈希表。现在两张有序表共享 `Arc<str>` 键，编码器也省去一份常驻键副本，在类型错误时再构造报错所需的键。这几处一起变化，数据不能拆成单独一项优化的收益。[上一批的 TypeRegistry](evidence-verification.md#cost)是另一张表。

Linux aarch64，Rust 1.100.1，release，固定逻辑 CPU 6。14、16、112、128、448、512 种类型分别覆盖旧哈希表三个扩容点前后。预热后交替次序串行运行 12 对独立进程，表中是各进程每次操作平均耗时的中位数。内存用另一个程序记录活跃堆申请峰值，扣除开始前已有分配，未计入碎片、栈、分配器内部和进程其他开销。

| 操作 | 迁移前 | 迁移后 |
| --- | ---: | ---: |
| 512 项，只注册类型，每键 | 132.90 ns | 111.18 ns |
| 512 项，载荷编解码器无捕获，每键 | 161.39 ns | 109.16 ns |
| 512 项，闭包各捕获一个偏移量，每键 | 177.96 ns | 129.54 ns |
| 512 项，键命中 / 核对绑定 | 27.98 / 28.75 ns | 27.46 / 28.17 ns |
| 512 项，拒绝重复键 / 同类型换键 | 38.30 / 66.01 ns | 35.50 / 61.21 ns |
| 512 项，无捕获 / 有捕获建表峰值 | 166,792 / 173,976 B | 110,752 / 118,944 B |
| 14 项，仅类型绑定峰值 | 4,384 B | 4,544 B |
| 14 项，拒绝重复键 | 16.90 ns | 18.59 ns |

512 项无捕获建表峰值降低 33.6%。小表的反例保留在最后两行。没有公开的纯反查或有序遍历接口，冲突计时包含错误构造，不能据此推算纯反查。

**整份快照的主要差别在常驻内存。** 每个规模都声明全部类型，其中两种实际承载 128 个数据对象，另写入 64 条关系和一个显式 Scope。六个规模的 CSR v1 在新旧实现间逐字节相同，恢复后再导出也相同，截断均被拒绝。

512 项的快照为 25,824 字节。导出从 53.15 到 52.99 μs，恢复从 204.98 到 205.88 μs。包含注册表的导出峰值从 445,692 到 393,564 B，操作本身的新增峰值都是 76,997 B。恢复总峰值从 437,473 到 386,081 B，新增峰值从 242,919 到 242,551 B。独立复测得到相同的内存读数和快照摘要，恢复时间从 237.27 到 233.02 μs，变化方向反转。当前数据不足以声称快照恢复加速。

<a id="verify"></a>

## 怎样复跑

在仓库根目录执行。交叉检查需要安装对应 Rust 目标。下列命令在第三批验收时检查十二个库，第五批扩展到[十八个库](facade-store.md#verify)，现行包组合见[工程分层](architecture.md#从-18-个包到-3-个包)。`verify` 包含工具的格式、Clippy、测试和联合检查。要在隔离副本里比对局部补跑和完整重跑，另行执行 `cargo xtask smoke audit-refresh`。

```sh
cargo xtask run build-no-std lint-no-std
cargo xtask run fmt-audit lint-audit audit-tests
cargo xtask verify
cargo test --locked -p meros --features runtime
```

[工具命令](../../tools/meros-audit/README.md)可以采集当前基线。复核历史版本时，在一次性副本中用 `git show d8ddb899547e13438851155dea462532e4064aad:specs/snapshot-semantics.md` 的输出替换同名文件，执行 `capture`，还原现行文件再执行 `current`。沿用捕获时的标签调用 `meros-audit`。原工作树和冻结规范保持原样。

仓库外的 `meros-wave3-lab.zip` 保存两份源码、历史文件、外部调用方、两轮注册表原始样本及 SQLite 对照脚本。普通构建和仓库内测试无需这些材料。

[路线图](../roadmap.md#refactor) · [验证指南](verification.md) · [性能实验](performance-matrix.md) · [第二批验收](evidence-verification.md)
