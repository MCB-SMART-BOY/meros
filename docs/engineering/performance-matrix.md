# Meros Core 性能与复现实验

「实现核心」依赖「写设计文档」，「发布 v0.1」又依赖「实现核心」。如果每天都要查改设计可能影响哪些工作，是每次沿着依赖查两步，还是提前算出发布也依赖设计，把结果存起来？

在[任务示例](../../crates/meros/examples/readme_demo.rs)里，任务是点，直接依赖是有方向的边，合起来就是一张图。示例只查直接记录。为了比较不同规模与形状，后面的推导实验另用程序生成图，明确声明哪些关系可以传递，再让 Meros 算出间接关系（**推导**）。把计算结果也存为关系，叫作**物化**。这样做可能让查询更快，也要多付出首次计算、写入和保存的成本。

**还要问：删除直接依赖后，旧结果能继续用吗？** Meros 会保留已经写入的推导结果和首次推导的依据（谱系）。如果要回答「现在还受影响吗」，应沿仍有效的直接依赖查询，或从它们重新构建结果。比较快慢前先确认两种做法回答的是同一个问题。

看一个[实测例子](#when-to-materialize)：在一条有 96 个点的长链上，每批从 8 个起点分别查出所有能到达的点。提前存下结果后，每批用时从 17.20 降到 13.06 微秒。按当时的测量，约需 401 批查询才能抵消首次推导的时间，还没算额外的存储和更新成本。只查一次，沿链查更划算。

研究注册表时，先分清[类型注册与反查](evidence-verification.md#cost)和[载荷编解码及快照](obligation-audit.md#registry)。两份对照都包括小表、扩容点两侧与活跃堆申请峰值。

## 先把问题和计量单位对上

| 你需要什么结果 | 成本从哪里来 | 哪种情况会变贵 |
| --- | --- | --- |
| 找到 B 的每一次引用 | 默认实现按角色与对象[查索引](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/src/memory/relation.rs)。有 k 条命中，列全至少要读 k 个编号。只问「是否存在」可以早停 | 大量重复引用指向同一篇 B，返回结果本身变大。只保留不同页面名会丢掉被评的那一次 |
| 交付一条评语 | [检查与选择](../../tools/meros-proto/graph/src/lib.rs)先建有序索引，检查全部记录。选择时扫描起点，每个可达编号至多入队一次，再复制保留的记录和字符串 | 对固定角色和有界键长，n 条记录、m 条引用的索引和查找上界为 O((n+m) log(n+1))，另计输出字节。即使只要一条评语，检查时也要保留全图索引。若它间接引用所有记录，输出就和输入一样大 |
| 频繁查间接依赖 | [长链历史实验](#when-to-materialize)每批省约 4 微秒，CSR 从 8,376 增至 468,271 字节。这是快照大小，不能据此推算峰值内存 | 长链的可达对数可随点数平方增长。环形样本在不同进程里有时更慢。输入频繁删除时还得计算重建成本 |

上表的复杂度来自实现，时间来自特定输入。迭代次数、字节数与 CPU 指令数是三种不同的量。这里没有测指令数，也不能用一次墙钟测量推算别的机器能处理多少条。要给自己的应用定预算，至少记录图形状、重复率、载荷长度、命中数量和读写比例。对照两种实现的同一结果，再分别量构建、稳态读写、恢复、堆峰值和导出字节。

## 第一次跑对照实验

按[贡献指南](../../CONTRIBUTING.md)准备最新稳定版 Rust，在 **Meros 仓库根目录**依次运行。`xtask` 是仓库的任务工具。先检查行为，再查看将要执行的计时命令，最后才运行实验。

```sh
cargo xtask smoke derivation-reference
cargo xtask bench equivalent-control-bench --dry-run
cargo xtask bench equivalent-control-bench
```

第一条用[独立算法](../../crates/meros-core/tests/derivation_reference.rs)核对哪些点之间有路径。第二条只显示计划。第三条把同样的图和操作交给两份实现：只用 Rust 标准库写的对照组 `plain` 和使用本仓库核心库的 `meros`。

先看两种规模下两边是否都显示 `PASS`，再找末尾的 `equivalent_control: all checks passed`。如果检查失败，先查[哪条断言没有满足](../../benchmarks/meros-equivalent-control/src/shared.rs)。通过后，在同一规模的 `build+derive` 行横向比较两边的 `us`（每轮耗时的中位数，单位为微秒）。读其他列见[小图对照说明](../../benchmarks/meros-equivalent-control/README.md)。

<a id="relation-updates"></a>
## 当前基准怎么选

基准是用固定输入和操作来测量开销的程序。用 `cargo xtask bench --list` 查看清单，把上面最后一条命令中的 `equivalent-control-bench` 换成下表中的用例名。

| 想知道什么 | 用例名 | 比较时看什么 |
| --- | --- | --- |
| 初次计算慢在什么地方 | [`derive-stages`](#build-and-derivation) | 同样的对象、关系、结果和谱系。分别看建图、算出待写结果和实际写入。计算加快而整批变慢时，不能据此换默认实现 |
| 改一条依赖要重算多少 | [`incremental-derive`](#repeated-derivation) | 看新增关系数和受影响的范围。只连一条边，把两条各有 48 个点的链首尾接起来，就多出 2,303 条间接关系 |
| 提前存下结果值不值 | [`incremental-derive`](#when-to-materialize) | 对照每批读取节省的时间与首次推导成本，另计更新后第一次查询、内存和保存成本。只问一对点是否相通时应单测，因为查到就能停 |
| 数据多了还能导出和恢复吗 | [`performance-matrix`](#actual-measured-results) | 比较 1 万、10 万个点的不同图形。历史实验里，10 万个点组成的多组短链能算完，但导出整份存储的快照时超出默认格式 CSR v1 的 16 MiB 上限。恢复未运行，不能按零耗时解读 |
| 改一项依赖后要把所有任务重新排序吗 | [`topology`](#dag-topology) | 对照每次重新排序与只修受影响的部分。顺序和成环时的诊断都要一致 |
| 只改一个链接，其他链接的编号能保留吗 | [`relation-updates`](../../crates/meros/benches/relation_updates.rs) | 比较整组替换、对照新旧目标列表只改不同项、已知关系编号后直接增删。逐轮核对目标、保留的编号和版本 |
| 两页都引用某页，撤回一条后要改哪些计数 | [`relation-propagation`](#relation-propagation) | 逐条修改与合并增减后再写。用完整重建核对计数，同时核对关系编号和版本 |
| 跨线程处理时，攒一批再提交能省多少 | [`runtime-cost`](runtime.md#实测的调度成本) | 用 16 个计数器比较直接写、同步等待、异步等待、最多同时发出 8 笔。核对每笔成功记录和最终值。每秒完成更多，单次等待却可能更久 |
| 从编辑到保存，用户真的少等了吗 | [`evidence-update`](../../tools/evidence-index/docs/validation.md#full-update-stages) | 在 `docs/` 和 `specs/` 的私有副本上，改正文、改链接、不做修改各跑十轮。在同样的保存保证下比较总耗时 |
| 数据量上升后，索引或缓存会变慢吗 | `scaling-bench`、`scaling-mechanisms` | 用独立结果核对查询、撤销后有无残留、恢复后的对象数。再看受影响的范围、各轮波动与内存 |
| 默认实现迁移是否改变 Store 的代价 | [`store-workload`](store-refresh.md#cost) | 比较构建、按角色查询、提交、回滚、推导、动态 Scope 首次与重复读取、CSR 导出与恢复。先核对关系编号、可达集合和快照字节 |

`cargo xtask profile performance` 运行[常用组合](verification.generated.md)。分阶段推导、重复推导和大图矩阵需单独选。旧投影的 [`dependency-strategies`](../../tools/projection-prototype/docs/dependency-strategies.md) 只用来复现当时的应用实验。怎样保存命令和日志见[验证指南](verification.md)。

### 核对四个默认实现的迁移

先运行 `cargo xtask smoke store-workload-check`，再运行 `cargo xtask bench store-workload`。[工作负载](../../benchmarks/meros-equivalent-control/examples/store_workload/workload.rs)在 64 和 512 个节点的两棵树上分别计时。查看每个阶段的九轮中位数 `median_ns`。`query` 是为全部节点收集入边的总耗时，`fixed_point` 表示不改输入再推导一次。

[第四批对照](store-refresh.md#cost)还固定了迁移前 76 份文档和 606 条链接的拓扑，使用编号载荷单独测量 Store。两个版本都推导出 5,094 条新关系，CSR v1 快照的 558,887 字节逐一相同。三种图的 13 个阶段分别测量活跃堆申请量，每个阶段相对入口的新增峰值保持一致。文档图的导出和恢复计时在复测中变化方向反转。评估完整索引更新还应计入文件扫描与持久化，见[应用测量](../../tools/evidence-index/docs/validation.md#full-update-stages)。

### 读一次关系更新的计时

`relation-updates` 假定同一来源到同一目标只有一条关系。若未改动的关系编号（ID）必须保留，整组替换就不合要求。按编号直接增删则要求调用前已经知道改哪条；若为了找编号还要另建索引，应把维护索引的代价算回去。

每个进程对 8、128、2,048 条边分别替换零条、一条、一半和全部。每组预热一次，轮换三种方法的顺序后各采集 21 个样本。计时从调用事务或辅助函数开始，到返回结果为止，包含存储（Store）内部索引维护，排除输入准备、外部查找与核对。复测时多次运行，保留每个进程的原始行和中位数范围。最短样本可能接近时钟分辨率。

<a id="dag-topology"></a>
## 确定性 DAG 的局部修复

任务按依赖方向连线，沿线不能绕回原处，这样的图叫作有向无环图（DAG）。把前置任务排在依赖它的任务之前，得到拓扑顺序。为了每次都排出同样的顺序，参照算法（Kahn）每次从已经满足前置条件的任务中选编号最小的一个。表中「完整改动行」给出被修改任务的全部前置项，「已知边」直接给出要增删的依赖。「宽扇入」指同一个任务有很多前置项。

`cargo xtask bench topology` 运行[纯 Rust 对照](../../crates/mechanisms/meros-dag/benches/topology.rs)。以旧 mcbtodo 排序算法为参考，逐轮核对顺序、位置、邻接、增删和拒绝后原状态。输入为 128、4,096 个 u128 节点，22 种形状与操作组合，每进程热身 4 轮，轮换方法顺序后记录 21 轮。下表为 2026-12-19 Linux AArch64，Rust 1.100.1，固定一个 CPU，5 个进程中位数的中位数，单位微秒。只列 4,096 节点。计时涵盖规划和安装，完整替换含释放旧图。输入准备、检查、反向复原、业务层、磁盘与结果传输均在计时外。

| 操作 | 原全量参考 | Meros 重建 | 完整改动行 | 已知边 |
| --- | ---: | ---: | ---: | ---: |
| 稀疏图顺序内加边 | 765.65 | 229.76 | 0.416 | 0.336 |
| 调整相邻 3 个位置 | 762.62 | 672.99 | 1.392 | 0.864 |
| 跨越全部位置 | 764.49 | 672.56 | 120.75 | 118.56 |
| 宽扇入撤销一个前置 | 1,209.61 | 460.35 | 18.064 | 0.320 |
| 反向扇入撤销最后一个前置 | 1,109.80 | 875.95 | 18.080 | 0.528 |
| 菱形内闭环被拒 | 1,011.92 | 760.06 | 0.672 | 0.400 |
| 整条链闭环被拒 | 658.69 | 407.21 | 276.27 | 278.51 |
| 乱序键长链中段剪断 | 1,399.82 | 1,243.53 | 907.21 | 872.89 |
| 一次清空 4,095 条扇入边 | 529.37 | 157.90 | 306.67 | 448.13 |

- 已有最小顺序满足新增约束时可直接保留。删除可能提前释放节点，必须验证它何时能成为更小的就绪项。反向扇入撤销末边从检查 4,095 个前置缩到探测 3 个位置。中段剪断乱序链改变了 2,583 个位置。`visited` 允许重复探测，`traversed` 只计修复时访问的邻接条目。树操作、分配与向量搬移仍反映在时间里。
- 远距离移动中，计算计划约 11.9 微秒，安装约 106.3 微秒。全清空且已有完整结果时可选重建。需要保留关系身份、返回精确变化时，重建排序本身没有完成差分工作。
- 独立进程按匿名 PSS 估计每张图占用。旧参考与 Meros 依次为链 1.81 和 1.50 MiB，扇入 1.19 和 0.81 MiB，扇出均约 1.25 MiB。只比较常驻拓扑结构，排除业务数据和 Store。分配器保留与页粒度影响估值。

<a id="relation-propagation"></a>
## 直接支持的变化传播

用[文档索引](../../tools/evidence-index/README.md)理解下面的计数：有两个来源页引用同一目标，就有两份直接支持。撤掉一个，目标仍有人引用；撤掉最后一个，「有人引用」才变成「无人引用」。表中把有和无之间的切换叫作「存在性翻转」。这项实验只数直接链接，不追踪间接路径。

`cargo xtask bench relation-propagation` 在相同的内存存储上[比较两种做法](../../benchmarks/meros-equivalent-control/examples/relation_propagation.rs)。参照实现按来源用 `BTreeSet` 比较新旧列表，逐边修改计数，合并存在性翻转。通用实现核对角色和来源标记，对目标排序后合并，按键计算直接支持数的净变化。两边都从完整声明开始，保留未变的边 ID。每次正向与反向操作用全图重建核对。输入生成、核对、快照与发布另计。

本机 Linux aarch64，Rust 1.100.1，release，固定单核，128 和 4,096 节点，11 种操作，各 5 个进程，每组预热 4 轮，交替先后顺序测 21 轮。表中为 4,096 节点时事务与支持更新之和，先取各进程中位数再取中位数，单位微秒。宽扇出指同一源指向大量目标。

| 操作 | 参照 | 通用 | 计数表写入次数 | 存在性翻转 |
| --- | ---: | ---: | ---: | ---: |
| 链删除一边 | 1.376 | 1.328 | 1 → 1 | 1 |
| 菱形撤掉一个支持 | 1.025 | 1.120 | 1 → 1 | 0 |
| 菱形同批撤掉两个支持 | 1.648 | 1.728 | 2 → 1 | 1 |
| 同一目标撤掉 4,095 个支持 | 1,525.246 | 1,407.998 | 4,095 → 1 | 1 |
| 宽扇出删一边 | 328.195 | 192.306 | 1 → 1 | 1 |
| 宽扇出全部清空 | 1,435.101 | 1,458.159 | 4,094 → 4,094 | 4,094 |
| 宽扇出同批清空又恢复 | 329.748 | 167.458 | 0 → 0 | 0 |
| 4,094 个目标换来源 | 3,245.488 | 2,647.338 | 8,188 → 0 | 0 |

移交来源时全部关系换了 ID，支持阶段从 521.285 降至 93.809 微秒。反过来，撤掉指向同一目标的全部支持时，写一次计数仍要归并 4,095 个输入，单看支持阶段从 7.184 升至 12.512 微秒。小批次和全清空都没有稳定优势。空变更避免写入与版本推进，仍需比较最终声明。

为了让读者补上漏收的变化，实验在内存里保留最近 8 批更新（回放窗口）。按结构体和实际向量容量计，链单删为 752 B，移交来源为 1,573,040 B，后者的图快照为 376,830 B。两者的编码和用途不同。只读每批回执头的查找成本不能代表遍历与传输。可按输出大小控制保留量，漏收的批次已过期时取当前快照。应用无需为全部关系默认保存支持计数表。

## 怎样查阅原始测量

以下保留 2026-12-17 的英文记录，`Current Meros` 指当轮改动后的实现，末尾 [Verification](#verification) 中的旧命令只记录当时的操作。复测当前代码请用[上面的任务名](#当前基准怎么选)。

查某个数字时，先看[输入规模和形状](#workload-definitions)、[计时范围与单位](#measurement-definitions)，再读[最初一次运行](#actual-measured-results)或[同机成对复测](#scale-check)。两组样本条件不同，不宜直接相除来估算加速倍数。

## Purpose

Provide an explicit, reproducible performance baseline separating:

- **scale**: 10,000 and 100,000 data objects;
- **density**: sparse vs dense base relation graphs (explicit average out-degree 1 vs 3);
- **derivation mode**: no derivation (base graph only), single-level bounded chain forest, and multi-level bounded chain forest;
- **operational dimensions**: build, derive/product count, queries with median/average latency, CSR export/recovery, per-scenario peak/resident memory, transaction commit/explicit rollback/failed-mid-transaction, cancellation boundaries, and CSR resource-budget rejection.

The benchmark artifact is [`benchmarks/meros-equivalent-control/examples/performance_matrix.rs`](../../benchmarks/meros-equivalent-control/examples/performance_matrix.rs). It uses only `std` plus the public `meros-core` API and runs in the existing independent benchmark workspace; no new crate or workspace is added.

See [repeated derivation](#repeated-derivation) for the latest closure and materialization results. The [build and derivation comparison](#build-and-derivation) covers the preceding optimization of the 60/120-node graphs and the paired 10k/100k rerun. The earlier tables retain the original matrix including query, transaction and snapshot timings. The [historical comparison](../archive/evidence/meros-equivalent-cost-comparison.md) records the original plain Rust control.

## Exact command and environment

Measured on 2026-12-17 with a release build:

```sh
cargo run --locked --release \
  --manifest-path benchmarks/meros-equivalent-control/Cargo.toml \
  --example performance_matrix > /tmp/performance_matrix.out
```

Environment: Linux `7.3.8-15-omarchy` `aarch64` (local machine), `rustc 1.100.1` / `cargo 1.100.1`, release profile. The example has no third-party dependencies.

Each scenario runs in a fresh child process: the default invocation re-executes the same binary with `--one <scenario>`, captures that child's single flat JSON line, and the parent prints the readable summary and total. This isolates `/proc/self/status` `VmHWM`/`VmRSS` per scenario. Total measured runtime for all 8 scenarios was **7901.8 ms wall** (`child_total_ms` sum 7692.0 ms).

## Workload definitions

All scenarios use one payload type key `n` (a `u32` with a 4-byte little-endian payload codec), relation roles `a` (from) and `b` (to), each `Multiplicity::ExactlyOne` targeting `Data("n")`, and store id `perf-matrix`.

- **Scale** is the number of data objects `N` inserted (10,000 or 100,000). Relation instances are additional store objects: total stored objects = `N + base_edges + derived_products`.
- **Base graph, no derivation** uses schema `e` with **no** algebraic annotation. The example still calls `derive()`, which returns 0 products.
  - **sparse**: `N` base relations `i -> (i + 1) mod N`; average out-degree **1.0**.
  - **dense**: `3N` base relations `i -> (i + d) mod N` for `d = 1, 2, 3`; average out-degree **3.0**.
- **Derivation forests** declare `AlgebraicAnnotation::Transitive { r_from: "a", r_to: "b" }` on chain schemas. Chains are disjoint, so transitive closure is bounded by the chain length and products stay linear in `N`. The density axis (`sparse`/`dense`) is applied only to the non-transitive base graphs; dense transitive closure is not run because it is not a bounded linear workload.
  - **single-level forest** (`single`): `floor(N / 3)` disjoint 2-hop chains over 3 nodes each; remaining nodes are isolated data objects. Base edges = `2 * floor(N/3)`; each chain derives exactly 1 product (start -> end), so products = `floor(N/3)` (~`N/3`). For 10k: 6,666 base edges, 3,333 products; for 100k: 66,666 base edges, 33,333 products. Forest base average out-degree (`base_edges / N`) = 0.6666 for 10k and 0.66666 for 100k.
  - **multi-level forest** (`multi`): `floor(N / 6)` disjoint 5-hop chains over 6 nodes each; remaining nodes are isolated data objects. Base edges = `5 * floor(N/6)`; each chain derives `C(6,2) - 5 = 10` products (all non-adjacent pairs in the chain), so products = `10 * floor(N/6)` (~`1.667N`). For 10k: 8,330 base edges, 16,660 products; for 100k: 83,330 base edges, 166,660 products. Forest base average out-degree = 0.8330 for 10k and 0.83330 for 100k.
  - For comparability each forest retains the original round-robin partition across up to **400 schemas** `s0..s399`. The previous planner benefited from limiting the size of each rescan. Chains stay disjoint. `relations_of` enumerates all schemas in the scenario. The [scale check](#scale-check) also measures one schema.

### Matrix (scale × density × derivation mode)

| Scale | Base sparse (no derivation) | Base dense (no derivation) | Single-level forest | Multi-level forest |
| --- | --- | --- | --- | --- |
| 10k | `10k-base-sparse`: 10,000 base edges, 10,000 relations, 0 products | `10k-base-dense`: 30,000 base edges, 30,000 relations, 0 products | `10k-single-forest`: 6,666 base edges, 9,999 relations, 3,333 products | `10k-multi-forest`: 8,330 base edges, 24,990 relations, 16,660 products |
| 100k | `100k-base-sparse`: 100,000 base edges, 100,000 relations, 0 products | `100k-base-dense`: 300,000 base edges, 300,000 relations, 0 products | `100k-single-forest`: 66,666 base edges, 99,999 relations, 33,333 products | `100k-multi-forest`: 83,330 base edges, 249,990 relations, 166,660 products |

All scales, both base densities, and all three derivation modes are covered. The full Cartesian product (including dense transitive derived graphs) is intentionally not run because dense closure is unbounded relative to this bounded-forest design; the derivation dimension is covered by the two bounded-chain forests at each scale.

## Measurement definitions

- **build_ms**: one timed build per child: create `BoundStore`, register type/schemas/algebra, insert `N` data objects, insert all base relations.
- **derive_ms / products**: one timed `store.derive()` call and its returned product count. Base graphs have no algebra declared, so `derive()` validates an empty plan and returns 0.
- **Query latency (microseconds, median/avg)**:
  - `objects_m/a`: `objects_of_type("n")` full iteration count over 7 rounds.
  - `rels_m/a`: full `relations_of` enumeration count over all scenario relation schemas, 7 rounds.
  - `involv_m/a`: 64 sampled `involving_role(schema, "a", node)` calls (base graph nodes spread over `N`, or chain-start nodes across forest chains), reporting the median/avg per call.
  - `bind_m/a`: 64 sampled `bindings_of(relation_id)` calls on deterministic base relation samples, reporting the median/avg per call.
- **CSR export/recovery**: `BoundStore::export` + `BoundStore::recover` with the registered payload codec, 3 rounds where export succeeds; recovery verifies revision and relation count. Median/avg milliseconds, export bytes, and error status are recorded.
- **Memory**: `VmHWM` and `VmRSS` in kB read from `/proc/self/status` after build/derive/query/export-recovery/transactions/cancellation and **before** the 16 MiB+ budget probe. `VmHWM` includes transient peaks such as CSR export's cloned codec state and the simultaneous recovered store.
- **Transaction costs (microseconds, median over 15 rounds)**:
  - `commit`: begin, remove the current base relation, insert a replacement with the same schema/bindings, commit (revision +1 per round).
  - `rollback`: begin, remove current relation, insert a ghost node + ghost relation, explicit `tx.rollback()`, drop handle; revision unchanged.
  - `failed`: begin, remove current relation, insert ghost node + ghost relation, attempt a relation binding a missing `ObjectId::from_raw(1_000_000_000)` (fails/aborts), then failed `commit()` rolls back; revision unchanged.
- **Cancellation boundaries (microseconds, median over 15 rounds)**:
  - `iter_drop`: create `relations_of` iterator for the first schema, consume one item, drop the iterator.
  - `tx_drop`: begin, insert 8 ghost nodes + 8 ghost relations, drop the transaction without commit (implicit `Drop` rollback); revision unchanged and ghost objects absent.
- **Resource budget (microseconds, after memory capture)**: call public `BoundStore::recover` and match `CodecError::ResourceLimit` for (a) a `16 MiB + 1` byte stream (`kind = "stream"`) and (b) a small crafted CSR header whose `type_count = u32::MAX` (`kind = "type_keys"`).

## Actual measured results

These tables preserve the original single run before the planner and write-path changes. See [Build and derivation](#build-and-derivation) for current measurements.

### Workload, build, derivation

| scenario | nodes | base_edges | relations | products | build_ms | derive_ms | total_ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10k-base-sparse | 10000 | 10000 | 10000 | 0 | 5.835 | 0.001 | 39.9 |
| 10k-base-dense | 10000 | 30000 | 30000 | 0 | 13.296 | 0.002 | 103.2 |
| 100k-base-sparse | 100000 | 100000 | 100000 | 0 | 52.939 | 0.002 | 453.5 |
| 100k-base-dense | 100000 | 300000 | 300000 | 0 | 131.824 | 0.001 | 1027.1 |
| 10k-single-forest | 10000 | 6666 | 9999 | 3333 | 5.666 | 10.556 | 58.9 |
| 10k-multi-forest | 10000 | 8330 | 24990 | 16660 | 6.142 | 57.293 | 174.5 |
| 100k-single-forest | 100000 | 66666 | 99999 | 33333 | 43.921 | 744.657 | 1344.6 |
| 100k-multi-forest | 100000 | 83330 | 249990 | 166660 | 53.153 | 4356.971 | 4490.3 |

### Query latency (microseconds; median `_m`, average `_a`)

| scenario | objects_m | objects_a | rels_m | rels_a | involv_m | involv_a | bind_m | bind_a |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10k-base-sparse | 37.057 | 46.186 | 7.680 | 11.118 | 0.400 | 0.391 | 0.081 | 0.089 |
| 10k-base-dense | 81.617 | 165.746 | 35.041 | 67.413 | 0.912 | 1.205 | 0.176 | 0.291 |
| 100k-base-sparse | 842.908 | 1068.867 | 153.986 | 406.952 | 1.168 | 1.127 | 0.384 | 0.348 |
| 100k-base-dense | 1428.692 | 1910.524 | 378.901 | 902.373 | 1.328 | 1.308 | 0.496 | 0.482 |
| 10k-single-forest | 31.632 | 48.044 | 32.913 | 38.197 | 0.320 | 0.333 | 0.080 | 0.085 |
| 10k-multi-forest | 70.369 | 105.005 | 46.065 | 72.732 | 0.592 | 0.614 | 0.096 | 0.116 |
| 100k-single-forest | 605.192 | 897.171 | 167.267 | 470.251 | 1.232 | 1.241 | 0.432 | 0.459 |
| 100k-multi-forest | 1693.927 | 2277.965 | 487.831 | 1143.849 | 1.424 | 1.458 | 0.560 | 0.575 |

### CSR export/recovery and per-scenario memory

Memory values are kB from `/proc/self/status`, sampled before the budget probe.

| scenario | export_m ms | export_a ms | export bytes | export status | recover_m ms | recover_a ms | recover status | vm_hwm_kb | vm_rss_kb |
| --- | ---: | ---: | ---: | --- | ---: | ---: | --- | ---: | ---: |
| 10k-base-sparse | 2.309 | 2.174 | 720098 | ok | 6.844 | 6.898 | ok | 25048 | 20952 |
| 10k-base-dense | 5.305 | 5.405 | 1620098 | ok | 18.124 | 18.177 | ok | 38964 | 32820 |
| 100k-base-sparse | 22.712 | 22.695 | 7200098 | ok | 83.399 | 83.694 | ok | 214424 | 175576 |
| 100k-base-dense | 45.322 | 46.644 | 16200098 | ok | 182.186 | 187.858 | ok | 354216 | 294888 |
| 10k-single-forest | 2.329 | 2.416 | 922387 | ok | 9.238 | 9.198 | ok | 27512 | 23480 |
| 10k-multi-forest | 6.053 | 6.162 | 2263554 | ok | 24.341 | 24.686 | ok | 46124 | 46124 |
| 100k-single-forest | 27.523 | 27.019 | 9057637 | ok | 127.208 | 121.663 | ok | 239036 | 202236 |
| 100k-multi-forest | 55.354 | 55.354 | 0 | ResourceLimit:stream | 0.000 | 0.000 | not-run | 330176 | 245628 |

### Transactions, cancellation boundaries, resource budget (microseconds, median)

| scenario | commit | explicit rollback | failed mid-tx | iter drop | tx drop rollback | budget stream | budget count |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10k-base-sparse | 0.528 | 0.992 | 1.072 | 0.032 | 5.344 | 0.464 | 0.496 |
| 10k-base-dense | 0.576 | 1.088 | 1.200 | 0.032 | 5.776 | 0.576 | 0.528 |
| 100k-base-sparse | 0.560 | 1.088 | 1.184 | 0.032 | 5.728 | 0.512 | 0.448 |
| 100k-base-dense | 0.608 | 1.136 | 1.248 | 0.032 | 6.224 | 0.177 | 0.480 |
| 10k-single-forest | 0.512 | 0.976 | 1.072 | 0.032 | 5.488 | 0.064 | 0.368 |
| 10k-multi-forest | 0.640 | 1.152 | 1.216 | 0.032 | 5.920 | 0.544 | 0.400 |
| 100k-single-forest | 0.608 | 1.184 | 1.280 | 0.032 | 6.336 | 0.416 | 0.336 |
| 100k-multi-forest | 0.752 | 1.376 | 1.488 | 0.032 | 6.720 | 0.768 | 0.496 |

Total: 8 scenarios, wall 7901.8 ms, child `total_ms` sum 7692.0 ms, max `VmHWM` 354216 kB, max `VmRSS` 294888 kB.

## Notes on cancellation boundaries and resource budgets

**No in-flight cancellation token exists** in the public `meros-core` APIs exercised here. Operations are synchronous and structured around safe boundaries:

- Query iterators are lazy index iterators; dropping one after reading a prefix stops client-side iteration (measured `iter_drop`), but there is no server-side in-flight query to cancel.
- Transactions are cancellation-safe at rollback boundaries: explicit `rollback()`, closure error/abort, or dropping the handle without commit replays the incremental undo log completely and restores the prior revision (measured explicit rollback, failed-mid-transaction, and implicit `Drop` rollback after 8 node+relation pairs). There is no mid-transaction preemption token.
- Derivation computes a read-only `DerivationPlan` and applies it atomically in one transaction. Neither phase offers a cancellation hook. The original 4,356.971 ms at 100k multi-level measured the full `derive()` call including application.
- CSR export/recovery are synchronous one-shot operations. Resource budgets are enforced by returning `CodecError::ResourceLimit` rather than by cooperative cancellation. Recovering a `16 MiB + 1` byte stream returned `ResourceLimit { kind: "stream" }` in sub-microsecond time; recovering a small malformed header with `type_count = u32::MAX` returned `ResourceLimit { kind: "type_keys" }` in sub-microsecond time (timings above; both checked against `CodecError` via public `BoundStore::recover`).
- The `100k-multi-forest` state itself exceeds the CSR v1 16 MiB stream budget during export: export is rejected with `ResourceLimit:stream` after 55.354 ms and no bytes are returned, so recovery is not run. This is a real resource-budget consequence of the 16 MiB stream cap on a large derived state (249,990 relations + 166,660 lineages), not a crash or malformed input.

## Build and derivation

On 2026-12-17 the [equivalent control](../../benchmarks/meros-equivalent-control/README.md#reading-the-build-and-derivation-timings) reproduced the [historical slowdown](../archive/evidence/meros-equivalent-cost-comparison.md). **The old planner spent most of its time proving the absence of relations it had already indexed.** With 120 nodes, planning took 59.91 ms out of 61.08 ms in the staged run. Object insertion took 0.011 ms.

### Ordinary build plus derive

Times in milliseconds include registration, all base data and the normal `derive()` call. The baseline was the local working tree before the planner changes, including the earlier codec and relation read changes. The plain algorithm stayed fixed. The speedup column divides old Meros by current Meros.

| Nodes / base edges | Products | Old Meros | Current Meros | Plain Rust | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: |
| 60 / 120 | 780 | 11.512 | 0.405 | 0.988 | 28.4× |
| 120 / 240 | 2,160 | 63.297 | 1.212 | 2.894 | 52.2× |

Release builds on the Linux aarch64 host above ran on logical CPU 19, alternating version order across seven processes per version. The table uses the median of seven process medians, five samples per process. Current Meros process medians ranged from 0.379 to 0.424 ms and from 1.126 to 1.386 ms. The plain column comes from the current binary. The original binary measured 0.966 and 2.966 ms for plain. Both implementations passed 44,490 checks each across the two graphs.

As a separate correctness check, the pre-change and final engines also exported byte-identical CSR v1 snapshots for 128 deterministic graphs of 2–10 nodes. Inputs varied in density and included self-links, reversed binding order and duplicate edges. A second derivation produced zero new relations and left the bytes unchanged.

### Stage measurements

Run `cargo xtask bench derive-stages` for phase medians in nanoseconds. This table converts to **microseconds** and uses seven process medians of 11 alternating samples. Timings include the public adapters. Each column has its own median. Wall time excludes graph generation, independent correctness checks and final store destruction.

| Nodes | Backend | Objects | Base relations | Plan | Apply | Commit | Drop plan | Wall |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 60 | Old Meros | 5.26 | 37.91 | 10948.20 | 305.78 | 1.23 | 38.27 | 11333.04 |
| 60 | Current Meros | 5.25 | 29.89 | 127.47 | 233.56 | 1.23 | 10.02 | 409.32 |
| 60 | Plain | 3.70 | 67.76 | 461.37 | 451.16 | — | — | 979.79 |
| 120 | Old Meros | 10.61 | 75.97 | 59913.65 | 953.80 | 3.52 | 107.92 | 61082.55 |
| 120 | Current Meros | 10.18 | 62.27 | 424.36 | 657.90 | 3.31 | 27.89 | 1189.55 |
| 120 | Plain | 7.66 | 147.15 | 1465.41 | 1299.76 | — | — | 2919.08 |

Opening the current Meros store, registering the type, registering the schema and declaring the annotation took 0.32, 0.19, 0.40 and 0.13 µs respectively at 120 nodes. Object construction still costs more than plain for that batch. It includes a type lookup and heterogeneous payload storage. The measured gap of about 2.5 µs gives little reason to redesign object identity or payload representation. Base relation insertion includes the Meros adapter's ID conversions. Meros applies products with undo and lineage in a transaction. Plain includes its revision update in direct application.

### Why the gap changed

1. **Repeated equivalence checks.** For each new product the old planner listed and sorted the entire schema again, copied every binding and grouped both sides by role into ordered maps and sets. With E input relations and P new products, each of these graphs incurred E × (P + 1) binding reads. Untimed counters measured 781 listings and 93,720 reads at 60 nodes, then 2,161 listings and 518,640 reads at 120. Both now make one listing, with 120 and 240 reads respectively. Plain originally narrowed its equivalent candidates through an index.
2. **A single content key.** The declared transitive rule has two distinct roles. Only exactly one binding per role participates. The ordered endpoint pair completely identifies eligible content within the schema. The adjacency map records both existing and planned pairs and selects the first trigger by ascending input ID, FIFO expansion and ordered destinations. Other shapes cannot equal a product. Duplicates retain separate store identities. This removes repeated reads and a second facts set. Expansion still visits combinations of reachable pairs.
3. **Allocation and writes.** Products now share the schema name and carry two endpoints and two inputs inline. The store compares participation IDs first, shares declared names and checks binary duplicates with one comparison. Validation, transaction undo, revision semantics and lineage still run. Planning errors propagate. Plan-local trigger references are checked before application.

A separate series of seven processes per version isolated each change on the 120-node graph. Values are cumulative staged medians in ms. The last row predates the final transaction abort check. The tables above include that check.

| Change | Plan | Apply | Wall |
| --- | ---: | ---: | ---: |
| Original planner | 60.205 | 0.927 | 61.478 |
| Remove only the per-product scan | 1.060 | 0.861 | 2.128 |
| Use adjacency for membership and emit directly | 0.477 | 0.876 | 1.555 |
| Inline endpoints and triggers | 0.413 | 0.840 | 1.383 |
| Order participation by instance ID | 0.427 | 0.742 | 1.302 |
| Check binary duplicates directly | 0.417 | 0.713 | 1.261 |
| Share declared names | 0.406 | 0.642 | 1.155 |
| Validate plan references up front | 0.413 | 0.649 | 1.163 |

In a temporary release build after inlining, 31 samples put reading and indexing inputs at 23 µs and expanding the closure at 400 µs. For 2,160 derived writes the secondary indexes took 475 µs, validation 238 µs, ID and record construction 113 µs and object-map insertion 97 µs. These probes time each relation, exclude lineage and have visible overhead (53 µs for adjacent timer reads across the batch). Use them to rank costs. Only the batch timings above measure the speedups.

A separate temporary system allocator wrapper counted allocation, zeroed allocation and reallocation requests in one release sample per graph. The 120-node planning phase fell from **4,688,990 requests to 1,199**. Cumulative requested bytes fell from 731,800,198 to 1,076,774. These totals include short-lived allocations. See the process high-water marks below for peak memory. Requests during base insertion fell from 1,660 to 700 and during product application from 16,863 to 6,131. Both object batches made 261 requests at 120 nodes. No allocation probes are active in the timing binaries.

As a sensitivity check a temporary plain variant also skipped its indexed `find_equivalent` inside `compute_transitive_plans` after the facts check. It passed the same workload and took 0.776 and 2.363 ms in the ordinary benchmark. Plain still uses different indexes, product storage and transaction machinery. These comparisons measure specific implementations on two synthetic graphs. For a file-backed consumer, see the separate measurements of [evidence-index updates](../../tools/evidence-index/docs/validation.md#full-update-stages).

### Scale check

The original eight scenarios ran in three alternating old/new pairs on CPU 19 using the same 400-schema partition. The table reports medians in ms for the ordinary matrix call. Each row preserved the product count. Base-only scenarios produced zero products. Their empty derive calls were below 0.15 ms in all runs.

| Scenario | Products | Build before | Build after | Derive before | Derive after |
| --- | ---: | ---: | ---: | ---: | ---: |
| 10k-base-sparse | 0 | 7.918 | 7.716 | 0.004 | 0.074 |
| 10k-base-dense | 0 | 17.522 | 13.505 | 0.003 | 0.006 |
| 100k-base-sparse | 0 | 105.573 | 91.675 | 0.002 | 0.012 |
| 100k-base-dense | 0 | 226.650 | 180.146 | 0.004 | 0.009 |
| 10k-single-forest | 3,333 | 6.910 | 5.497 | 13.140 | 3.902 |
| 10k-multi-forest | 16,660 | 5.563 | 5.397 | 64.280 | 16.257 |
| 100k-single-forest | 33,333 | 85.963 | 81.362 | 851.274 | 86.819 |
| 100k-multi-forest | 166,660 | 101.089 | 96.672 | 4858.731 | 237.908 |

The 100k multi-level forest still exceeds the 16 MiB CSR stream limit. Export returned `ResourceLimit:stream` and recovery was skipped. Its median process high-water mark was 294,252 KiB before and 270,820 KiB after. This covers the whole scenario. The 100k dense base snapshot still fits at 16,200,098 bytes.

In a separate sensitivity run, changing only `SCHEMA_PARTITION` from 400 to 1 in the example and alternating five pairs of `--one 100k-multi-forest` calls produced the same 166,660 products. Current derivation medians were 111.4 ms with 400 schemas and 106.4 ms with one. Absolute times varied substantially across sessions. Compare paired runs within the same series. Schema splitting is no longer needed to bound the removed rescan. Short disconnected chains still bound the output. A long chain or large cycle can generate a quadratic number of products and a much larger number of joins.

## Repeated derivation

Run `cargo xtask bench incremental-derive` from the repository root. The
[example](../../benchmarks/meros-equivalent-control/examples/incremental.rs)
uses the public Core API. The [measurement guide](../../benchmarks/meros-equivalent-control/README.md#reading-the-incremental-timings)
defines each field. Measured 2026-12-17 on Linux aarch64, CPU 19, rustc 1.100.1,
release. Five alternating process groups, each reporting five-sample medians.
The tables take the median across processes. Each run checked identical product
counts. Warmup also checked every reachable pair against Warshall and every
session product, in order, against the full planner including both triggers.

The baseline was the working tree after the [build optimization](#build-and-derivation),
including its uncommitted changes. The same two-mode harness measured ordinary
full passes before and after. A separate four-mode run added the session,
locality and CSR measurements. Input edits, graph setup and checks are outside
the derivation wall times. All times below are **microseconds** unless indicated.

### Full passes and single insertions

Each graph has 96 node slots plus a spare endpoint. The chain has 95 edges,
the ring adds a return edge, the star points outwards, the diamonds share
endpoints, and the duplicate chain repeats the 95 instances four times.
The forest has 16 chains of six. The bridge joins two chains of 48. The
closed DAG contains every ascending pair. Each insertion extends a terminal
vertex to the spare endpoint, except the bridge. Each starts from the
materialized graph after an unrelated write and one equivalent edge.

| Graph | First products | First before → after | Repeat before → after | New products | Insert then full before → after | Session plan | Session derive |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Chain | 4,465 | 2,359 → 1,659 | 1,842 → 480 | 95 | 1,901 → 509 | 170 | 206 |
| Star | 0 | 5.01 → 3.03 | 4.66 → 2.86 | 1 | 5.10 → 3.42 | 0.35 | 0.66 |
| Diamonds | 4,216 | 2,205 → 1,592 | 1,690 → 456 | 93 | 1,742 → 476 | 163 | 198 |
| Ring | 9,120 | 9,654 → 3,517 | 9,665 → 1,015 | 95 | 9,641 → 1,026 | 178 | 213 |
| Forest | 160 | 56.5 → 60.0 | 16.9 → 15.6 | 5 | 17.7 → 17.2 | 1.54 | 2.96 |
| Bridge | 2,162 | 916 → 800 | 554 → 221 | 2,303 | 1,828 → 994 | 164 | 806 |
| Duplicates | 4,465 | 2,331 → 1,671 | 1,877 → 497 | 95 | 1,924 → 526 | 188 | 221 |
| Closed DAG | 0 | 1,837 → 428 | 1,821 → 436 | 95 | 1,850 → 468 | 368 | 400 |

A full pass still reads every instance. In the closed ring the previous
algorithm examined 96 × 95 × 96 = 875,520 possible compositions and wrote
zero products. The [planner](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/implementations/meros-derivation-transitive/src/lib.rs)
now borrows binding names and subtracts known targets one 64-bit block at a
time. For these contiguous IDs there are two blocks per row, or 18,240 block
comparisons. Only missing targets require trigger lookup. Empty blocks occupy
no space. IDs spread far apart reduce the gain. The short forest's first pass
regressed about 6% in this series. Three more paired runs of the 400-schema
multi-level forest gave 17.85 → 17.91 ms at 10k nodes and 241.06 → 238.24 ms
at 100k. The 166,660 products still exceed the CSR stream budget.

### Scope of reuse

Ordinary store, snapshot planning and open-transaction paths recompute from
current facts as specified by [P1-3](../../specs/provenance-and-derivation.md).
The opt-in [TransitiveSession](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/implementations/meros-derivation-transitive/src/session.rs)
holds an exclusive borrow. Its first call plans in full. A successful closure
makes the next unchanged call constant work. Unannotated edits leave it closed.
Two or more eligible edits before deriving fall back to a full plan. The
session has no persistent index, automatic execution or restoration state.
Input edits commit separately. Use a normal transaction to roll inputs and
products back together.

For an insertion `a → b` into a closed graph, the candidate set is
`({a} ∪ predecessors(a)) × ({b} ∪ successors(b))` minus known pairs.
Only sources missing a path to b need work. Old left edges can initially
produce only a new edge to b. Merge those sources' iterators by instance ID,
publish each new right trigger immediately, and stop each row at its first
witness. Then visit b's successors in target order, starting with the new
edge and continuing with those planned in the first phase. The old relation
is closed, so those successors already cover all continuations. A direct
cross product alone could select different lineage. Ordered witness search,
duplicates, incident edges and shared successors can still cost more than
the output size. The closed DAG and the chain produce identical counts but
have very different first-witness positions.

For a deletion only the removed pair can be missing. Search the surviving
two-hop witnesses and retain the earliest left instance. A removed endpoint
precludes a witness. Previously recorded products and their lineage remain
facts. Applications that need current reachability after deletion must use
surviving direct edges or rebuild the projection.

| Ring step | Full derive | Session derive | New products |
| --- | ---: | ---: | ---: |
| Repeat | 1,015 | <1 | 0 |
| Unannotated edit | 995 | <1 | 0 |
| Duplicate | 980 | 13.0 | 0 |
| Delete input | 1,005 | 20.9 | 1 |
| Delete product | 995 | 17.4 | 1 |

Individual no-op samples approach timer overhead. For the bridge, a single
0.32 µs session edit joins two components. The 48 × 48 pairs include the
new edge itself, leaving 2,303 new facts. The independent full split recorded
359 µs planning, 604 µs application including lineage and undo, and 3.3 µs
commit. Session planning falls to 164 µs. Each new fact still needs a write.

Inside one open transaction, the chain workload's final return edge generates
4,657 products after the preceding edits. The first derive fell from 6,880 to
2,217 µs and the second from 8,025 to 1,029 µs. Explicit rollback took 1,331 µs
after the change. Both derives observe uncommitted writes at the same revision.

### Fixed change with growing unrelated state

One schema, six-node chains, a different chain extended on every trial. The
two planners alternate order on each edited view and must produce identical
plans. All edits produce five products. The table excludes application.

| Initial closed pairs | Full plan | Session plan |
| ---: | ---: | ---: |
| 240 | 27.6 | 2.14 |
| 2,400 | 291 | 2.37 |
| 24,000 | 3,563 | 2.93 |
| 240,000 | 47,759 | 6.43 |

The session avoids enumerating unrelated components. Index depth and cache
locality still vary. The largest case ranged from 4.0 to 13.2 µs across
processes for the session plan.

### When to materialize

The [Vault dependency study](../../tools/projection-prototype/docs/dependency-strategies.md)
compares on-demand reads, hot rows, full materialization and incremental
maintenance on mutable DAGs. For the historical prototype, run `cargo xtask bench dependency-strategies`.
These application views can retract results after deletions. The Core
measurements below use explicit derived relation objects with lineage.

Each batch asks for the complete reachable target set from eight evenly
spaced sources. Both algorithms allocate and deduplicate the result. The
base query uses BFS over indexed outgoing links. The closed query does one
indexed lookup per source. CSR v1 bytes include the same nodes, relation
objects, duplicates and any recorded lineage. Encoding is untimed.

| Graph | Reads before → closed | Batch BFS → closed (µs) | CSR bytes before → closed | Approximate batches to recover first derive |
| --- | ---: | ---: | ---: | ---: |
| Chain | 383 → 383 | 17.20 → 13.06 | 8,376 → 468,271 | 401 |
| Star | 95 → 95 | 4.88 → 2.40 | 8,376 → 8,376 | Already one hop |
| Diamonds | 487 → 366 | 20.67 → 12.59 | 9,884 → 444,132 | 198 |
| Ring | 768 → 768 | 34.59 → 33.14 | 8,428 → 947,788 | Unstable |
| Forest | 23 → 23 | 1.54 → 0.80 | 7,596 → 24,076 | 82 |
| Bridge before joining | 191 → 191 | 8.86 → 5.57 | 8,324 → 231,010 | 243 |
| Duplicates | 1,532 → 404 | 62.00 → 13.90 | 23,196 → 483,091 | 35 |
| Closed DAG | 13,221 → 383 | 675.37 → 12.70 | 240,556 → 240,556 | Already closed |

Estimates divide first derive time by the difference of unrounded batch
medians and round up. The ring's query saving changed sign across processes.
These are optimistic estimates for this read mix. Include maintenance, extra
snapshot I/O and memory in a real decision. A single-target existence check
can stop early and needs its own comparison.

- Store explicit links for [evidence-index](../../tools/evidence-index/src/model.rs).
  A link to a document that links elsewhere does not establish a direct citation.
- Start with on-demand traversal for large cycles, frequently deleted edges and
  cold sources. For skewed reads, compare an application cache of hot source
  sets with full closure. Cache invalidation belongs to the projection.
- Consider materialization for stable bounded components with repeated broad
  reads, or when a derived fact needs identity and lineage. For duplicate-heavy
  graphs also measure deduplicating the query adjacency. Preserve distinct
  input identities when the application needs them.
- A graph already guaranteed closed can use direct lookup. A known star needs
  only its direct edges. Both avoid repeated verification if the application
  itself guarantees the shape.

## Interpretation and caveats

- The original matrix records one run. The paired rerun reports medians on the same host. Scheduling, CPU frequency and cache state affect both series, especially sub-microsecond operations. These synthetic workloads cannot predict other hardware or graph shapes.
- Bounded forests keep transitive products linear in the node count. The dense base graphs have no annotation. Larger connected components may have very different costs.
- **Memory attribution**: `VmHWM` is process high-water memory across build/derive/query/export+recovery/transaction/cancellation and includes transient second-store copies during recovery and cloned codec state during export. Values were captured before the intentional `16 MiB + 1` budget-probe allocation. Fresh child processes prevent cross-scenario memory carryover.
- **CSR budget limit**: CSR v1 is a deterministic snapshot format with an explicit 16 MiB stream budget (`MAX_STREAM_BYTES = 16 * 1024 * 1024`); it is not a WAL or durable store. The 100k dense base export measures 16,200,098 bytes and succeeds just under the cap; the 100k multi-level derived state exceeds the cap and is rejected as expected. Consumers needing larger derived snapshots must shrink state or change the codec/budget through a separate semantic decision, not treat CSR as unbounded persistence.
- **Separate comparison**: the existing `meros-equivalent-control` default binary remains the plain-Rust-vs-`meros-core` equivalent-cost control at small scale; this matrix adds a `meros-core`-only scale/density/derivation operational baseline and does not alter that comparison.

## Verification

- `cargo xtask run derive-stages performance-matrix` passed both control sizes and eight matrix scenarios.
- `cargo xtask benchmark` passed all three performance tasks.

- `cargo fmt --manifest-path benchmarks/meros-equivalent-control/Cargo.toml`
- `cargo clippy --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml --all-targets -- -D warnings` — pass
- `cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml` — 7 passed, 0 failed
- Original matrix run with the command above — 8 scenarios, 7,901.8 ms wall
