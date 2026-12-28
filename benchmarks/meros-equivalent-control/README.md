# meros-equivalent-control

**比较同一批记录的构建、推导、撤销和恢复成本。** 对照实现只用 Rust 标准库。先检查两边的可达结果、修订号和失败后的状态，再读时间列。若一边把同一对端点的多次关联归成一次，或者无需保存推导依据，就少做了工作，两列时间不能直接比较。

这个独立 Cargo 工作区通过公开接口调用本仓库的库。要找长链、环、重复边和高扇出下的差别，见[性能矩阵](../../docs/engineering/performance-matrix.md)。要核实一次读取是否经过替换的查询引擎，跳到[调用路径对照](#routes)。

为控制规模，[实验程序](src/shared.rs)生成由点（对象）和有方向的边（关系）组成的图。若 A 指向 B、B 指向 C，按实验中声明的传递规则，就能算出 A 到 C 的关系。这叫推导。`plain` 是独立写的普通 Rust 对照组，`meros` 使用仓库内 `meros-core` 的公开接口。两边都要给记录编号、检查引用、支持整批撤销，并为推导出的关系保留首次推导的依据（谱系）。

<a id="commands"></a>
## 选择一组实验

按[贡献指南](../../CONTRIBUTING.md)准备最新稳定版 Rust，在 **Meros 仓库根目录**运行。第一条在[独立的研究工作区](Cargo.toml)里跑测试，第二条核对并测量两组小图。

```sh
cargo xtask run control-tests
cargo xtask bench equivalent-control-bench
```

1. **核对结果。** `60n/120e` 表示 60 个点、120 条输入边，另一组是 120 个点、240 条输入边。同一规模下，两边都应显示 `PASS`，检查数 `checks`、关系数 `relations`、推导新增数 `products` 和最终修订号 `final_revision` 应分别相同。两种保存格式的字节数 `bytes` 可以不同。
2. **看计时。** 找到末尾的 `equivalent_control: all checks passed` 后，再读同一规模的 `build+derive`。它做五次完整构建和推导。`us` 给出每轮耗时的中位数（微秒），`ns/op` 是每轮平均耗时（纳秒）。另三行测整批提交、写入失败后的撤销，以及导出为字节再从内存恢复。最后一项不含磁盘读写。
3. **如果检查失败**，按出错的断言回到[共同检查](src/shared.rs)或[两边的结果比较](src/main.rs)。例如，新增数不同，就先对照从输入边独立计算出的所有可达点对，再看哪一边多算或漏算。

想继续拆分成本，把用例名放在 `cargo xtask bench` 后，例如 `cargo xtask bench derive-stages`。耗时取决于图的形状、操作次序和具体实现。

| 用例名 | 回答的问题 | 首先核对 |
| --- | --- | --- |
| `derive-stages` | 构建、规划、写入和提交分别耗时多少？ | 图规模、输入边数和 `products` |
| `incremental-derive` | 一条编辑能否只影响局部？ | 图形状 `shape`、编辑步骤 `step`、新增结果数 `products` |
| `relation-propagation` | 换一批链接，哪些编号能保留，哪些目标的直接引用数会变？ | `removed`、`added`、`count_writes`、`flips` 和窗口大小 `window_bytes` |
| `performance-matrix` | 1 万、10 万个点时，边的密度和推导如何影响内存与导出？ | 图规模、是否推导、是否超出编码预算 |
| [`store-workload`](examples/store_workload.rs) | 内存 Store、索引查询、传递推导和 CSR 编解码各阶段需要多久？ | `direct`、`derived`、`csr_bytes` 和每个阶段的 `median_ns` |

若从仓库外层脚本复用普通对照命令，底层入口为 `cargo run --locked --release --manifest-path benchmarks/meros-equivalent-control/Cargo.toml`。项目性能组合任务为 `cargo xtask profile performance`，实验清单见 [tasks.toml](../../xtask/tasks.toml)。

## 在同一批数据上检查四个默认实现

运行 `cargo xtask smoke store-workload-check`，用 64 个和 512 个节点的三叉树核对索引读数、事务提交和回滚、可达集合、缓存失效与快照往返。较大的一棵有 511 条直接关系，另推导出 2,018 条。检查通过后运行 `cargo xtask bench store-workload`，每种规模预热一次再执行九轮，报告每个阶段的纳秒中位数。

[共用工作负载](examples/store_workload/workload.rs)把输入和断言放在计时器外。查询覆盖全部节点，事务分别不改载荷、修改 1 项或 16 项。首次推导后原样重算应得到零项新增。[第四批迁移对照](../../docs/engineering/store-refresh.md#cost)在外部另用同一份工作负载比较迁移前后的两个版本，补充文档图和独立内存计数。

## 交付每个节点的入边结果

[`store_evidence`](examples/store_evidence.rs) 复用上面的建图和索引查询，单独交付推导前的 576 次读取。它按输入边的目标分组，保留插入时拿到的关系编号，再对每个节点调用 `IndexedQuery::involving_role` 查询 `path` 的 `to` 角色。即使没有入边，也保留一条观察。

```sh
cargo run -q --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml --example store_evidence -- local
```

最后一个参数是运行标识，长度为 1 到 256 个 UTF-8 字节。标准输出只有一个含 `run`、`count`、`graph` 的 JSON 对象。`graph` 使用 [meros-proto](../../tools/meros-proto/README.md) 的 `urn:example:meros:store-incoming:1` 约定。每条 `query` 关系通过 `target` 指向树规模和对象编号，通过 `expected` 和 `actual` 指向按原序排列的关系编号列表。相同列表共用一条记录。`-` 表示空列表，`error` 表示查询返回错误。

退出成功表示观察已交付。判断是否通过时，[离线复核程序](../../tools/meros-audit/README.md)还要核对运行依据、目标集合、预期编号与实际编号。例如在隔离副本中让查询跳过第一条入边，`64/1` 的预期值是 `65,66,67`，实际值为 `66,67`，两棵树合计有 192 个目标不符。事务、推导与快照的断言继续由 `store-workload-check` 执行。

<a id="routes"></a>

## 同一组入边，究竟由谁查到？

[`runtime_evidence`](examples/runtime_evidence.rs) 单独接收有序边列表、节点数、路径、引擎和页长。工作区调用方从直接依赖它的包最多的成员开始查询。`cargo xtask smoke audit-runtime` 在不修改源码的前提下启用这个调用方，并比较独立和共享生产，详见[运行时实验](../../docs/engineering/unknown-runtime.md#runtime)。

[`route_evidence`](examples/route_evidence.rs) 把运行名、调用方、选用的引擎、请求的路径与实际读取入口计数分别交付。图继续用[同一套编码](examples/store_workload/incoming.rs)。在仓库根目录运行下面的命令，分别看 `calls` 和 `graph`。每次执行使用独立的运行名。

```sh
manifest=benchmarks/meros-equivalent-control/Cargo.toml
cargo run -q --locked --manifest-path "$manifest" --example route_evidence -- --inventory
cargo run -q --locked --manifest-path "$manifest" --example route_evidence -- a tree indexed engine
cargo run -q --locked --manifest-path "$manifest" --example route_evidence -- b tree scan engine
cargo run -q --locked --manifest-path "$manifest" --example route_evidence -- c chain scan direct
```

`--inventory` 从选择读取函数的同一张表列出调用方。它不读取[审计计划](../../tools/meros-audit/routes.json)。当前输出为

```json
{"chain":{"size":32,"degree":1},"tree":{"size":64,"degree":3}}
```

`size` 是节点数，`degree` 是每个父节点最多接收的子节点数。重复名称、与测试编号或 `store` 冲突的名称、无效规模和分支数都会使命令失败。把这份清单与计划逐项比对，可以发现程序新增了调用方却忘了登记。清单只说明程序可以选择哪个入口，确认运行情况仍需读取回执。

| 参数 | 可选值与实际行为 |
| --- | --- |
| `caller` | [`tree`](examples/route_evidence/tree.rs) 按编号顺序检查 64 个节点的三叉树。[`chain`](examples/route_evidence/chain.rs) 按编号倒序检查 32 个节点的链，节点 2 指向节点 1，依此类推 |
| `engine` | `indexed` 保留默认组合。`scan` 通过 `MerosCore::builder` 把 [`ScanQuery`](examples/route_evidence/scan.rs) 接到已经写入数据的 Store |
| `path` | `engine` 使用选定的 `QueryEngine`。`direct` 直接读取 Store 的角色索引，绕过查询引擎 |

`ScanQuery` 只声明 `query.base`。它枚举对象，筛出所属模式匹配的关系，逐一读取绑定，保留关系身份。查目标入边时不调用 Store 的反向索引。`cargo xtask run control-tests` 在 `Store` 和 `SnapshotStore` 两个后端上运行[公开的查询一致性检查](../../crates/meros-conformance/src/lib.rs)，还核对平行关系、顺序、错误优先级及八种调用组合。

在隔离副本中让扫描引擎每次漏掉首条入边，三叉树有 21 个目标不符，链有 31 个目标不符。默认引擎和直接读取的答案保持正确。若只让链的调用方将 `engine` 请求改走 `direct`，答案仍全部相符，但 `calls.direct` 变为 32，两个引擎计数都为 0。计数来自三处读取入口，包含返回错误的调用，只说明这次运行经过哪些入口。读者还需要核对调用方、版本和运行依据。

<a id="reading-the-build-and-derivation-timings"></a>
## 拆开构建与推导

`derive-stages` 给发布模式的主程序传入 `--stages`。每种图上两边各新建 11 个 Store，交替先后顺序。每列是整批操作的独立中位数，单位为纳秒。各列相加未必等于 `wall`。

| 字段 | 计入内容 |
| --- | --- |
| `open`、`type`、`schema`、`annotation` | 打开实例与逐类注册。Meros 的 `open` 包含载荷编解码器注册 |
| `objects`、`relations` | 复制标签、收集 ID，再转换关系参数、校验、写入与维护索引 |
| `plan` | 读取输入和计算传递闭包 |
| `apply` | Meros 开启事务、校验、写入、谱系和撤销记录。普通实现直接写入并在此推进修订号 |
| `commit`、`drop_plan` | Meros 单独计时提交和释放推导计划 |
| `wall` | 从打开到释放临时节点 ID。生成图、计算参考闭包、校验和最终销毁 Store 在计时外 |

`listings` 和 `bindings` 在另一个不计时的 Store 上统计规划器调用次数。校验会比对参考闭包、ID、绑定顺序、来源、谱系、修订号和再次推导的结果。Meros 的普通与分阶段路径还必须导出相同的 CSR 字节。

<a id="reading-the-incremental-timings"></a>
## 一次只改一条关系

`incremental-derive` 在八种图上轮换四种模式。每种模式重新构建 Store，先校验再测五轮，分别报告各项纳秒中位数。

- **重复推导。** `derive` 行中的 `edit_ns` 是输入修改时间。`wall_ns` 只计普通 `derive()`。与 `session_edit_ns`、`session_plan_ns`、`session_ns` 比较时，注意会话规划与整体运行使用各自的 Store。各步骤沿用前面已物化的结果。最后两步共用一个普通事务，`tx_repeat` 的 `settle_ns` 包含两步的回滚。没有初始产物时跳过删除产物。
- **局部变化。** `locality` 逐步增加互不相连的六节点链。每次为另一条链增加一条边，比较同一视图上普通和会话规划的耗时。若 `products` 不变而 `plan_ns` 持续增长，检查是否读了无关分量。
- **是否物化。** `reachability` 比较原图上的广度优先搜索与闭包图上的直接查询，两者都返回完整目标集。CSR 字节数包含谱系与全部 97 个对象，其中一个是预留端点。编码在计时之外。读得很少时，省下的遍历时间可能不足以覆盖维护和保存成本。

## 直接支持的增删

[关系传播实验](examples/relation_propagation.rs)从受影响源的完整目标列表开始，使用当前 `meros` facade。对照组模拟原工作依赖适配器的 `BTreeSet` 差分，逐边改计数并合并存在性翻转。双方返回同样的关系身份信息。每轮正向编辑后再通过一次事务恢复原端点，两个方向都独立全量重算，检查端点、保留的关系 ID、支持计数和最终翻转。链与菱形只计算直接入边提供的支持。换源保持目标支持数，仍会产生关系更换。重复声明只采用最后一个完整目标集合。

每种图各跑 128 和 4,096 个节点，预热 4 轮，轮换顺序后各记录 21 轮正向编辑。`edit_ns` 计入对账与事务，`support_ns` 计入传播。两者均排除造图、输入发现、全图核对和持久化。双方使用同一个 8 版窗口策略。`publish_ns` 包含淘汰，空批次跳过发布。`latest_ns`、`replay_ns` 分别从本次编辑的基线和最早留存基线查找，遍历批次头并累加边数，取 64 次均值，未遍历每条边。

`csr_bytes` 为实际编码长度，`count_rows` 为非零支持键数。`receipt_bytes` 与 `window_bytes` 按结构大小、预留槽数和所持向量容量计算，排除分配器开销。已发布的回执已计入窗口，两列不能相加。

<a id="layout"></a>
## 源码与核对方法

- [入口](src/main.rs)和[共同负载与断言](src/shared.rs)分别驱动[普通 Rust 实现](src/plain.rs)和 [Meros 实现](src/meros_impl.rs)。
- [阶段计时](src/stages.rs)负责分段对照。[增量实验](examples/incremental.rs)在预热时核对有序计划、触发输入、事务内视图和回滚后的图。[规模矩阵](examples/performance_matrix.rs)覆盖规模、密度与资源上限。

<a id="results"></a>
## 结果与适用范围

[初始功能等价成本记录](../../docs/archive/evidence/meros-equivalent-cost-comparison.md)保留当时的实现和数据。当前讨论请查[构建与推导对照](../../docs/engineering/performance-matrix.md#build-and-derivation)、[重复推导和物化取舍](../../docs/engineering/performance-matrix.md#repeated-derivation)与[完整规模矩阵](../../docs/engineering/performance-matrix.md)。
