# Meros 文档

<a id="第一次来读到哪儿就够了"></a>

**先查一次反向链接。** 跟着[快速开始](../README.md#快速开始)用 `meros 0.3.1` 记录「笔记 A 引用 B」。从 A 查引用，从 B 查反向链接，两次都能找到同一个关系编号。

**要把库嵌入自己的项目？** [选库指南](guides/library-choice.md)比较模块化的 `meros` 和从中提取的独立单包 `libmeros 0.1.0`。后者默认使用 `no_std + alloc`，需要分配器。下方入门示例使用 `meros`。

<a id="把对象和关系用起来"></a>

## 已经在写应用，遇到了哪个问题？

| 我想做的事 | 从这里开始 |
| --- | --- |
| 设计改了，查哪些任务需要复核 | 运行[本周计划](guides/getting-started.md)，[读懂输出](guides/getting-started.md#read-output)，再[新建项目](guides/getting-started.md#new-project)写入自己的第一条依赖。 |
| 记录谁负责、谁依赖谁 | 用[核心概念](guides/concepts.md)区分对象、集合与关系，再按[关系建模](guides/relation-modeling.md)定义角色和写入规则。 |
| 查两组实验共用的设备，或找出已就绪的任务 | 运行[六个例子](guides/recipes.md#examples)，再查 [`meros` 的 API 用法](../crates/meros/README.md)。 |
| 保存记录，重启后接着用 | 默认存储在内存中。[保存与恢复](guides/operating-boundaries.md)说明应用如何保存快照、选择恢复点和处理写入失败。 |
| 让多个线程修改同一批记录 | 了解主机上的[请求队列与提交回执](engineering/runtime.md)，再判断[哪些请求可以重试](guides/operating-boundaries.md#retry)。 |
| 让用户共享清单并控制文件访问 | [集合规则](../specs/scope-semantics.md)只决定成员关系。[工作区案例](engineering/architecture.md#用工作区检验边界)说明应用如何另行检查归属和权限。 |
| 升级现有程序 | 按所用版本查[变更记录](releases/changelog.md)和[迁移说明](releases/v0.3.md)。 |

<a id="看完整应用"></a>

## 想看一个从读文件到查结果的完整程序？

[文档索引工具](../tools/evidence-index/README.md)读取 Markdown 文件，找出哪些页面链接到指定文档。跟着 [Compose 实践](guides/compose.md)把查询结果交给另一个程序，再改一次原文，检查[旧结果还能用在哪里](guides/operating-boundaries.md#handoff)。

如果希望导出后再选目标页，用[离线查询示例](../tools/evidence-index/README.md#handoff)。只需在内存里校验记录和引用时，可使用 [`meros-graph`](../tools/meros-proto/graph/README.md)。主机上的 JSON 读写可选用 [`meros-proto` 源码预览](../tools/meros-proto/README.md)。

<a id="维护与替换模块"></a>

## 要修改 Meros 本身，从哪里下手？

- **定位实现**　沿[一次写入的路径](engineering/architecture.md)了解[默认组合](../crates/meros-core/README.md)、[依赖规则](engineering/dependencies.md)和[应用与库的分工](engineering/api-friction.md)。
- **替换模块**　对照[模块化架构决策](architecture/mmas-001-modular-architecture.md)和[兼容表](architecture/compatibility.md)，运行[一致性测试](../crates/meros-conformance/README.md)。改动[冻结行为](../specs/README.md)前先裁决新规则，再实现、测试并登记。
- **验证改动**　从[贡献指南](../CONTRIBUTING.md)和[验证指南](engineering/verification.md)选择检查。任务和包版本查[生成清单](engineering/verification.generated.md)，协作配置查[检查工具](../tools/meros-uah/README.md)。

## 设计、计划与历史

[设计哲学](philosophy.md#two-freedoms)解释长期取舍。[路线图](roadmap.md)区分当前能力、下一步、条件性方向与历史记录。评估一项优化时，先看[性能实测](engineering/performance-matrix.md)与[实验索引](engineering/experiment-index.md)中的负载、对照和复现方法。早期裁决见[历史索引](archive/README.md)。

## 维护本目录

教程放在 `guides/`，工程规则和可复现的测量放在 `engineering/`，模块裁决与兼容表放在 `architecture/`。候选方案放在 `proposals/`，历史证据放在 `archive/`，发布记录放在 `releases/`。授权见[贡献指南](../CONTRIBUTING.md)和[商标政策](legal/trademark.md)。

路线图记录验证顺序和停止条件，试验题记录共享输入与输出。对外承诺以[标准](../specs/README.md)或应用的正式契约为准。每个结论只在对应页面维护，其他页面链接过去。引用程序输出前，按文中的目录和命令实跑并逐字核对。

[返回项目首页](../README.md)
