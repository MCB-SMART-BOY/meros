# meros-equivalent-control

同样的图和操作交给普通 Rust 实现与仓库内的 `meros-core`，先核对结果，再测量成本。这里可以分别回答三个问题。构建成本花在哪里？只改变一条关系要重算多少？保留推导结果会增加多少存储？

这是[独立的研究工作区](Cargo.toml)，使用本地 Core 的公开接口。对照组也实现身份分配、引用校验、事务回滚、持久化、推导和谱系。测量结果取决于图形状、操作序列和实现方式。

<a id="commands"></a>
## 选择一组实验

在 **Meros 仓库根目录**用最新 stable Rust 运行。先跑等价性测试和小图对照，两边通过后再拆分成本。

```sh
cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml
cargo xtask bench equivalent-control-bench
cargo xtask bench derive-stages
cargo xtask bench incremental-derive
cargo xtask bench relation-propagation
```

| 命令 | 回答的问题 | 首先核对 |
| --- | --- | --- |
| `equivalent-control-bench` | 两侧完成同一工作负载的成本各是多少？ | 两个规模的 `PASS`、相同断言数和最后的 `equivalent_control: all checks passed` |
| `derive-stages` | 构建、规划、写入和提交分别耗时多少？ | 图规模、输入边数和 `products` |
| `incremental-derive` | 一条编辑能否只影响局部？ | 图形状 `shape`、编辑步骤 `step`、新增结果数 `products` |
| `relation-propagation` | 按源更新时哪些身份能保留，哪些支持数必须改？ | `removed`、`added`、`count_writes`、`flips` 和窗口大小 `window_bytes` |
| `cargo xtask bench performance-matrix` | 10k 和 100k 规模下，密度和推导如何影响内存与导出？ | 图规模、是否推导、是否超出编码预算 |

第一组对照在 60 节点 / 120 条边和 120 节点 / 240 条边上运行。`build+derive` 进行五次完整构建，另测提交、回滚和保存恢复。`us` 一列给出每轮耗时的中位数，`ns/op` 用总耗时除以轮数计算均值。两者的统计量不同。两边导出数据的字节数也可以不同。

若从仓库外层脚本复用普通对照命令，底层入口为 `cargo run --locked --release --manifest-path benchmarks/meros-equivalent-control/Cargo.toml`。项目性能组合任务为 `cargo xtask profile performance`，实验清单见 [tasks.toml](../../xtask/tasks.toml)。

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
