# Meros 实验索引

按问题查实验。各页记录当时的源码、输入和测量条件。复现前先看[验证指南](verification.md)，判断今天可以依赖哪些行为时查[路线图](../roadmap.md#current)与[规范](../../specs/README.md)。

[嵌入与内存](#portable) · [跨程序交付](#handoff) · [测试复核](#tests) · [应用与性能](#applications)

<a id="portable"></a>

## 在资源受限的环境里运行

早期移植实验使用模块化工作区。评估独立单包时，先按[选库指南](../guides/library-choice.md)核对实际构建的包和特性。

| 问题 | 证据与复现 |
| --- | --- |
| 什么时候需要完整存储？ | [计算库提案](../proposals/libmeros.md) · [可移植性](portable-computation.md#portability) · [同一计算读取不同数据源](portable-computation.md#views) |
| 哪些代价来自建表、存储和快照？ | [类型注册表](evidence-verification.md#cost) · [编解码注册表](obligation-audit.md#registry) · [Store 实测](store-refresh.md#cost) |
| 在裸机目标上实际运行了什么？ | [交叉编译](facade-store.md#portable) · [固件链接与模拟执行](facade-store.md#firmware) · [持续读写](budgets-routes.md#heap) |
| 堆不够时还能继续提交吗？ | [写前预留](admission-coverage.md#heap) · [定点故障](allocation-history.md#recovery) · [按生命周期预留](reservations-reuse.md#heap) |
| 回滚期间再次分配失败怎么办？ | [不同插删历史](rollback-evolution.md#history) · [回滚期间的申请](rollback-evolution.md#recovery) · [固件复现](../../tools/meros-virt/README.md#joint) |
| 不知道插删历史时如何预留？ | [未知历史](unknown-runtime.md#history) · [持续拒绝](unknown-runtime.md#recovery) · [指令开销](unknown-runtime.md#resources) |

<a id="handoff"></a>

## 把结果交给另一个程序

从 [Unix 与 Meros](../philosophy.md#unix) 和 [Meros Proto 提案](../proposals/meros-proto.md)了解设计动机。要独立实现读者，先看[对接题](../proposals/proto-trial.md#task)，完成后再对照[首轮结果](../proposals/proto-trial.md#trial-report)。

| 问题 | 证据与复现 |
| --- | --- |
| 导出后还能回答哪些问题？ | [同一个 Store 的两条路径](joint-trial.md#replay) · [两份库的反例](joint-trial.md#coverage) · [保留条件](../proposals/meros-proto.md#preservation) |
| 离线读者拿到的是哪一版文档？ | [导出与读取](../../tools/evidence-index/README.md#handoff) · [主机参考库](../../tools/meros-proto/README.md) · [交付复核](reference-handoff.md) |
| 在固件里怎样校验交付图？ | [图包与主机库的分工](reservations-reuse.md#graph) · [图包示例](../../tools/meros-proto/graph/README.md) |
| 升级一个 Cargo 依赖会影响谁？ | [仓库外的应用](rollback-evolution.md#consumer) · [检查影响范围](../../tools/meros-proto/README.md#impact) · [跨版快照](unknown-runtime.md#diff) · [比较命令](../../tools/meros-proto/README.md#diff) |

<a id="tests"></a>

## 判断哪些测试需要重跑

[测试证据工具](../../tools/meros-evidence/README.md)记录执行结果。[复核工具](../../tools/meros-audit/README.md)把结果与规范、源码和实际调用联系起来。先检查计划与结果是否完整，再比较少跑了多少测试、漏掉了哪些变化。

| 问题 | 证据与复现 |
| --- | --- |
| 测试缺了一项，还是计划本来就少一项？ | [从规范到断言](read-only-composition.md) · [复现缺口](test-result-gaps.md#replay) · [核对构建来源](test-result-gaps.md#roots) · [执行清单](evidence-verification.md) |
| 重试成功后才收到首次失败，如何判断？ | [重放记录](batch-replay.md#try) · [分批核对](batch-replay.md#validity) · [重试规则提案](../proposals/meros-proto.md#retry) |
| 离线期间漏了最后一次计划变更，能发现吗？ | [缺失最后一条通知](plan-replay.md#try) · [重建与补取](plan-replay.md#window) |
| 测试全过时，哪些行为仍缺少证据？ | [原计划的缺口](obligation-audit.md#live) · [扩大计划](store-refresh.md#plans) · [独立查询](facade-store.md#consumer) · [精确补跑](facade-store.md#refresh) |
| 替换引擎后，查询是否经过指定入口？ | [读取入口](budgets-routes.md#routes) · [补跑对照](budgets-routes.md#refresh) · [发现漏登记](admission-coverage.md#discovery) · [扩大范围](admission-coverage.md#refresh) |
| 旧的覆盖记录能预测新输入吗？ | [合并历史](allocation-history.md#history) · [离线重放](../../tools/meros-audit/README.md#history) · [未见输入](reservations-reuse.md#holdout) · [多轮成本](reservations-reuse.md#cost) · [复算](../../tools/meros-audit/README.md#reuse) |
| 测试源码没改，实际调用变了吗？ | [连续版本变化](rollback-evolution.md#versions) · [累计成本](rollback-evolution.md#cost) · [离线复算](../../tools/meros-audit/README.md#evolution) |
| 程序没改，只换配置和输入呢？ | [调用方与有序输入](unknown-runtime.md#runtime) · [三种读法的成本](unknown-runtime.md#cost) · [离线复算](../../tools/meros-audit/README.md#runtime) |

<a id="applications"></a>

## 对照应用与性能

- [性能矩阵](performance-matrix.md)与[普通 Rust 实现](../../benchmarks/meros-equivalent-control/README.md)对照建图、查询和更新代价。[文档索引实测](../../tools/evidence-index/docs/validation.md)拆解一次更新的各项开销。
- [旧版导入原型](../../tools/projection-prototype/README.md)使用 `meros-core 0.3.0`，可追溯[四种依赖查询策略](../../tools/projection-prototype/docs/dependency-strategies.md)和[恢复验证](../../tools/projection-prototype/docs/l2-validation.md)。

[返回文档目录](../README.md) · [历史索引](../archive/README.md)
