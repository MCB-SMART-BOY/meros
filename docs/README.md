# Meros 文档

<a id="第一次来读到哪儿就够了"></a>

**第一次使用**，从[反向链接](../README.md#快速开始)开始。**更新已有程序**，先看[0.5 迁移清单](releases/v0.5.md)。**正在排查故障**，直接查[错误与恢复](#recovery)。

**写应用只需添加 `meros`。** 它直接复用 `libmeros` 的 Store、编号和事务。已有代码使用底层库时，见[同一份数据如何互用](guides/library-choice.md)。

<a id="把对象和关系用起来"></a>

## 应用接入

| 我想做的事 | 从这里开始 |
| --- | --- |
| 设计改了，查哪些任务需要复核 | 运行[本周计划](guides/getting-started.md)，[读懂输出](guides/getting-started.md#read-output)，再[新建项目](guides/getting-started.md#new-project)写入自己的第一条依赖。 |
| 让人复核 Agent 的提议，拦下过期确认 | [在人审后添加依赖](guides/review.md)，在事务中重新核对已展示的版本。 |
| 记录谁负责、谁依赖谁 | 用[核心概念](guides/concepts.md)区分对象、集合与关系，再按[关系建模](guides/relation-modeling.md)定义角色和写入规则。 |
| 查两组实验共用的设备，或找出已就绪的任务 | 运行[六个例子](guides/recipes.md#examples)，再查 [`meros` 的 API 用法](../crates/meros/README.md)。 |
| 保存记录，重启后接着用 | 默认存储在内存中。[保存与恢复](guides/operating-boundaries.md)说明应用如何保存快照、选择恢复点和处理写入失败。 |
| 让多个线程修改同一批记录 | 了解主机上的[请求队列与提交回执](engineering/runtime.md)，再判断[哪些请求可以重试](guides/operating-boundaries.md#retry)。 |
| 让用户共享清单并控制文件访问 | [集合规则](../specs/scope-semantics.md)只决定成员关系。[工作区案例](engineering/architecture.md#用工作区检验边界)说明应用如何另行检查归属和权限。 |

<a id="recovery"></a>

## 错误与恢复

| 现象 | 先检查什么 |
| --- | --- |
| 导入关系时缺少一个角色 | 读取 [`StrictEdgeError`](releases/v0.5.md) 的关系编号和原因。没有编号时先核对声明 |
| 排序被阻塞，但报出的首个节点不在环里 | [沿实际闭环找出前置条件](../crates/mechanisms/meros-dag/README.md) |
| 写入者没有收到答复 | [区分未接纳、已提交和结果未知](guides/operating-boundaries.md#retry)，先核实再决定是否重试 |
| 升级后同名类型不能传递 | [核对依赖来源](guides/library-choice.md#migration)，再按[变更记录](releases/changelog.md)迁移 |

<a id="看完整应用"></a>

## 从文件到查询结果

[文档索引工具](../tools/evidence-index/README.md)读取 Markdown 文件，找出哪些页面链接到指定文档。跟着 [Compose 实践](guides/compose.md)把查询结果交给另一个程序，再改一次原文，检查[旧结果还能用在哪里](guides/operating-boundaries.md#handoff)。

如果希望导出后再选目标页，用[离线查询示例](../tools/evidence-index/README.md#handoff)。只需在内存里校验记录和引用时，可使用 [`meros-graph`](../tools/meros-proto/graph/README.md)。主机上的 JSON 读写可选用 [`meros-proto` 源码预览](../tools/meros-proto/README.md)。

<a id="维护与替换模块"></a>

## 契约与实现

[标准索引](../specs/README.md)按可观察行为查规范，涵盖编号、具名角色、集合、事务、推导与快照。[兼容矩阵](architecture/compatibility.md)说明哪些模块可以替换。判断某个操作会不会修改外部系统时，还要查调用它的应用契约。

## 工程与发行

[下载 v0.5.0](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0) 可取得源码、五个库包、依赖分析工具和 SHA-256 校验清单。只使用 Rust 库时，用 Cargo 直接添加依赖即可。


- **定位实现**　沿[一次写入的路径](engineering/architecture.md)了解[默认组合](../crates/meros-core/README.md)、[依赖规则](engineering/dependencies.md)和[应用与库的分工](engineering/api-friction.md)。
- **替换模块**　对照[模块化架构决策](architecture/mmas-001-modular-architecture.md)和[兼容表](architecture/compatibility.md)，运行[一致性测试](../crates/meros-conformance/README.md)。改动[冻结行为](../specs/README.md)前先裁决新规则，再实现、测试并登记。
- **验证改动**　从[贡献指南](../CONTRIBUTING.md)和[验证指南](engineering/verification.md)选择检查。任务和包版本查[生成清单](engineering/verification.generated.md)，协作配置查[检查工具](../tools/meros-uah/README.md)。

## 设计、计划与历史

[设计哲学](philosophy.md#two-freedoms)解释长期取舍。[路线图](roadmap.md)区分当前能力、下一步、条件性方向与历史记录。评估一项优化时，先看[性能实测](engineering/performance-matrix.md)与[实验索引](engineering/experiment-index.md)中的负载、对照和复现方法。早期裁决见[历史索引](archive/README.md)。

## 维护本目录

教程放在 `guides/`，工程规则和可复现的测量放在 `engineering/`，模块裁决与兼容表放在 `architecture/`。候选方案放在 `proposals/`，历史证据放在 `archive/`，发布记录放在 `releases/`。授权见[贡献指南](../CONTRIBUTING.md)和[商标政策](legal/trademark.md)。

路线图记录验证顺序和停止条件，试验题记录共享输入与输出。对外承诺以[标准](../specs/README.md)或应用的正式契约为准。每个结论只在对应页面维护，其他页面链接过去。引用程序输出前，按文中的目录和命令实跑并逐字核对。

[返回项目首页](../README.md)
