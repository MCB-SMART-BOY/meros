# 架构导航与设计决策

从一条真实操作出发：谁拥有事实，谁能改变它，失败后调用者还能看到什么？用[不变量与反例](domain.md)检验选择，回到原文核对结论。

- [设计哲学](../../docs/philosophy.md#三九条长期设计原则)解释长期取舍。Core 可观察行为查[八份冻结契约与十二份模块标准的条款映射](../../specs/README.md)。文字有出入时列出差异，核对现行裁决。改变冻结语义先做 Stage A 裁决，再在 [Stage B 实现和验证](../workflows/core-change.md)。
- [路线图](../../docs/roadmap.md)区分当前能力、下一步、条件性方向与归档。标准、Rust API、crate 版本和快照格式分别核对。以调用方实际依赖的源码、Cargo 清单和实测确认实现；[主线接口迁移](../../CONTRIBUTING.md#发布前)同步更新调用方、示例和测试，删除旧路径。

## 新抽象何时准入，放在哪一层？

**机制与策略分离。** 让异构系统共用尽量少的原语，各自选择执行方式。所有实现必须一致的行为归 Core 契约，跨应用的调用便利归 [facade](../../crates/meros/README.md)，要理解业务键、权限或文件布局才能做的决定留给应用。默认策略可替换，安全与一致性约束不能绕过。只做查询无需启动调度器。

**证据先于通用性。** 新增 Core 抽象、crate、DSL 或协议要[同时满足两项条件](../../docs/philosophy.md#3-三条补充原则)：至少两个独立真实消费者遇到同一问题，且用现有原语、facade 和应用层（L2）组合无法更便宜地解决。列出共同输入输出、失败边界与能删除的重复逻辑。同一应用的两个场景不算；证据不足时先在应用验证，记入 [API 分工与取舍](../../docs/engineering/api-friction.md)或路线图。

## 哪些事实要声明，谁决定执行？

- **关系优先、递归可组合性。** 用对象标识事物，Scope 组织成员，Relation 表达具名关联。后两者也是对象：[评审意见](../../docs/guides/concepts.md)能指向被质疑的依赖关系，关系和评审包又能放进另一个包。组合无需预设树、工作流或执行节点。
- **最小声明、行为涌现。** 显式给出 Schema、来源、规则与变更边界，不重复声明能可靠推导的事实。独立任务在资源和约束允许时可以并行；必须同时开工则要另行声明。查到就绪不会启动任务。
- **主体自治。** 人、Agent、程序各自决策，权能来自授权而非主体种类。[可行、获准、选定、已实现](../../docs/philosophy.md#二三类标准与当前工程约束)分别判断；信息来源、推导谱系、外部证明与实际效果也各有证据。`Provenance::Realized` 只是兼容槽位，不能证明执行成功。

## Scope 要强制无环吗？

**正交性。** [Scope](../../specs/scope-semantics.md)只表达逻辑集合，允许共享、自成员和环。A 含 B，B 含 A 和 x，x 从 A 可达却未必是直接成员。两种关系都不授予读取权限。集合等价只比直接成员；并交差返回只读视图，显式物化才产生新身份。

无环要看哪种边：[动态谓词的求值依赖](../../specs/transaction-read-consistency.md)必须无环；应用选择哪些硬依赖交给独立 [DAG](../../crates/mechanisms/meros-dag/README.md)。[工作区](../../docs/engineering/architecture.md#用工作区检验边界)另验管理树和授权。A 管理 x，B 也包含 x，移出 B 应保留 x，导出 B 不能仅凭可达性带走 x。

## 内容或绑定相同，能合并吗？

- **分层身份。** [对象身份](../../specs/object-model.md#身份)不随位置、内容或版本改变。业务键、Store 本地 ID 与快照身份各有发放者和生命周期。跨库即使同号或 UUID 相同也不能自动合并，迁移由应用明确映射、来源、冲突和回退办法。
- [具名多元关系](../../specs/relation-semantics.md#身份与内容)不可变，相同绑定可代表独立证据。`ExactlyOne` 只约束单个实例中的角色。绑定按集合判等，[角色连接](../../specs/snapshot-semantics.md)却保留枚举顺序和跨实例重数。统计评审次数与列出参与者不能用同一种去重方式。
- 要保留未变边的 ID，只有独占管理、每对端点唯一且来源标记一致的二元集合才用[差分](../../docs/guides/relation-modeling.md#保留未变的链接)。整组替换会换号；平行证据按实例增删，仍被引用的对象不能单独删除。

## 历史推导产品能证明当前事实吗？

[受限推导](../../specs/provenance-and-derivation.md)要求在 Schema 上标明传递规则，并由调用方显式触发。引擎只读规划，产品和首次触发谱系一起原子写入。删掉输入不会自动撤回产品，重跑零新增也不能证明仍有效。[M-009 历史案例](../../docs/archive/evidence/m-009-cross-domain-validation.md#43-场景与断言)保留旧分配，另用显式指针回答“现在谁负责”。

问当前可达性时，从有效直接边查询或重建。按同一基线统计[直接支持](../../docs/engineering/performance-matrix.md#relation-propagation)，最后一份消失才撤回存在性；净变化为零也可能换了边 ID。递归证明还要处理替代路径和循环，用全量重建对照，不能直接套用计数。

## 写失败或回滚后能看到什么？

**构造式正确性。** 用类型、受控写入口和不变量阻止非法状态。写前完整校验 Schema 与引用，校验失败不发号；删除或事务回滚后，已发的 ID 不复用。[关系契约 AC-07](../../specs/relation-semantics.md#提交时验证ac-07)与 [Schema 标准](../../specs/schema/standard.md#semantics)对重复绑定和目标类型的校验次序表述有别，不在此推定错误优先级。

组合查询固定[读视图](../../specs/snapshot-semantics.md)，保留 ID 清单不等于保留历史载荷。需共同成败的写入放在同一事务，写失败后核对首错和整笔回滚。用[冷热缓存反例](../knowledge/README.md)验证事务内动态求值绕过共享缓存：缓存热时也能读己之写，冷时求值再回滚不留下临时成员。`Revision` 标记本库已提交变化，首次成功注册也会推进，不能充当业务版本。

**信任边界。** [调用者](../../specs/transaction-read-consistency.md)负责载荷逻辑不可变、谓词纯粹确定且终止、事务正常结束。Safe Rust 不能证明任意闭包或外部断言可信。[库内查询](../../specs/query-and-invariants.md)未命中也不证明外部事实为假。

## 模块能独立替换，状态也能各自提交吗？

按 [MMAS-001 的权责矩阵](../../docs/architecture/mmas-001-modular-architecture.md#82-权责矩阵)，Store 是库内状态的唯一权威。索引、缓存可以重建，历史谱系则随产品保存。由 [libmeros](../../docs/engineering/architecture.md#modules) 统一提供的默认组合包含 Store、Query、Derivation、Codec，事务是 Store 后端能力。契约不反向依赖默认实现。

按[组合矩阵](../../docs/architecture/compatibility.md#组合前的检查)核对类型、标准版本与必需能力，动态 Scope 等可选能力单独验证。确认公开入口实际调用了替代实现，再与默认实现运行同一套[黑盒检查](../../crates/meros-conformance/README.md)，比较结果、顺序、错误和回滚。检查 `skipped`，零失败不代表测到了该能力。

[默认入口及其普通依赖](../../docs/engineering/facade-store.md#portable)使用 `no_std + alloc`。`cargo xtask profile portable` 检查门面、兼容入口、独立 DAG 与它们依赖的 `libmeros`。可选 `runtime` 另在支持 `std` 和线程的主机上验证。区分交叉编译、[固件链接和模拟执行](../../docs/engineering/facade-store.md#firmware)与实板验证。

[核对堆预算](../../docs/engineering/budgets-routes.md#verify)时，`cargo xtask run firmware-heap-tests` 在主机检查分配器，`cargo xtask smoke firmware-budgets` 在 QEMU 中运行实际事务。区分应用能处理的临时分配失败和导致固件终止的堆耗尽。后者[无法复核终止后的状态](../../docs/engineering/budgets-routes.md#failures)。

[写入前检查](../../docs/engineering/admission-coverage.md#heap)用 `cargo xtask run firmware-admission-tests` 在主机检查，再用 `cargo xtask smoke firmware-admission` 运行 QEMU。区分总量与最大连续空闲空间，记录拒绝时的修订号和原状态，在内存压力不变时[核对下一笔小事务](../../docs/engineering/admission-coverage.md#refusal)。预算按实测负载校准，不能据此保证 Core 内部耗尽后可恢复。

[三种分配策略](../../docs/engineering/allocation-history.md#heap)用 `cargo xtask run firmware-allocation-tests` 检查主机驱动，再用 `cargo xtask smoke firmware-allocation` 在 QEMU 中对照。分段预留要核对每次申请所需的连续空间。[逐次注入失败](../../docs/engineering/allocation-history.md#recovery)时，只有在同一次启动中读回旧状态并继续提交，才能确认这次回滚后仍可写入。

[按申请轨迹预留](../../docs/engineering/reservations-reuse.md#heap)用 `cargo xtask smoke firmware-planned`，先核对申请的大小、对齐与释放时点，再区分写前拒绝、原批提交和终止。`cargo xtask smoke firmware-recovery` 另启用内存 Store 的 [`fallible-writes`](../../docs/architecture/fallible-reservations.md)。核对首错回放、编号、索引和[同一次启动中的再次提交](../../docs/engineering/reservations-reuse.md#recovery)。可恢复范围限于已检查的预留。

[`meros-graph`](../../tools/meros-proto/graph/README.md) 已[独立发布](../../docs/engineering/reservations-reuse.md#graph)。主机源码预览 `meros-proto` 依赖它并保留原有接口。两包均独立于根工作区和 `libmeros`。`cargo xtask profile portable` 另查图包的默认和 `serde` 两种配置，`cargo xtask run graph-tests graph-serde graph-std graph-all proto-tests` 检查独立图包的四种特性组合与主机读写。

## 拿到回执或快照，能确认什么？

[第五批工程证据](../../docs/engineering/facade-store.md#consumer)保留 73 项和 76 项计划，独立消费者另经 `IndexedQuery` 读入边。用 `cargo xtask smoke verify-store-evidence` 复查这一组合，用 [`cargo xtask smoke audit-refresh`](../../docs/engineering/facade-store.md#refresh) 对照局部补跑与完整重跑。

[第六批联合复核](../../docs/engineering/budgets-routes.md#routes)用 `cargo xtask smoke verify-route-evidence`。核对每个调用方声明的路径、实测调用次数和有序入边。答案相同仍可能绕过引擎。用 [`cargo xtask smoke audit-routes`](../../docs/engineering/budgets-routes.md#refresh) 对照实现替换、路径变更、新增调用方和推导会话变更时的补跑范围。核对[用例依赖](../../tools/meros-audit/route-policy.json)时追到调用点，不能只看测试模块名。

[第七批联合复核](../../docs/engineering/admission-coverage.md#verify)需当前工具链的 `llvm-tools`。用 `cargo xtask smoke verify-guard` 对照程序可枚举的调用方、登记路径和逐项覆盖观察。用 `cargo xtask smoke audit-guard` 检查漏登或绕行时的[补跑范围](../../docs/engineering/admission-coverage.md#refresh)。分别核对普通执行和额外的覆盖率执行。覆盖图缺少测试与组件的配对记录时拒收。补跑后仍须处理未登记的调用方、依赖和待审断言。

[第八批复核](../../docs/engineering/allocation-history.md#verify)也需要 `llvm-tools`。用 `cargo xtask smoke audit-history` 对照三种补跑策略。按[计划顺序](../../docs/engineering/allocation-history.md#history)核对各输入的批次，另列迟到的旧版。缺批时保留该批全部用例，同版本较早的命中也不能被后一次未命中抹去。分别统计漏掉的失败、额外执行的通过项与[采集成本](../../docs/engineering/allocation-history.md#cost)。

[第九批复核](../../docs/engineering/reservations-reuse.md#verify)用 `cargo xtask smoke audit-reuse`。先固定选择，再换[未参与采集的输入](../../docs/engineering/reservations-reuse.md#holdout)。已知调用者所在目标之外仍可能有遗漏。对照声明加待审测试文件的选择，单独核算[采集与补跑成本](../../docs/engineering/reservations-reuse.md#cost)。补跑不能批准待审断言。

[第十批](../../docs/engineering/rollback-evolution.md)用 `cargo xtask smoke firmware-joint` 检查插删历史、备用分配和回滚期间再次拒绝，用 `cargo xtask smoke audit-evolution` 核对测试源码不变时连续版本的选择。`cargo xtask impact-app` 从[应用源码](../../tools/cargo-impact-map/README.md)验证独立发行附件并运行两项图检查。单独使用 `cargo xtask smoke graph-impact` 时需指定程序，见[准备方式](../../tools/meros-proto/README.md#impact)。

[第十一批](../../docs/engineering/unknown-runtime.md)用 `cargo xtask smoke firmware-endurance` 复核盲测、持续拒绝与指令数，用 `cargo xtask smoke audit-runtime` 复核运行配置、输入次序及多位读者。跨版本依赖差异由 [`cargo xtask smoke graph-diff`](../../tools/meros-proto/README.md#diff) 核对。

- [进程内 Runtime](../../docs/engineering/runtime.md#提交和失败)按分区串行，独立分区可并行。分别核对入队、Store 提交、业务耐久、结果交付与外部效果。丢票不取消已接纳的写；响应丢失时先按业务操作 ID 查持久记录，再决定是否重试。
- [图投影](../../docs/engineering/architecture.md#用工作区检验边界)只发布已提交的结果。业务已落盘而图更新失败时，从权威状态追赶或重建，查询标明已应用版本。进程内有界回放遇缺口取快照，重启或回退更换世代。只有确认同库、可信且覆盖完整，才能把缺失当作删除；见[旧投影不覆盖 WorkItem 的反例](../../tools/projection-prototype/docs/l2-validation.md#limitations)。
- [CSR](../../specs/codec-and-identity.md)是确定性快照，不提供耐久日志或跨文件原子性。恢复先暂存、全量校验，未知格式或动态 Scope 整笔拒绝。发号高水位不能从存活对象推算。同身份恢复由外部权威确认最新可信状态；用旧快照开分支须换 `StoreId`。

## 优化值得采用吗，版本能承诺什么？

先用[独立算法或完整重建](../workflows/computation-change.md)逐次核对身份、顺序、错误、回滚、谱系与恢复保证。再按[实际负载](../../docs/engineering/performance-matrix.md#relation-updates)比较初建、增量、无变化、失效后首读、排队交付、保存恢复与峰值内存。[文档索引实测](../../tools/evidence-index/docs/validation.md#direct-backlink-changes)中规划、事务和目录更新的合计耗时缩短，完整更新却未见加速。

**使用与可得性证据。** 发布前说明真实消费者、支持规模、并发模型、恢复边界与错误语义。分别验证计算、导出和恢复的[资源预算](../../docs/guides/operating-boundaries.md#5-规模证据与资源预算)，超限要能诊断：长链闭包可能产生平方量级的结果，算得完未必存得下。按[开发导航](development.md)核对依赖：[evidence-index](../../tools/evidence-index/README.md) 接入当前源码，[projection-prototype](../../tools/projection-prototype/README.md) 使用旧发布包，不能代替当前接入验收。

## 可选设计与历史

[Bootstrap](../../docs/archive/history/bootstrap.md) 和[运行时与编译器](../../docs/archive/history/runtime-and-compiler.md)保留动机，七层架构、三套计划和统一执行器都非必选。[路线图](../../docs/roadmap.md#conditional)明确参考应用的 SRS、SAD 未采纳。以下是**应用侧研究问题，非已采纳契约**，可在 mcbtodo 中用反例验证。

- **依赖变了，哪些结果要重算？** 两项工作引用同一文档，哪一次执行实际用过改动的段落？结构可达只提示潜在影响，Core 的首次推导谱系也不是完整消费记录。核对实际输入、版本与[验证条件](../../docs/proposals/meros-dynamic-engineering.md#64-workflowplan-与-compiler-的重新定位)：仍满足则复用，失效则局部重算，证据不足则待核。
- **运行结束就能验收吗？** 分清[通过认证的身份、委托范围](../../docs/proposals/meros-dynamic-engineering.md#91-最小授权模型)、当前责任人与实际执行者。验收证据要对应目标版本、实际输入和[具体执行实例](../../docs/proposals/meros-dynamic-engineering.md#81-责任实际执行与资源绑定的分离)。[结果未知](../../docs/proposals/meros-dynamic-requirements.md#2-驱动架构的真实场景)不等于失败，撤销许可不证明执行已停，租约到期不证明资源已释放。
- **预演通过就能执行吗？** 计划和操作可以作为数据被引用、比较、再组合。预演不授予执行权。从关系中发现候选，独立核验授权，由主体或策略选择。即使任务内容未变，[并发领取](../../docs/proposals/meros-dynamic-engineering.md#52-并发领取的具体例子)也可能改变分配关系；若限一人，在同一权威提交边界重查“尚无人领取”。
- **可见就要发给主体吗？** 在许可范围内按相关性选择上下文，预算分配策略可替换。[授权贯穿投影](../../docs/proposals/meros-dynamic-engineering.md#10-主体视图context-与用户体验服务)，从扩展引用、读取内容到计数、缓存、错误解释与输出。聊天和提示不能替代权威事实。
- **没查到冲突就没有依赖吗？** 空的是命中集，仍依赖“指定时段内无匹配冲突”。同一时槽换了工作 ID，仍显示“已占用”，确认依据却换了；计划外冲突出现又撤销，当前无冲突也不能证明期间从未冲突。[ChangeWindow](../../crates/meros/src/window.rs) 只检查已发布批次的连续性，不观察原始写入。应用若不能证明从基线到权威提交点已覆盖所有相关变化，就须回到权威视图重查当前条件，提交时复核权限。
