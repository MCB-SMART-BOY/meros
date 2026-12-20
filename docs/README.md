# Meros 文档

从一个问题选入口。前三行是现有能力。要看两条研究路线如何配合，先读[架构总览](engineering/architecture.md#overview)。

| 想做什么 | 从哪里开始 | 可以核对什么 |
| --- | --- | --- |
| 在一个程序里查记录 | [入门](guides/getting-started.md) → [关系建模](guides/relation-modeling.md) | 同一次引用能从两端查到，评审还能引用它 |
| 让另一个程序接手结果 | [Compose 实践](guides/compose.md) → [交付边界](guides/operating-boundaries.md#handoff) | 真实索引的标准输出，文件已变时为何还能读到旧名单 |
| 在导出后再决定查哪一页 | [索引导出与离线读取](../tools/evidence-index/README.md#handoff) → [参考库](../tools/meros-proto/README.md) → [首批重构验收](engineering/reference-handoff.md) | 收到的是哪一代的文档与链接，离线读者能否还原断链来源 |
| 检查 73 项计划是否都跑到了 | [测试证据工具](../tools/meros-evidence/README.md) → [第二批验收](engineering/evidence-verification.md) → [注册表代价](engineering/evidence-verification.md#cost) | 如何定位漏跑、显式忽略或用错工作树，怎样复核七包移植 |
| 规范或实现变了，要补跑哪些测试 | [采集与离线复核](../tools/meros-audit/README.md) → [73 项的缺口](engineering/obligation-audit.md#live) → [扩到 76 项](engineering/store-refresh.md#plans) → [独立查询与精确补跑](engineering/facade-store.md#refresh) | 哪些旧结果仍可用，为什么 76 项全过仍会漏掉入边 |
| 替换查询引擎或新增调用方 | [核对读取入口](engineering/budgets-routes.md#routes) → [13 组补跑对照](engineering/budgets-routes.md#refresh) | 答案一样时如何发现绕行，哪些查询和会话测试要补跑 |
| 调用方或依赖漏登记 | [实际调度表与覆盖记录](engineering/admission-coverage.md#discovery) → [14 组对照](engineering/admission-coverage.md#refresh) | 何时扩大补跑，哪些情况即使答案全对仍需复核 |
| 怎么组合不同时间的覆盖记录 | [两版、三种输入和两批执行](engineering/allocation-history.md#history) → [离线重放](../tools/meros-audit/README.md#history) | 实际漏掉哪些失败，额外跑了几项，采集覆盖本身花了多久 |
| 旧的命中能否预测新输入 | [未采集的五种输入](engineering/reservations-reuse.md#holdout) → [多轮实测](engineering/reservations-reuse.md#cost) → [保存和复算](../tools/meros-audit/README.md#reuse) | 区分补跑本身的节省和收集覆盖带来的增益 |
| 测试源码不变，如何识别新增调用 | [连续 16 次版本转换](engineering/rollback-evolution.md#versions) → [累计净收益](engineering/rollback-evolution.md#cost) → [离线复算](../tools/meros-audit/README.md#evolution) | 分开统计漏掉的变化和缓存中的错误答案 |
| 程序未改，改变输入能否沿用结果 | [调用方和有序输入](engineering/unknown-runtime.md#runtime) → [三种读法的成本](engineering/unknown-runtime.md#cost) → [离线复算](../tools/meros-audit/README.md#runtime) | 比较原始关系与入口，另计材料复核成本 |
| 在固件中校验交付图 | [图包和主机库的边界](engineering/reservations-reuse.md#graph) → [meros-graph 0.1.0](https://crates.io/crates/meros-graph/0.1.0) → [使用示例](../tools/meros-proto/graph/README.md) | 何处需要分配器、序列化或主机 I/O |
| 一个依赖升级后要复核哪些包 | [仓库外 Cargo 应用](engineering/rollback-evolution.md#consumer) → [主机交付验证](../tools/meros-proto/README.md#impact) | 保留同端点的多种依赖，区分选取范围和实际构建 |
| 两个版本有哪些依赖改了去向 | [快照对照](engineering/unknown-runtime.md#diff) → [跨版命令](../tools/meros-proto/README.md#diff) | 分清版本配对、实例变化、平台范围与歧义 |
| 评估裸机编译和内存代价 | [应用入口和固件](engineering/facade-store.md#portable) → [Store 实测](engineering/store-refresh.md#cost) → [编解码注册表](engineering/obligation-audit.md#registry) → [类型注册表](engineering/evidence-verification.md#cost) | 哪些入口需要标准库，模拟器里跑了什么，建图、推导和快照各付出多少代价 |
| 有限堆上能否持续提交和回滚 | [持续读写](engineering/budgets-routes.md#heap) → [写前预留](engineering/admission-coverage.md#heap) → [定点故障](engineering/allocation-history.md#recovery) → [按生命周期预留与恢复](engineering/reservations-reuse.md#heap) | 核对拒绝、回滚和下一次提交，定位仍会终止的申请 |
| 回滚时又遇到分配失败怎么办 | [不同插删历史](engineering/rollback-evolution.md#history) → [回滚期间的再次申请](engineering/rollback-evolution.md#recovery) → [固件复现](../tools/meros-virt/README.md#joint) | 区分备用区接管、返回错误和终止 |
| 没有历史标签时如何预留 | [保留组](engineering/unknown-runtime.md#history) → [持续拒绝](engineering/unknown-runtime.md#recovery) → [指令开销](engineering/unknown-runtime.md#resources) | 同时看写前误拒和放行后失败 |
| 替换库内实现 | [工程架构](engineering/architecture.md) → [组合矩阵](architecture/compatibility.md) → [规范](../specs/README.md) | 什么必须相同，哪些行为留给应用 |
| 在不同环境复用关系计算 | [libmeros 提案](proposals/libmeros.md) → [可移植性实验](engineering/portable-computation.md#portability) → [不同数据源的对照](engineering/portable-computation.md#views) | 哪些操作需要分配内存，哪些只需读到关系，何时需要完整存储 |
| 研究陌生程序如何组合 | [Unix 与 Meros](philosophy.md#unix) → [Meros Proto 提案](proposals/meros-proto.md) → [真实工具对照](engineering/read-only-composition.md) | 如何判断可以直连、需要映射还是应该拒绝 |
| 判断一次导出能保留哪些计算 | [从同一个 Store 复算](engineering/joint-trial.md#replay) → [两个库的反例](engineering/joint-trial.md#coverage) → [保留条件](proposals/meros-proto.md#preservation) | 为什么筛选结果逐字段一致，仍可能漏掉从未被评审的引用 |
| 查应运行却缺结果的测试 | [从一条规范追到一次断言](engineering/read-only-composition.md) → [复现一个缺口](engineering/test-result-gaps.md#replay) → [核对构建来源](engineering/test-result-gaps.md#roots) | 同样的 72 条通过记录，什么时候能报缺一项，什么时候只能说未知 |
| 查重试后哪些结果仍有效 | [重放迟到的失败](engineering/batch-replay.md#try) → [核对六批测试](engineering/batch-replay.md#validity) → [判断依据](proposals/meros-proto.md#retry) | 怎样分别判断一次尝试、当前计划和历史记录是否完整 |
| 核对离线时漏了哪些计划变更 | [检查最后一条通知](engineering/plan-replay.md#try) → [重建与补取](engineering/plan-replay.md#window) → [重构顺序](roadmap.md#refactor) | 为什么缺尾可能无法察觉，为什么少重跑反而要多留一份回执 |
| 独立实现一次试验 | [仅看题面](proposals/proto-trial.md#task) → [下一阶段的验收](roadmap.md#next) | 与另一份实现互换，检查没有针对彼此编写的代码 |

<a id="第一次来读到哪儿就够了"></a>

[首页的 Rust 示例](../README.md#快速开始)演示如何查询笔记的引用和反向链接。[入门指南](guides/getting-started.md)用同样的方法查任务依赖：改了设计，先检查哪项工作？可以先[对照输出](guides/getting-started.md#read-output)，也可以[用发布包新建项目](guides/getting-started.md#new-project)。

要换成自己的数据，先读[核心概念](guides/concepts.md)，了解对象、集合和关系各自的用途，再用[关系建模](guides/relation-modeling.md)决定一条记录里该写什么、写入前要检查什么。

<a id="把对象和关系用起来"></a>

## 已经在写应用，遇到了哪个问题？

按眼下的问题选一行。准备让用户保存真实数据之前，先弄清楚程序退出后怎么找回记录。

| 眼下的问题 | 先看哪里 |
| --- | --- |
| 程序关闭再打开，记录还在吗？ | 默认只存在内存里。[操作边界](guides/operating-boundaries.md)说明怎样保存、恢复，以及写入失败时应用要处理什么。 |
| 两组实验共用什么设备？哪些任务可以开始？ | [六个可运行的例子](guides/recipes.md)从这些问题入手。要找具体函数，查[应用入口 `meros` 的英文说明](../crates/meros/README.md)。 |
| 多个线程都要修改同一批记录，谁先写？ | [进程内的请求队列](engineering/runtime.md)讲如何按顺序处理、拿到同一次提交的结果。再查[可运行的代码](../crates/meros/src/runtime.rs)。 |
| 把文件放进共享清单，别人就有权读吗？ | [工作区案例](engineering/architecture.md)把分组、管理归属与访问权限分开。要确认集合的具体行为，查[集合规则](../specs/scope-semantics.md)。 |
| 每次重查太慢，值得保留上次的结果吗？ | 先用[性能实测](engineering/performance-matrix.md)核对数据规模与更新成本。要复现实验，见[与普通 Rust 做同一件事的对照](../benchmarks/meros-equivalent-control/README.md)。 |
| 已有程序要升级，哪些调用得改？ | 按当前使用的版本查[变更记录](releases/changelog.md)和[升级到 0.3.0 的说明](releases/v0.3.md)。仓库主线可能已不同于发布包。 |

<a id="看完整应用"></a>

## 想看一个从读文件到查结果的完整程序？

推荐从仓库里的[文档索引工具](../tools/evidence-index/README.md)开始。它把任务间的依赖换成文档间的链接，用当前仓库的 Meros 代码回答「哪些文章链接到这篇文档」。跟着示例查一次就能看到结果。想知道改一篇文章要重做哪些工作，再看[一次更新的分步测量](../tools/evidence-index/docs/validation.md)。

如果你关心多个页面怎样共享一次修改，读 [mcbtodo 图服务的用法](engineering/runtime.md)。要比较依赖查询的不同做法，可参考[旧版导入原型](../tools/projection-prototype/README.md)的[四种查询策略](../tools/projection-prototype/docs/dependency-strategies.md)和[恢复验证](../tools/projection-prototype/docs/l2-validation.md)。原型使用单独发布的 `meros-core 0.3.0`，只作历史对照。

<a id="维护与替换模块"></a>

## 要修改 Meros 本身，从哪里下手？

先看[贡献指南](../CONTRIBUTING.md)和[应用与库的分工](engineering/api-friction.md)。如果问题只在某个应用的文件格式或权限规则里，通常在那个应用里处理即可。

<details>
<summary>定位实现、替换组件和选择检查命令</summary>

- **找实现**：沿[一次写入的路径](engineering/architecture.md)找负责的模块。[默认组合](../crates/meros-core/README.md)说明各部分如何配合，[依赖规则](engineering/dependencies.md)说明每个包可以使用哪些库。
- **替换实现**：先对照[兼容表](architecture/compatibility.md)，再用[一致性测试](../crates/meros-conformance/README.md)检查同一组操作能否得到约定的结果。分工依据见[模块化架构决策 MMAS-001](architecture/mmas-001-modular-architecture.md)。
- **改变调用者能观察到的行为**：先核对[已确定的核心行为与模块标准](../specs/README.md)。若要改动已冻结的行为，先决定新规则（Stage A），再实现、测试并登记（Stage B）。
- **验证改动**：按[验证指南](engineering/verification.md)选择检查，具体任务和包版本查[生成清单](engineering/verification.generated.md)。改了编程助手配置时，再用[协作配置检查工具](../tools/meros-uah/README.md)。

</details>

## 设计、计划与历史

「现在能用吗？」先查[路线图](roadmap.md)：`Current` 是当前范围，`Next` 是下一步，`Conditional` 还要满足条件，`Archive` 只记录过去。要核对某次发布，按版本读 [v0.1](releases/v0.1.md)、[v0.3](releases/v0.3.md) 或[变更记录](releases/changelog.md)。

「为什么这样做？」读[设计哲学](philosophy.md#two-freedoms)。研究可嵌入库和交付约定，可以分别查[计算端](roadmap.md#libmeros)和[交付端](roadmap.md#proto)的下一步。Meros Dynamic 的[需求提案](proposals/meros-dynamic-requirements.md)和[工程提案](proposals/meros-dynamic-engineering.md)尚未采纳。若要追溯早期实验和裁决，从[历史索引](archive/README.md)进入，或按问题查[保存和恢复时的身份](architecture/stage-a-codec-and-identity.md)、[读取时能看到什么](architecture/stage-a-observable-state-read-consistency.md)和 [v0.1 的正确性复查](architecture/stage-a-v0.1-r1-correctness.md)。

## 维护本目录

操作教程放在 `guides/`，可复现的测量和工程规则放在 `engineering/`，模块裁决与兼容表放在 `architecture/`。待讨论的方案留在 `proposals/`，历史证据放在 `archive/`，发布记录放在 `releases/`。发布与授权见[贡献与许可](../CONTRIBUTING.md)及[名称与商标](legal/trademark.md)。

[路线图](roadmap.md)维护验证顺序和停止条件，提案维护候选设计，试验题维护双方共享的输入输出。对接试验成功不等于接口已经发布。新的承诺要回到[标准索引](../specs/README.md)或对应应用的正式契约核对。

一个结论只在对应页面维护，其他页面链接过去。任务与包版本由工具生成，测试结果以运行日志为准。引用程序输出前，按文中的目录和命令实跑，逐字核对。

[返回项目首页](../README.md)
