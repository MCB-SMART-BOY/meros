# 前提与计算思想

> **Status**: Current — 设计前提与边界；当前冻结范围与方向见 [Meros Roadmap](../roadmap.md)。

> **导读**：这份文档回答「Meros 为什么这样设计」——它把散落在规范与历史文档里的设计前提收拢成一篇叙述。长期设计原则与文档权威关系的总览见[设计哲学](../philosophy.md)，本文展开八条设计前提；适合刚接触本项目、想知道这些抽象从何而来的读者。想学具体用法看 [Getting Started](getting-started.md)，想看真实组合模式看 [配方集](recipes.md)。文中每条前提都标注了它的固化位置（正式契约在 `specs/`，动机原文在 `docs/archive/history/bootstrap.md`）。

## 一句话定位

Meros 是一个**可组合的关系计算框架**：把数据、集合、具名关系放进同一个对象身份空间，让「有什么、由什么组成、谁和谁怎么关联」都能用同一套 API 表达与查询。它只提供组织与查询原语——不执行工作流、不调度资源、不调用模型。

## 基础模型

Meros 的语义模型可以写为 M = (O, S, R)：

- **O**：可引用对象的集合，每个对象持有一个 `ObjectId`；
- **S ⊆ O**：Scope（集合）对象本身也是对象；
- **R ⊆ O**：Relation（关系实例）本身也是对象。

一个对象的内容形态只有三种（外加一种 Scope 变体）：

| 形态 | 内容 | 直觉例子 |
| --- | --- | --- |
| Data | 注册类型键 + 不透明载荷 | 一件任务、一份笔记 |
| Scope | 直接成员的集合（无序、不重复） | 「本周批次」「A/B 两个团队」 |
| Dynamic | 由纯谓词计算的成员（Scope 变体） | 「所有优先级不低于 4 的任务」 |
| Relation | Schema 键 + 具名角色绑定 + 来源标记 | 「这件任务由我负责」「这份笔记支撑那条结论」 |

递归组合是这个模型的直接推论：Scope 可以是别的 Scope 的成员，Relation 可以被别的 Relation 绑定，集合运算物化出的新对象可以继续参与运算。组合产生的结构保持可组合。

## 八条前提

下面每条按四段展开：**问题**（没有这条前提会遇到什么）、**选择**（Meros 怎么做）、**代价与边界**（放弃了什么、明确不做什么）、**固化位置**。

### 1. 统一身份空间

- **问题**：传统技术栈里，「数据」在表或结构体里、「集合」在文件夹或标签里、「关联」在外键或边表里——三套机制、三套身份系统，把它们组合起来要靠人工翻译，翻译规则散落在应用代码里。
- **选择**：Data、Scope、Relation 从同一个单调空间发放 `ObjectId`（从 1 起、永不复用）；`ScopeId`/`RelationId` 是零开销强类型句柄。于是「包含」与「关联」成为正交的一等语义，任何结构都能被同一套查询原语触及。
- **代价与边界**：当前没有跨 Store、跨设备或全局身份合并（Core 本地 `ObjectId` 永不自动成为全局身份）；单 Store 持久化身份与确定性快照已由 M-008 冻结并实现（`StoreId`/`BoundStore`/CSR v1，见 [codec-and-identity](../../specs/codec-and-identity.md)），但默认 Store 仍是单写者内存模型，没有崩溃耐久后端/WAL；「一切皆对象」意味着种类区分靠运行时检查（`is_scope`、`get::<T>` 的错误契约），类型系统不替你区分 Data 和 Relation。
- **固化位置**：[object-model](../../specs/object-model.md)「身份」「种类」节、[codec-and-identity](../../specs/codec-and-identity.md)；源码 `crates/foundation/meros-types/src/id.rs`、`crates/semantics/meros-object/src/lib.rs`。

### 2. Schema 先行，契约一经注册不可改写

- **问题**：如果关联结构由调用方临场约定，脏数据只能在事后发现；如果契约可以随意修改，已提交的实例就再也无法信任——你不知道它是按哪个版本的结构校验的。
- **选择**：`register_schema` 声明角色、目标约束（`RoleTarget`）与基数（`Multiplicity`），注册时即校验引用完整性（目标类型/Schema 必须已注册）；`insert_relation` 在写入前完成全量校验，任一失败则 Store 零痕迹。Schema 键一经注册不可改写：演进契约 = 声明新键。
- **代价与边界**：没有追溯性的契约变更，也没有旧实例的「软迁移」——这是有意的：既有实例永远对应它被校验时的契约。
- **固化位置**：[relation-semantics](../../specs/relation-semantics.md)「Schema 契约」「提交时验证」节；源码 `crates/semantics/meros-schema/src/lib.rs`、`crates/semantics/meros-relation/src/lib.rs`。

### 3. 只声明无法可靠推导的信息（Minimal Declaration）

- **问题**：系统一旦开始「帮你」推断事实——来源、等价合并、传递闭包——推断错误就无法追溯，而且用户永远不知道哪些是声明的、哪些是机器猜的。
- **选择**：`Provenance` 的四变体（`Declared` / `Observed` / `Derived` / `Realized`）必须显式传入，且 P1-3 起覆盖全部存储对象；Core 不验证真伪，推导产物只能来自显式注记 + 显式触发（执行入口 `derive()` 已落地，仍限于显式注记的规则）；内容完全相同的两个关系实例**永不自动合并**（等价只能由 `find_equivalent` 显式查询表达）；集合定律是测试验证的数学性质，不是推理引擎的输出。同一角色重复绑定同一对象被显式拒绝（`DuplicateBinding`）而不是静默规范化——规范化会吞掉用户明确表达的冲突信息。
- **代价与边界**：Core 不做自动去重、合并、推导；一切「聪明行为」必须由上层显式构建。代数注记声明（`declare_algebra`，当前仅 `Transitive`）、谱系存储（`lineage_of`）与推导执行入口（`derive()`）均已落地——但 Core 只在显式调用 `derive()` 时对显式注记的 Schema 做单调闭包：无撤回、无声值维护，删除触发输入不会撤销曾导出的产品；未注记的 Schema 永不推导。`Realized` 只是枚举槽位，Core 永不产生它。
- **固化位置**：[relation-semantics](../../specs/relation-semantics.md)「身份与内容」「来源标记」节（后者的枚举句已转历史注记）；正式契约见 [provenance-and-derivation](../../specs/provenance-and-derivation.md) 裁决 1–4；动机原文见 Bootstrap §2.1。

### 4. 成员与关联不授予权限、不触发执行

- **问题**：如果「A 包含 B」隐含了 B 的生命周期、权限或调度归属，组织层就被混入了执行语义——行为变得不可预测，而且无法在组织之外替换执行策略。
- **选择**：成员关系只表达逻辑包含，不产生顺序、所有权、权限继承或生命周期绑定；关系不预设方向性、因果性或触发性；查询是封闭世界观察，结果不授予任何权限。并行、就绪、依赖投影这类「能够自然产生的计算行为」不由核心规定（Emergent Execution），而是调用方用原语组合出来的——[配方集](recipes.md)的工作流一节就是完整示范。
- **代价与边界**：Core 不提供编排、调度、订阅或通用规则引擎，这些属于上层（L2/L3；长期设计原则见[设计哲学](../philosophy.md)，运行时/编译器路线是可选演进提案，见 [运行时与编译器架构](../archive/history/runtime-and-compiler.md)）。这是架构边界，不是功能缺失。
- **固化位置**：[scope-semantics](../../specs/scope-semantics.md)「成员资格」节、[query-and-invariants](../../specs/query-and-invariants.md)；动机原文见 Bootstrap §2.2、§3.2–3.3。

### 5. 严格阻断删除

- **问题**：级联删除会静默造成大范围数据丢失，而且丢什么是「策略」决定的、不是语义决定的；墓碑或失效标记则让「未经定义的引用状态」在系统里保持可表示。
- **选择**：对象被任一 Scope 的直接成员集合或任一 Relation 绑定引用时，`remove` 返回 `Referenced` 错误并列出全部阻断者（id 升序、确定性）；删除容器时其内部成员关系随记录消失，不产生悬空状态；成组互含对象的批量删除走事务的 `delete_batch`。
- **代价与边界**：想删被引用对象，调用方必须显式拆解引用——`Referenced` 是正常控制流而不是异常，它精确告诉你还差哪些结构。Core 没有级联、墓碑或失效标记。
- **固化位置**：[object-model](../../specs/object-model.md)「删除与引用完整性」节；源码 `crates/implementations/meros-store-memory/src/store.rs`。

### 6. 借用检查器就是一致性机制

- **问题**：锁、MVCC、写时复制这些运行时一致性机制各有复杂度与性能成本；在单所有者的内存核心场景里，它们大多是为不存在的需求付费。
- **选择**：全部查询取 `&self`，全部变更需要 `&mut self`——「查询期间状态被改」在编译期不可表示（AC-09）。`StoreSnapshot` 与 `Transaction` 用同一套借用机制实现读取隔离；`Revision` 只是可观察的版本计数器，观察永不推进它。
- **代价与边界**：`Store` 含 `RefCell`、因而不是 `Sync`——单所有者模型，不承诺并发访问；持久化最小实现是显式 `BoundStore`/CSR v1 快照（`specs/codec-and-identity.md`），不是 WAL 或崩溃耐久后端，真并发与崩溃恢复后端仍属于后续阶段；快照是时点锚而非历史重建，不存在 `snapshot_at(revision)` 式 API。
- **固化位置**：[query-and-invariants](../../specs/query-and-invariants.md)「状态视图与快照一致性」节、[snapshot-semantics](../../specs/snapshot-semantics.md)裁决 1–2；源码 `crates/implementations/meros-store-memory/src/store.rs`、`transaction.rs`。

### 7. 集合代数默认只读，materialize 是唯一身份出口

- **问题**：如果查询把中间结果随手写回存储，Store 会积累垃圾对象；如果计算结果自动成为新实体，身份发放就失控了。
- **选择**：`view`/`union`/`intersection`/`difference`/`filter` 全部在只读 `ScopeView` 上组合——不写 Store、不发 id、可链式调用；只有显式 `materialize` 才创建新 Scope。惰性流（迭代器上的 filter/map/join 链）经 `FromIterator<ObjectId> for ScopeView` 这座唯一的桥进入集合代数，转换后结果是计算时刻的拥有值，在后续变更下稳定。
- **代价与边界**：「临时查询」与「存储身份」是两层不同的东西，调用方必须有意识地选择结果属于哪一层；动态 Scope 在事务外按 Revision 记忆化求值结果、活动事务内改走 RYOW 新鲜求值（共享缓存双向绕过），惰性链永远不充当缓存替代品。
- **固化位置**：[scope-semantics](../../specs/scope-semantics.md)「集合运算」节、[snapshot-semantics](../../specs/snapshot-semantics.md)裁决 3–4；源码 `crates/semantics/meros-scope/src/lib.rs`、`crates/implementations/meros-store-memory/src/scope.rs`、`dynamic.rs`。

### 8. 需求驱动抽象（元前提）

- **问题**：为「未来可能需要」预先设计的抽象是投机的——它们没有真实调用场景支撑，只会腐烂并阻塞真正的简化。
- **选择**：每个公共类型、模块或接口必须由真实调用场景支撑；高级抽象至少满足其一：提供已有抽象无法表达的新语义、显著降低真实场景复杂度、形成稳定契约的可复用组合。字面值绑定、遍历引擎、规则引擎、订阅机制都被明确推迟到有真实用例为止，且推迟是**记录在案的决策**而不是遗漏。
- **代价与边界**：一些「看起来该有」的东西在 Core 里不存在（通用查询引擎、通用规则引擎、变更订阅）；受限推导仅限显式注记与显式触发 `derive()`（M-007 已落地）。判断判据见 Bootstrap §2.5 与 §16 的决策协议。
- **固化位置**：Bootstrap §2.5、§13、§16；[relation-semantics](../../specs/relation-semantics.md)「字面值边界」节。

## 它不是什么

项目定位文档（Bootstrap §1）明确排除的身份，值得原样重申：

- 不是 Todo 管理软件、普通工作流引擎、AI Agent 框架；
- 不是图数据库的简单封装、分布式资源调度器、操作系统、微服务管理平台；
- 不是对 Kubernetes、Ray、Temporal 等已有系统的 Rust 重写。

这些软件可以成为 Meros 的应用领域或参考对象，但不决定它的基础架构。在 API 层面，同样的排除体现为四个可审查的事实：

1. **无执行语义**：成员关系与查询结果不触发任何机制（前提 4）；
2. **无通用遍历/查询引擎**：通用 traversal、不动点与投影仍由调用方用迭代器对原语组合（见 [配方集](recipes.md)）；唯一受限例外是显式注记规则的 `derive()` 闭合计算，它不是通用推理引擎；
3. **封闭世界查询**：对 Store 当前内容求值，未找到即不存在；关于外部世界的「未知与假」不在表达范围；
4. **零第三方外部依赖 + `#![forbid(unsafe_code)]`**：核心逻辑与公开 API 不含领域词汇，也不含 AI 接口——AI 是可选能力（Bootstrap §2.6），Meros 必须能在完全不使用 AI 的情况下独立运行。

那它负责什么？一句话：**组织、校验、查询**。以「规划校园事务」为例——任务、人、批次（「本周计划」）都是同一身份空间里的对象，包含与负责关联可以互相引用（组织）；任何写入先过 Schema 契约与引用完整性检查，批量变更有原子边界（校验）；「我该做什么」是角色反查、「所有高优先级任务」是动态谓词、「按早上的清单做决定」是时点快照（查询）。但它不提醒下一步、不调度时间、不执行任何任务——规划策略活在你的代码里，由这些原语组合而成。底座只负责让事实可信；这是它的价值，也是它的边界。

## 前提之上的已落地扩展

以下机制都已实现并有专门测试。注意它们是**前提的延伸而非例外**：每个机制仍然遵守「先校验后应用」、借用隔离与「materialize 唯一身份出口」：

| 扩展 | 一句话 | 契约位置 |
| --- | --- | --- |
| 受控变更 `update_payload` / `add_member` / `remove_member` | 不可变创建之外的三个受控写入口，各自锁定不变量（同类型替换、成员存在性、幂等语义） | [object-model](../../specs/object-model.md)「受控变更」节 |
| 事务 `Transaction` / `delete_batch` | 多对象原子变更：独占借用、RYOW 读、增量 undo log；提交整批只推进一次 Revision，三种回滚触发都 100% 恢复原状 | [object-model](../../specs/object-model.md)「变更原子性」节 |
| 时点快照 `StoreSnapshot` + 惰性组合 `RoleJoin` / `FromIterator` | 跨原语查询组合：快照锚 + std 迭代器适配器；角色间共绑连接；唯一的集合代数转换桥 | [snapshot-semantics](../../specs/snapshot-semantics.md)裁决 1–5 |
| 动态 Scope `create_dynamic_scope` | 成员由纯只读谓词计算的存储身份：事务外按 Revision 记忆化、提交统一失效，事务内 RYOW 新鲜求值；环守卫保证重入检测与终止（循环求值依赖是不受支持边界） | [scope-semantics](../../specs/scope-semantics.md)「Dynamic Scope 边界契约」节 |
| 全域来源与受限推导 `Provenance::Realized`、写路径一律显式、`declare_algebra` / `lineage_of` / `derive()` | 全部存储对象携带来源标记（动态 Scope 结构固定 `Declared`）；Transitive 代数注记与 Schema 声明记录同址；谱系点查与推导执行入口均已落地——`derive()` 显式触发、单调闭包、无撤回 | [provenance-and-derivation](../../specs/provenance-and-derivation.md) 裁决 1–5 |

## 阅读地图

想继续深入，建议这条路径：

1. [Getting Started](getting-started.md)——从空 Store 到一个可运行程序，每个原语配真实问题；
2. [配方集](recipes.md)——六个领域场景展示「只有原语、没有引擎」时组合查询长什么样；
3. `specs/` 核心契约按依赖顺序读：[object-model](../../specs/object-model.md)（身份与种类）→ [scope-semantics](../../specs/scope-semantics.md)（包含）→ [relation-semantics](../../specs/relation-semantics.md)（关联）→ [query-and-invariants](../../specs/query-and-invariants.md)（查询组合与不变量），横切层加读 [snapshot-semantics](../../specs/snapshot-semantics.md)（时点快照与惰性组合）、[provenance-and-derivation](../../specs/provenance-and-derivation.md)（全域来源与受限推导）、[transaction-read-consistency](../../specs/transaction-read-consistency.md)（事务读一致性）与 [codec-and-identity](../../specs/codec-and-identity.md)（持久化身份与 CSR v1 快照）；
4. 源码按公开面读：`crates/meros-core/src/lib.rs`（组合与兼容导出）→ `meros-types` → 语义 Crate（object/schema/scope/relation/provenance）→ 机制契约（store/query/transaction/derivation/codec）→ 默认实现 Crate；
5. 动机与历史的原始出处：[Bootstrap 规范](../archive/history/bootstrap.md)（历史设计文档，定位说明见其文首注记）。
