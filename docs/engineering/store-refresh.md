# 第四批验收 · 默认 Store 的代价与局部补跑

本文记录第四批工作树。当前 [第五批验收](facade-store.md)已把默认入口接入固件，并将独立查询结果交给离线读者。下表的任务范围以当时版本为准。

**四个默认实现都可以在裸机目标编译。** 把第三批文档图装入真实 Store，迁移前后得到相同的关系、推导和 CSR 字节。三种负载各测 13 个阶段，活跃堆申请的新增峰值逐项相同。

**局部补跑复现了全量执行的判断，也复现了它的盲区。** 扩展计划的 76 项可以支持 45 条登记义务。故意让默认索引查询漏掉第一条入边，76 项仍全部通过。直接调用查询引擎的 Store 检查发现了缺失的关系编号，现已随 `cargo xtask verify` 执行。

[移植边界](#portable) · [性能和内存](#cost) · [从 73 到 76](#plans) · [变更对照](#changes) · [xtask 复跑](#verify)

<a id="portable"></a>

## 先看普通依赖

[第三批的十二个库](obligation-audit.md#portable)已提供推导、Store、查询、事务与编解码机制。用 Cargo 核对普通依赖后，以下四个默认实现处于同一层，可以各自构建。

| 默认实现 | 它实际提供什么 | 如何核对 |
| --- | --- | --- |
| [meros-query-indexed](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/implementations/meros-query-indexed/Cargo.toml) | 索引查询 | 对每个目标比较全部入边 ID |
| [meros-derivation-transitive](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/implementations/meros-derivation-transitive/Cargo.toml) | 传递推导及会话 | 与独立遍历比较可达对，原样再推导应新增零项 |
| [meros-codec-csr](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/implementations/meros-codec-csr/Cargo.toml) | CSR 编解码 | 核对恢复后的绑定、来源、谱系以及再次导出的字节，拒绝截断输入 |
| [meros-store-memory](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/implementations/meros-store-memory/Cargo.toml) | 对象与关系存储、缓存、事务 | 核对提交、回滚、未提交写入的可见性及缓存失效 |

本次显式从 `core`、`alloc` 导入已有实现所需的类型和宏，沿用原算法和容器。真实 Store 的动态缓存使用内部可变性。动态 Scope 测试中的 `std::sync::Mutex` 只用于主机测试。没有修改冻结规范或引入 Core 第三方依赖。

`cargo xtask profile portable` 在 `riscv64gc-unknown-none-elf` 上构建并对十六个库运行 Clippy。仓库外的独立 `no_std` 库直接实例化四个默认实现，同一份代码通过目标构建、目标 Clippy 及两项主机测试。四个实现和 `meros-core`、`meros-conformance` 的主机回归在迁移前后均有 222 项通过，默认跳过的长回放由主机完整检查单独执行。

第四批结束时，完整 `meros` 的目标构建停在当时仍用 `std` 的 [meros-core](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/meros-core/src/lib.rs)。[第五批](facade-store.md#portable)完成了余下两个库的迁移和固件链接。

<a id="cost"></a>

## 真实 Store 做了哪些工作

用同一份[负载](../../benchmarks/meros-equivalent-control/examples/store_workload/workload.rs)分别链接第三批结束和第四批完成时的源码。为避免写文档的过程改变输入，两边固定使用第三批 `evidence-index` 导出的 76 个页面及 606 条直接链接。每个节点的载荷为按路径排序后的序号，声明可传递的可达关系，核对直接链接与推导产品。计时排除 Markdown 解析、文件系统及正文载荷编码。

| 负载 | 节点 | 直接关系 | 推导新增 | CSR v1 字节 |
| --- | ---: | ---: | ---: | ---: |
| 文档图 | 76 | 606 | 5,094 | 558,887 |
| 小三叉树 | 64 | 63 | 135 | 19,466 |
| 大三叉树 | 512 | 511 | 2,018 | 251,943 |

三种图迁移前后导出的快照逐字节一致，恢复后重新导出也一致。下表列出文档图首轮结果，耗时单位是 μs。最后一列为每个阶段相对其入口的新增活跃堆申请峰值，单位是字节，两版相同。

| 操作 | 迁移前 | 迁移后 | 新增峰值 |
| --- | ---: | ---: | ---: |
| 建图并保留编号 | 133.616 | 133.568 | 228,668 |
| 逐个查询 76 个节点的入边 | 16.792 | 16.424 | 8,768 |
| 空事务提交 | 0.272 | 0.240 | 0 |
| 修改 1 项并回滚 | 0.544 | 0.528 | 504 |
| 修改 1 项并提交 | 0.096 | 0.104 | 504 |
| 修改 16 项并回滚 | 1.392 | 1.360 | 2,304 |
| 修改 16 项并提交 | 1.048 | 1.024 | 2,304 |
| 首次完整推导 | 1,987.069 | 1,983.429 | 4,720,560 |
| 原样再次推导 | 644.079 | 638.743 | 414,964 |
| 导出 | 661.039 | 665.031 | 2,889,776 |
| 恢复 | 3,357.770 | 3,362.306 | 3,655,264 |
| 动态 Scope 冷读 | 162.328 | 162.744 | 1,448 |
| 动态 Scope 热读 | 0.352 | 0.344 | 512 |

Linux aarch64、Rust 1.100.1、release，固定逻辑 CPU 6。每轮预热后交错执行 12 对进程。每进程先预热再执行九次，每阶段取进程内中位数，再取进程间中位数。第二轮交换首对顺序，导出从 670.543 到 665.807 μs，恢复从 3,368.586 到 3,363.642 μs，变化方向与首轮相反。短操作受时钟精度影响。**当前证据支持行为和空间开销保持稳定，未显示整体加速。**

计时程序不带分配计数器。另一个程序记录活跃申请的变化量，每版每轮重复两次。三种图共 39 组新增峰值和结束时净变化在两版、两轮中均相同。阶段峰值不相加，未计入分配器内部、碎片、栈及进程其他开销。文档图首次推导后仍保有 2,910,312 字节新增申请，后续可优先检查生成与存储产品的成本。

<a id="plans"></a>

## 原有 73 项保留，三项补齐两条义务

[原清单](../../tools/meros-evidence/cases.json)逐字节保留。原命令仍检查六个完整目标。另一份计划按原编号加[三个明确的函数](../../tools/meros-evidence/cases-extra.json)，在八个目标中按测试全名精确运行。

| 编号 | 实际断言 | 补足的义务 |
| --- | --- | --- |
| `c074` | [拒绝导出含动态 Scope 的 Store](../../crates/meros-core/tests/codec.rs#L543) | [编解码 C05](../../specs/codec-and-identity.md) |
| `c075` | [事务内的热缓存不掩盖写入，回滚后原缓存仍命中](../../crates/meros-core/tests/read_consistency.rs#L138) | [事务读一致性 C02、C04](../../specs/transaction-read-consistency.md) |
| `c076` | [事务内冷求值不创建共享条目](../../crates/meros-core/tests/read_consistency.rs#L535) | 与 `c075` 共同支持事务缓存隔离 |

按原规则，73 项通过对应 43 组有证据，另外两组没有用例映射。按扩展规则审查同一次 73 项选择，读者会指出三项缺失。补入 `c074` 和 `c075` 后，缓存隔离仍缺一项。三项全齐后，45 组均得到支持，其中 44 组检查行为，一组检查规范文件清点。这个分母只包含[人工登记的规则](../../tools/meros-audit/obligations.json)。

`meros-materials capture73` 在运行原选择时一并采集分组源码摘要、规范版本、文档索引和八份测试文件摘要。扩展读者因此可以核对两份清单的共同部分。已保存的第三批历史交付仍可用原命令复核。缺少分组材料的旧回执不能直接补出分组依据。

<a id="changes"></a>

## 怎么知道局部补跑没有漏掉失败？

[离线读者](../../tools/meros-audit/src/audit.rs)先用当前材料、指定基线和[扩展规则](../../tools/meros-audit/plan76.json)列出 `refresh` 和 `review`。采集器只补跑前者。读者在没有 Cargo 和仓库的工作目录中合并回执，再与同一份当前材料下独立运行的全部 76 项比较。历史来源和新的判断分别保留。

| 在独立副本中做的变化 | 可沿用 | 实际补跑 | 最终有效 | 有支持的义务 |
| --- | ---: | ---: | ---: | ---: |
| 从 73 项扩到 76 项 | 73 | 3 | 76 | 45 |
| 快照规范末尾增加一个空行 | 76 | 0 | 76 | 45 |
| 真实旧版快照规范换回现行版 | 73 | 3 | 76 | 45 |
| 只改 CSR 源文件末尾空行 | 75 | 1 | 76 | 45 |
| 只改传递推导源文件末尾空行 | 41 | 35 | 76 | 45 |
| 只改内存 Store 源文件末尾空行 | 1 | 75 | 76 | 45 |
| 让默认索引查询漏掉第一条入边 | 76 | 0 | 76 | 45 |
| 动态 Scope 导出返回错误的错误类型 | 75 | 1 | 75 | 44 |
| 空推导计划错误地报告新增一条 | 41 | 35 | 58 | 35 |
| 事务内错误地读取共享热缓存 | 1 | 75 | 75 | 44 |
| 将未审过的 C05 改成要求导出成功 | 75 | 0 | 75 | 44 |

11 组对照中，局部组合与完整重跑的逐例观察、每条义务的状态及有效用例、补跑和复核清单、汇总全部相同。仓库外另用 SQLite 按局部 ID 还原两份交付的四元测试身份，按场景独立列出预期影响范围并核对。两位读者共用人工义务表，不能由此证明映射完备。

**变更前后的依据。** 仅归一化规范文件尾部多余的换行，保留原始摘要。对[快照规范](../../specs/snapshot-semantics.md)提交 `d8ddb899547e13438851155dea462532e4064aad` 到现行版这一对已审摘要，旧规则和新规则在事务内动态缓存可见性上有差异。显式允许继承修订号、集合运算、惰性读取和角色连接四组。保守地复跑缓存和事务快照两组的 `c068`、`c069`、`c072`。比[原文件级规则](obligation-audit.md#versions)少复跑五项。这是对特定方向的人工判断。实验固定第四批代码，只切换一份真实历史文件。反方向和未登记的规范版本不能自动获得同样待遇。

**代码变动与实际故障。** 依据调用路径将四个实现的 `src/` 和 `xtask/src/` 分别记录，公共源码、构建清单或构建脚本变化按整批处理。修改实现源文件的空行用于检验分组范围。再故意引入真实错误，结果能否重现才是关键。CSR 错误只需执行 `c074`。事务热缓存错误由 `c075` 检出。空推导错误导致 18 项失败，局部执行 35 项与全量执行得到完全相同的失败名单。旧成功不会覆盖新失败。

**两种必须谨慎解释的成功。** 在 C05 被改写后，完整重跑仍有 76 条通过观察。`c074` 需要人重新核对规范与断言，只能采信 75 条。旧回执还记录了版本不同，当前回执只记录依据未审，诊断细节因此不同。另一例中，选集直接调用 Store 查询，未经过 `meros-query-indexed`。它在 `uncovered_components` 中明确列出。故意漏掉入边时，另一个[经过 IndexedQuery 的调用方](../../benchmarks/meros-equivalent-control/examples/store_workload/workload.rs#L113)检测到缺失的 `ObjectId(65)`。恢复实现后通过。

<a id="verify"></a>

## 哪些步骤已交给 xtask？

| 命令 | 做什么 | 默认主机验证 |
| --- | --- | --- |
| `cargo xtask profile portable` | 编译十六包，对同一目标运行 Clippy，需安装对应 Rust 目标 | 单独运行 |
| `cargo xtask smoke store-workload-check` | 对两种树执行完整的 Store 行为检查 | 纳入 |
| `cargo xtask bench store-workload` | 对同一负载执行 release 计时 | 单独运行 |
| `cargo xtask run verify-evidence verify-evidence-76` | 分别执行两份真实计划 | 纳入 |
| `cargo xtask run audit-tests` | 检查版本登记、局部替换和失败路径 | 纳入 |
| `cargo xtask smoke audit-refresh` | 在临时副本执行表中除历史版本外的十组对照 | 单独运行 |

查看[任务定义](../../xtask/tasks.toml)及[生成清单](verification.generated.md)。`xtask` 调度构建与测试，交付的读取和采纳规则仍放在[独立工具](../../tools/meros-audit/README.md)。后者可离开仓库复核。使用者须确认输入来自可信采集和所需时点，摘要不能认证提供者或检测未收到的新计划。

在含历史提交的源码仓库根目录，额外加入历史场景并保留交付文件可运行下列命令。使用仓库外的新目录。第四批运行 11 组，当前程序运行[14 组](facade-store.md#refresh)。

```sh
tmp=$(mktemp -d)
git show d8ddb899547e13438851155dea462532e4064aad:specs/snapshot-semantics.md >"$tmp/old.md"
cargo run --locked -q --manifest-path tools/meros-audit/Cargo.toml --example refresh -- --historical "$tmp/old.md" --out "$tmp/results"
```

仓库外 `meros-wave4-lab.zip` 保存了两份源码、历史文件、独立调用方、十一组原始交付、SQLite 对照和两轮 Store 计时与分配样本。常规验证不需要 Python、Git 历史或实验包。

[路线图](../roadmap.md#refactor) · [验证指南](verification.md) · [性能矩阵](performance-matrix.md)
