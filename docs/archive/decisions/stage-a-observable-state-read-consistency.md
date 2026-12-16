# Stage A 裁决稿：可观察状态与事务读一致性（Observable State & Transaction Read Consistency）

> **Status**: Historical — Stage A decision record: P1-R1 历史裁决与证据记录；当前契约见 [specs/transaction-read-consistency.md](../../../specs/transaction-read-consistency.md)，路线上下文见 [Meros Roadmap](../../roadmap.md)。
> **历史路径与证据注记**：本文保留裁定/验证时点的原始记录；其中 `crates/meros-core/src/*.rs`、`src/*.rs` 等路径属于 M6 前的单 Crate 布局，当前路径映射见 [specs/README.md](../../../specs/README.md#historical-source-path-mapping)；测试数量等时点数字以当时记录为准，当前验证摘要见 [docs/engineering/architecture.md](../../engineering/architecture.md)。


> **状态**：**已批准（维护者，2026-12-14）· Stage B 实现与测试登记已落地**。本文档是工作包 M-001/M-002 的裁决稿，基线 `ec5d3fa`（知识登记 `aa50787`），2026-12-14 起草。批准后已按 §9 登记为 [specs/transaction-read-consistency.md](../../../specs/transaction-read-consistency.md)（C01–C06/R01–R06/B01–B04 语义的唯一权威），并按 §6 处置清单修订受影响条款；本文档保留裁决过程、证据与治理记录，契约语义以 specs 文件为准。
>
> **轮次范围**：按维护者裁决（2026-12-14），A1（Dynamic Scope × Transaction 解析缓存污染）与 A2-REGISTRY-CACHE（注册表变更不失效动态解析缓存）**合并为同一轮语义裁决**——两者同根：动态解析缓存键（Revision）无法完整标识谓词可观察的状态变化。不得处理成两个独立的缓存补丁。本轮同时收录 §3 补充正确性核验的四项边界结论（§4）。
>
> **修订 r2**（2026-12-14，同日）：按维护者审查意见修订——§7 影响面结论撤回重写（store.rs 白盒绝对 Revision 断言两处坐实；`evaluation_is_side_effect_free` 尾段补入迁移清单；lazy_chain 经正文核验移出改写清单）；B03 改为「循环求值依赖不受支持」边界，查询顺序依赖反例已实测坐实（§4 #7）；B04 由「有界退化、正确性保持」改为「契约违约：Store 应废弃或从可信状态恢复」；§1 不变量加调用者契约前提并形式化；§6 处置清单扩充八处；§8/§9 同步更新。冻结规格与 Core 实现在批准前均不修改。
>
> **修订 r3（Stage B 执行记录，2026-12-14）**：实现落地后发现 §7 清单之外的第三处白盒冲突——`store.rs::update_payload_error_priority_is_fixed_and_failures_change_nothing` 中段的成功 `register_type::<Other>` 在 R01 下推进 Revision，与「失败不改变基线」断言纠缠；按既定方法论（相对基线 + 独立绝对增量测试）最小修正，未削弱 R01–R06、未改变方案本身。红先证据：`tests/read_consistency.rs` 实现前实测 17 failed / 8 passed（失败项恰为全部行为变更行），实现后 25/25 全绿；Core 全量 167 通过、Clippy/format/examples/UAH check/scaling-bench 全过。门禁登记见 §10。

---

## 1. 术语四分：提交态 · 事务暂态 · Revision · 缓存有效性

| 术语 | 本裁决定义 |
| --- | --- |
| **已提交状态** | 事务之外可见的状态。其一切有效变化都恰好经过一次 `advance_revision()`（A2 后含成功注册表登记，见 R01/R03/R04）。 |
| **事务暂态** | 事务内已应用、未提交的写入（undo log 覆盖其逆操作）。仅经该事务的 `Deref` 读路径可见（RYOW）；对其他任何读取者不存在。 |
| **Revision** | 已提交状态的有效变化计数器：只在提交产生有效变更、或成功注册表登记时 +1；失败、只读观察、回滚、幂等无变化操作不推进。它回答「已提交状态何时变过」，**不表示事务暂态版本**。 |
| **缓存有效性** | 动态解析缓存条目当其键 revision 等于 Store 当前 revision 时有效；且**事务内一律不读写共享解析缓存**（C02），故缓存有效性只对提交态读取有意义。 |

四者的关系构成本轮裁决的核心不变量，但其前提必须严格限定——**在已提交读取 ∧ 同一 Store Revision ∧ 有效调用者契约之下，可观察查询状态一致**（CommittedRead ∧ SameStoreRevision ∧ ValidCallerContract ⟹ SameObservableQueryState）。此处「状态」指受契约约束的**可观察查询状态**，而非 Store 的全部内部字段、对象身份高水位或缓存自身的物理状态。A1 与 A2 都是该不变量在有效调用者契约域内的破坏实例（机制修复对象）；而 B01（载荷内部可变性）、B02（非确定性谓词）、B03（循环求值依赖）、B04（析构跳过）各自都能在违反调用者契约时破坏保证——它们同属调用者责任/不受支持边界，而非机制修复对象（§3.3、§4）。

## 2. 问题证据（全部实测复现，基线 `ec5d3fa`）

复现工程在仓库外临时 crate（`/tmp/opencode/dynamic-bug-check/`），主库测试不受影响；Stage B 将按 §8 矩阵把场景移入正式测试套件。

### 2.1 A1：事务内冷求值污染已提交缓存

- **机制**：`resolve_dynamic`（`crates/implementations/meros-store-memory/src/dynamic.rs`）按当前 Revision 键控记忆化。事务内**冷**求值把 RYOW 状态（含未提交写入）缓存到已提交 revision 下；回滚不推进 Revision、因而永不清缓存——其后的提交态查询返回幽灵成员（`members()` 报出 `exists()` 为 false 的 id）。
- **镜像面**：缓存**热**时事务内动态查询看不到自己的写入，而其他读取原语看得到——同一 revision 下两种读路径因缓存冷热给出不同答案。
- **证据**：`tests/repro.rs::cold_dynamic_cache_does_not_leak_rolled_back_ids`、`warm_cache_hides_transaction_writes_from_dynamic_queries`（演示式断言固定观测行为，均通过）。现有仓库测试 `crates/meros-core/tests/dynamic_scopes.rs::uncommitted_writes_are_invisible_and_commit_invalidates_once` 只覆盖热路径；冷求值→回滚是未测盲区。
- **最小修复方向**（维护者已定调）：事务内统一 RYOW、直接新鲜求值、隔离已提交共享解析缓存；暂不引入事务级缓存、MVCC 或新公开 API。「仅回滚清缓存」被否决（热缓存面仍不一致）。

### 2.2 A2-REGISTRY-CACHE：注册表变更不失效动态缓存

- **机制**：`register_type` / `register_schema` / `declare_algebra` 均不调用 `advance_revision()`（源码逐函数核对：三个函数体内零次调用），而谓词可经公开的 `Store::schema()` 观察注册表。
- **证据**：`tests/registry_repro.rs::register_schema_change_is_invisible_to_cached_dynamic_scope`——谓词「schema 已注册且载荷为 Num」冷求值缓存空结果 → `register_schema`（Revision 不变）→ 再查询命中陈旧缓存返回 `[]` 而非 `[obj]`（测试按期望行为断言，FAILED 坐实缺陷）。与 A1 互为镜像：A1 多报幽灵成员，本缺陷漏报真实成员。
- **性质判定**：**契约不完备**而非单纯实现 bug——冻结条款「缓存以 Revision 为键、Revision 未变可复用」的键无法完整标识谓词可观察状态。

### 2.3 冻结条款冲突（对读确认）

- `specs/scope-semantics.md` 重解析时机条款：「**未提交事务的写入不属于 Store 状态，不进入动态 Scope 求值**；提交推进 Revision 后统一失效。」——按字面，冷路径也应不可见未提交写入。
- `specs/snapshot-semantics.md` 可见性规则 2：「热缓存条目在 Revision 未变时命中（未提交写入不进入求值）；**冷求值见 RYOW 状态**。」
- 两条对「事务内冷动态求值是否应看到未提交写入」给出**相反要求**。现实现两头各随一头（热符合前者、冷符合后者但污染缓存），回滚后两头俱违反。**Stage A 必须同时处置这两份条款，不能只修实现**；不允许保留互相矛盾的有效契约。

## 3. 新契约

### 3.1 A1 组：事务读一致性（C01–C06）

- **C01 统一 RYOW**：一切事务内查询，包括 Dynamic Scope 求值，统一遵循 RYOW——求值输入为事务当前可见状态（已提交 + 本事务未提交写入），答案必须反映该暂态。冷热缓存之分在事务内不存在。
- **C02 共享缓存隔离**：事务内动态解析不得读取或写入已提交状态的共享解析缓存；每次直接新鲜求值。环守卫（`DynamicResolutionCycle`）继续生效。
- **C03 首版从简**（维护者条件）：第一版事务内动态解析不引入事务级缓存、写入世代、MVCC 或任何新公开 API；性能优化留待真实测量证明必要时另立裁决。
- **C04 回滚不污染**：回滚后原有已提交缓存条目保持有效（其键 revision 未变）；未提交求值结果永不进入共享缓存，故无需任何「回滚清缓存」机制。
- **C05 提交统一失效**：提交产生有效变更时，继续通过现有 `advance_revision()` 机制（整批一次）失效全部共享动态缓存。空提交不推进、不清缓存（既有语义保持）。
- **C06 快照语义对齐**：`tx.snapshot()` 与普通事务查询具有相同读取语义；Revision 始终表示最后提交位置而非暂态版本；快照观察不推进 Revision（snapshot-semantics 规则 4 维持不变）。

### 3.2 A2 组：Revision 覆盖扩展（R01–R06）

维护者裁决（2026-12-14）：**采用扩展 Revision 覆盖范围的方案**，而非仅在注册表变更时单独清理缓存。

- **R01** 首次成功的 `register_type`（新 (T, key) 配对实际写入注册表）推进 Revision +1，并经 `advance_revision()` 失效全部动态缓存。
- **R02** 幂等重复注册不推进：同一 (T, key) 配对再次注册——现 API 为幂等成功路径（`TypeRegistry::register` 对已登记配对返回 `Ok(())`）——不得推进 Revision。冲突路径（同 T 异 key → `TypeConflict`；schema 重注册 → `SchemaExists`；注解重复声明 → `IncompatibleAnnotation`）均为失败，按 R05 不推进。**本条要求 Stage B 实现能区分「实际登记」与「已存在」**（如让内部 register 返回是否新增）。
- **R03** 成功的 `register_schema` 推进 Revision +1。
- **R04** 成功的 `declare_algebra` 推进 Revision +1。
- **R05** 一切失败、只读查询（含 `revision()` 观察）、事务回滚及幂等无变化操作不推进。注册表操作与活动事务在类型层面互斥（三者取 `&mut Store`，而 `Transaction` 独占可变借用），故「回滚不推进」与注册表无交互面；**未来若在事务内开放注册表入口，必须遵循同一规则**。
- **R06** `advance_revision()` 保持为已提交动态缓存的**统一失效入口**；不设第二条失效路径。

### 3.3 边界声明：调用者责任与信任边界（B01–B04）

以下四项经 §4 实测核验后划归契约边界声明，**不属于本轮机制修复范围**（维护者条件：不扩大实现范围）：

- **B01 载荷逻辑不可变性**：两次 `update_payload` 之间，载荷的逻辑内容不得经共享引用改变（禁止内部可变性如 `AtomicU64` 穿透只读访问）。Core 无法在类型层面强制（`T: Any + Send + Sync` 容纳任意内部可变类型），此为**可信 Core 调用者的契约责任**。服务层（L2+）必须仅接受受控领域类型与谓词描述，不允许远程用户注入任意闭包或载荷。
- **B02 谓词纯性与确定性**：`DynamicPredicate` 必须无副作用、对相同可观察状态确定、且终止。类型系统无法表达这些义务（既有测试套件自身以计数谓词作为缓存命中观测工具，证明纯性只能靠约定）。**调用者责任**；服务层不得接受不可信来源的任意闭包。
- **B03 循环求值依赖是不受支持的边界**：支持任意合法的 Scope 成员环（`reachable` 有明确的集合闭包语义），但**不承诺支持循环的 DynamicPredicate 求值依赖**。环守卫只提供递归重入检测，不提供递归方程求解，也不保证任意用户代码终止；谓词调用者必须保证求值依赖具有良定义语义，不得将吞掉 `DynamicResolutionCycle` 后的结果普遍视为确定、有效的数学答案。**实测坐实反例**（§4 #7）：否定互递归 P_A(x)=¬Contains(B,x)、P_B(x)=¬Contains(A,x)，Cycle 错误解释为 false——先查询 A 得 (A=∅, B=全部对象)，先查询 B 得镜像结果：**相同可观察状态、相同谓词定义，集合成员随首次查询顺序变化**，违反 Meros 的基本数学承诺。第一版契约边界：**动态谓词求值依赖必须无环**——这是对实际求值依赖的要求，不要求 Scope 结构为 DAG。不改变 `DynamicPredicate` 公开签名、不引入不动点求解机制；未来确有递归谓词需求时单独裁决。
- **B04 `mem::forget(Transaction)` 是契约违约，不是性能退化**：实测——`forget` 跳过 undo 重放，未提交写入留存且 Revision 不推进，**已破坏事务原子性与提交状态语义**；新鲜求值只能保证读取当前内存中的数据，不能保证这些数据属于合法的已提交状态。边界定义：(i) 跳过 Transaction 析构属调用者契约违约行为，此后 Store 不再具有正常的提交一致性保证，**应当废弃或从可信状态恢复**——不得将已失去提交一致性的 Store 描述为仍然正确，也不得宣称恒新鲜求值能够恢复事务原子性。(ii) Stage B 若采用活动事务运行时标记，必须防止后续 `begin_transaction`/`commit` 静默覆盖遗留标记——静态反例（针对候选实现，**未实测**）：forget 留存写入后重新开启并提交一个空事务，标记被新事务清除，旧 Revision 下的陈旧缓存条目可能重新生效。(iii) 上层可信服务优先使用闭包式事务入口，不向外部调用者暴露任意 Transaction 所有权。(iv) `crates/implementations/meros-store-memory/src/transaction.rs` 模块文档「nothing can bypass the undo log or the abort state」的断言在该路径下为假，须按本节修正表述。本轮不要求重写事务系统或提供完整遗忘恢复机制；但不得对违约状态作出无法兑现的正确性承诺。

## 4. §3 补充核验结果（六项实测 + 分类）

全部于基线 `ec5d3fa` 实测（`/tmp/opencode/dynamic-bug-check/tests/review_round.rs`，六项通过；每项固定观测行为）。**未经实测的反例不在本表出现。**

| # | 测试 | 观测行为 | 分类 | 处置 |
| --- | --- | --- | --- | --- |
| 1 | `interior_mutability_payload_bypasses_revision_and_cache` | 经共享引用改 AtomicU64 载荷：无 `update_payload`、Revision 不变，动态查询命中陈旧缓存返回过期答案 | **调用者责任 + 契约缺口**（非 Core 缺陷） | B01 信任边界声明；服务层限制留待 L2 设计 |
| 2 | `non_deterministic_predicate_flips_across_invalidation` | 捕获可变状态的谓词被类型系统接受；缓存掩盖翻转，失效后同一对象答案改变而无任何相关状态变化 | **调用者责任**（纯性不可强制） | B02 声明；既有测试依赖副作用观测的事实一并记录 |
| 3 | `mutual_recursive_predicates_terminate_when_errors_swallowed` | 互递归谓词在环守卫下终止；吞掉的 Cycle 错误产生确定性空答案 | 终止性成立；**答案语义不受保证**（见 #7） | B03 修订后边界声明 |
| 4 | `mutual_recursive_predicates_panic_when_errors_propagated` | 同 wiring、谓词 unwrap 嵌套查询错误 → panic 携带 `DynamicResolutionCycle`，无栈溢出、无挂起 | 终止性成立；bool 谓词无法传播 Result——语义边界为作者责任 | B03 修订后边界声明 |
| 5 | `forget_transaction_skips_rollback_and_revision_advance` | `mem::forget(tx)` 后写入留存、回滚被跳过、Revision 不推进；Store 随后可用（借用结束） | **调用者契约违约 + 文档/契约缺口**：提交一致性已破坏，非性能退化 | B04：违约状态应废弃/恢复；transaction.rs 文档修正；Stage B 标记设计防静默覆盖遗留标记 |
| 6 | `referenced_relation_instance_blocks_removal` | R2（review_of）绑定关系实例 R1 时，删除 R1 被 `Referenced` 阻断——转交（删旧建新）在历史引用存在时不可行 | **上层领域问题**：Core 行为完全符合冻结契约（object-model 严格阻断条款），非缺陷 | L2 须区分「历史分配记录」与「当前有效责任」（如 supersedes-by-new-instance 模式）；纳入协作 PoC（M-009）场景验证，不改 Core |
| 7 | `negating_mutual_recursion_answers_depend_on_first_query_order`（b03_order，r2 轮实测坐实审查静态反例） | 否定互递归 + Cycle 吞为 false：先查 A 得 (A=∅, B=全部对象)，先查 B 得镜像——相同状态、相同谓词，成员随查询顺序变化；单次运行内缓存锁定答案 | **实测边界行为 / 契约缺口**：循环动态求值依赖缺少良定义语义，违反「相同可观察状态 ⇒ 相同成员」承诺 | B03：循环求值依赖列为不受支持的调用者契约边界（第一版要求无环）；反例移植为仓库内固定测试 |

**分类口径**（维护者指令）：实测缺陷 = A1、A2（§2，机制修复对象）；契约缺口 = A2 的「缓存键不完备」定性、§2.3 条款冲突与 #7 循环求值依赖无良定义语义；调用者责任/违约边界 = #1/#2（B01/B02 声明）、#5（B04——违约后无提交一致性保证，Store 应废弃或恢复）、#3/#4（终止性成立、答案语义为作者责任）；上层领域问题 = #6（L2 设计输入）。**未经实测的反例一律注明「未实测」，不进入已验证结论**（B04(ii) 的标记覆盖反例即属此类，留待 Stage B 实现后实测）。

## 5. 备选方案与否决理由

| 方案 | 正确性 | 成本 | 结论 |
| --- | --- | --- | --- |
| A1：事务内新鲜求值 + 隔离共享缓存 | 完整 RYOW | 低 | **采纳**（C01–C06） |
| A1：事务局部缓存与写入世代 | 完整 RYOW | 中 | 缓议——有性能需求后再裁决（C03） |
| A1：仅回滚时清空缓存 | 热缓存面仍不一致 | 低 | **否决** |
| A1：禁止事务内动态解析 | 一致但损失组合能力 | 低 | **否决** |
| A1：维护独立提交态快照 | 可隔离但引入额外状态 | 高 | **否决** |
| A2：扩展 Revision 覆盖注册表变化（R01–R06） | 缓存键恢复完备 | 低 | **采纳**（维护者裁决 2026-12-14） |
| A2：仅注册表变更时单独清缓存、不动 Revision | 表面一致，但留下第二条失效路径且 `revision()` 观察语义继续失真 | 低 | **否决**（违反 R06 统一入口原则） |
| A2：限制谓词不得观察注册表 | — | — | **不可行**：`Store::schema()` 为公开只读 API，类型层面无法禁止 |
| B03：引入不动点求解 / 递归求值引擎 | 可给循环依赖良定义语义 | 高 | **否决**——第一版将循环动态谓词求值依赖列为不受支持的调用者契约边界（要求无环）；确有递归需求时未来单独裁决 |

## 6. 受影响条款处置清单

批准后按下表登记；**批准前原条款继续有效，本表不产生效力**。不允许保留互相矛盾的有效契约——凡标「被取代」的条款在登记时须显式注明由新裁决接管。

| 位置 | 现行条款（摘引） | 处置 |
| --- | --- | --- |
| `specs/scope-semantics.md` 重解析时机 | 「未提交事务的写入不属于 Store 状态，不进入动态 Scope 求值」 | **被取代**：由 C01/C02 接管（事务内统一 RYOW、共享缓存隔离）；「每次查询对当前 Store 状态求值、缓存以 Revision 为键」主干维持 |
| `specs/scope-semantics.md` 纯只读谓词边界及终止性表述 | 「不得写入、不得分配身份、不得产生副作用」；环守卫相关表述 | **补充**：登记 B02（纯度/确定性为调用者责任，类型系统不可强制）与 B03（循环动态求值依赖不受支持、第一版要求无环；环守卫仅提供重入检测，不保证答案良定义） |
| `specs/scope-semantics.md` 缓存失效边界 | 「一切推进 Revision 的提交使全部动态 Scope 缓存失效；回滚/Drop/失败不推进 Revision，因而不触发失效」 | **修订**：推进 Revision 的事件集合按 R01/R03/R04 扩展（成功注册表登记计入「有效状态变化」）；回滚/失败不推进的表述维持 |
| `specs/snapshot-semantics.md` 可见性规则 2 | 「热缓存条目在 Revision 未变时命中……冷求值见 RYOW 状态」 | **被取代**：由 C01/C06 接管（冷热二分消除）；其引用的测试证据须在 Stage B 同步改写 |
| `specs/snapshot-semantics.md` 裁决 5 衔接点 1 | 「既有契约逐字适用（热命中不重估、冷求值随 RYOW、提交统一失效、回滚/Drop 不失效）。该路径无需补充条款」 | **修订**：「冷求值随 RYOW」与「回滚/Drop 不失效」在事务内语境下由 C01/C02 接管（事务内新鲜求值、不读写共享缓存；Drop 后首个提交态查询重新求值）；提交态路径的「热命中不重估、提交统一失效」维持；「无需补充条款」句随本轮修订失效 |
| `specs/snapshot-semantics.md` 相关验收映射 | 裁决 5 及快照相等性裁决引用的动态观察证据 | **复核**：Stage B 登记时同步核对映射行，涉及事务内动态观察的条目按新契约改写 |
| `specs/object-model.md` 版本（Revision）节；变更原子性节 | 「Revision 只回答『状态何时变过』」；回滚触发与 100% 恢复条款 | **修订**：明确「有效状态变化」涵盖成功注册表登记（R01/R03/R04，元数据变化）；缓存边界引用维持、键语义按 C02/R06；补充 B01 载荷逻辑不可变性的调用者义务与 B04 事务析构保证的适用条件（forget 违约 → Store 应废弃或从可信状态恢复） |
| `specs/query-and-invariants.md` | 不变量清单与 Snapshot Consistency 条目（正文复核：无 Revision/缓存直接断言，L58 为 P0 历史注记） | **补充**（非取代）：登记调用者契约前提（B01–B04）与动态读取不变量；既有条文无需文字修订，增补前提引用即可 |
| `crates/implementations/meros-store-memory/src/transaction.rs` 模块文档 | 「nothing can bypass the undo log or the abort state」 | **修订**（B04）：显式声明 `mem::forget` 为调用者违约边界及其后果（Store 应废弃或恢复），不得作出无法兑现的正确性承诺 |
| `crates/implementations/meros-store-memory/src/dynamic.rs` resolve_dynamic 文档 | 「memoized under the current revision」「a surviving entry always matches the live revision」等每 Revision 求值/缓存保证表述 | **修订**（Stage B 同步）：补充事务内新鲜求值路径与共享缓存隔离语义 |
| `crates/semantics/meros-scope/src/lib.rs` 动态查询文档 | L302–350「resolved (and revision-keyed cached)」「iterates its cached resolution」等说明 | **修订**（Stage B 同步）：区分提交态缓存读取与事务内新鲜求值两种路径 |
| `docs/guides/concepts.md` 面向用户表述 | L78「动态 Scope 按 Revision 记忆化求值结果」、L114「环守卫保证查询终止」 | **修订**（Stage B 同步）：终止性表述限定为递归重入检测；补充循环求值依赖边界与事务内语义说明 |
| `specs/relation-semantics.md`、`specs/provenance-and-derivation.md` | — | **不受影响**（#6 核验确认 Core 删除阻断行为符合既有契约） |

## 7. 影响面审查（含实质性反例检查结论）

按维护者指令审查 A2 方案对现有公开契约、Revision 测试、注册表及快照语义的影响：

- **公开 API**：零签名变更。可观察变化仅一处——`register_type`/`register_schema`/`declare_algebra` 成功后 `revision()` +1（行为变化，Stage B 更新三处文档注释与 `revision()` 的「effective state changes」表述）。
- **既有断言冲突（r1 结论撤回，正文级重审修正）**：r1 曾声称「全仓核对无任何测试把注册路径与非推进断言绑定、A2 不引入既有断言冲突」——**该结论有误**。逐函数正文核对坐实 store.rs 白盒两个测试存在绝对 Revision 断言，在 R01/R03 下必然失败：① `every_successful_write_advances_the_revision_by_one`（L1060–1074 依次断言 1…6；注册表两接口先行 +2 后整体偏移）；② `failed_writes_never_advance_the_revision`（L1085 首插后 ==1 → 应为 3；L1122 末尾 ==2 → 应为 4）。`revision_starts_at_zero_and_observation_never_advances` 不受影响（无注册步骤，仍为 0）。修正方式：数据写入测试改为相对基线断言（`before + 1` 模式）；三个注册接口新增独立的绝对增量与幂等重复不推进测试。**不得为了保持旧测试通过而削弱 R01–R06。**
- **A1 侧断言改写清单（正文重审修正版）**：① `dynamic_scopes.rs::uncommitted_writes_are_invisible_and_commit_invalidates_once`——事务内热缓存不可见性断言及其文档注释与 C01 直接矛盾，须改写；② `dynamic_scopes.rs::evaluation_is_side_effect_free` **尾段**（r1 遗漏，本轮补入）——其「事务 Drop 后仍命中共享缓存」断言（hits 计数不变）与 C02 直接矛盾；新行为应为：事务内冷求值新鲜执行、不建立共享缓存 → Drop 后首个提交态查询重新求值并建立缓存 → 第二次命中；③ `snapshot_composition.rs::lazy_chain_dynamic_observation_follows_existing_cache_contract` **移出改写清单**（r1 依测试名误判）——正文核验其仅经 `store.snapshot()` 锚点测提交态观察、全程无 `begin_transaction`，热缓存断言在新契约下依然正确，**保留**；另需新增事务快照的动态观察测试。其余触及动态解析的文件（`provenance.rs` 仅来源标记、`dynamic.rs` 白盒 memoization 测试仅提交态）经正文排查均无需迁移。
- **方法论修正**：影响面判断一律以测试正文与谓词调用计数断言为准，不得依测试名或 grep 行推断——r1 的 lazy_chain 误判与绝对断言遗漏均源于此，已按审查意见纠正。
- **注册表面**：注册为低频 setup 期操作；每次成功登记全量失效缓存是保守且正确的选择，性能影响可忽略。R02 要求实现区分「实际登记」与「已存在」（幂等 Ok 不推进）。
- **快照语义**：规则 4（观察不推进）维持；登记表前后取得的 `StoreSnapshot` 锚点 Revision 不同——与扩展后的「状态变过」语义一致，非反例。snapshot-semantics L38「零重叠声明」（事务读路径保持 Deref + undo log、快照不参与提交机器）与 C02 兼容：隔离只作用于解析缓存，不触碰读取路径结构。
- **实质性反例检查**（四类，逐一排查）：(i) Revision 溢出——`checked_add(1)` 至 `u64::MAX` panic，注册仅添边际增量，非实质风险；(ii) 快照锚点语义——一致性变化而非破坏；(iii) 固定绝对 revision 数值的测试——**坐实两处白盒断言**（见上条，修正方式已定），集成测试层未发现其余绝对断言；(iv) 与 `add_member`/`remove_member`「幂等无变化不推进」既有先例——R02/R05 与之同构，模式一致。**结论：除已列明的两处白盒断言修正外，未发现动摇 A1/A2 方案本身的实质性反例。** Stage B 实现中若出现新证据，必须回到本文档修订并重新提请裁决，不得静默改变方案。
- **Stage B 执行中的影响面补充（r3）**：全量测试暴露第三处白盒冲突——`store.rs::update_payload_error_priority_is_fixed_and_failures_change_nothing` 中段为构造 `TypeMismatch` 而成功注册第二个类型（R01 下推进 Revision），其「一切失败后 revision 不变」的绝对基线断言随之偏移。处置与既定方法论一致：基线改相对（`before + 1`，注明唯一一次推进来自 setup 注册）。该冲突与已列两处同属「绝对断言绑定注册路径」类别，不动摇方案本身，无需重新裁决；登记于此保持影响面记录完整。

## 8. 验收矩阵（Stage B 红先测试清单）

**A1 组**（源自 SAD §12.1，按 C01–C06 调整）：

| # | 场景 | 必须满足 |
| --- | --- | --- |
| A1-1 | 冷缓存 + 事务内插入 + Drop 回滚 | 提交态查询无幽灵成员（§2.1 反例转红先回归） |
| A1-2 | 热缓存 + 事务内插入 | 事务内动态查询**能**看到新对象（改写旧断言①） |
| A1-3 | 热缓存 + 事务内删除/移除成员 | 事务内不再看到被删对象 |
| A1-4 | 载荷替换后求值 | 谓词正确反映当前暂态载荷 |
| A1-5 | 同一事务连续「修改→查询」 | 每次查询反映对应暂态 |
| A1-6 | 显式 `rollback()` 后继续写入再回滚 | 不污染共享缓存；提交态答案不变 |
| A1-7 | panic unwind（事务内冷求值后） | 状态与缓存正确恢复，无泄漏 |
| A1-8 | 中止态事务（首错后）查询与提交 | 不产生已提交缓存污染 |
| A1-9 | `tx.snapshot()` 动态观察 | 与其他事务查询一致（C06）；**新增**事务快照测试——现有提交态快照测试 lazy_chain 保留、不迁移（§7 清单③） |
| A1-10 | Dynamic Scope 嵌套解析 | 无共享缓存泄漏，环守卫有效（含 §4 #3/#4 互递归边界移植） |
| A1-11 | 事务内创建动态 Scope 后回滚 | 不保留无效缓存记录；id 不回退复用契约不变 |
| A1-12 | 空事务、幂等写入提交 | Revision 契约不变（不推进、不清缓存） |
| A1-13 | 事务内冷求值 + Drop（事务内无写入） | 不建立共享缓存；Drop 后首个提交态查询重新求值并建缓存、第二次命中（`evaluation_is_side_effect_free` 尾段改写，§7 清单②） |

**A2 组**：

| # | 场景 | 必须满足 |
| --- | --- | --- |
| A2-1 | 首次 `register_type` / `register_schema` / `declare_algebra` 成功 | Revision +1，全部动态缓存失效（§2.2 反例转红先回归） |
| A2-2 | 同 (T, key) 幂等重复注册 | Ok 且**不推进**、不清缓存 |
| A2-3 | 冲突/失败路径（TypeConflict、SchemaExists、IncompatibleAnnotation、空键等） | Err 且不推进行为不变 |
| A2-4 | 只读观察（`revision()`、`schema()`、查询） | 不推进 |
| A2-5 | 注册表变更前后快照锚点 | Revision 不同、语义一致；快照观察本身不推进 |
| A2-6 | 既有白盒断言迁移 | `every_successful_write_advances_the_revision_by_one`、`failed_writes_never_advance_the_revision` 改相对基线后通过；三个注册接口另有独立绝对增量断言（首次成功各 +1）全绿 |

**边界固定组**（§4 七项测试移植为仓库内契约测试或文档证据，按各自分类口径标注；其中 #7 顺序依赖反例固定「循环求值依赖不受支持」语义，#5 forget 反例固定违约行为——违约状态无提交一致性保证、Store 应废弃或恢复）。

## 9. Stage B 实现缺口（批准后执行，先红后绿）

- `crates/implementations/meros-store-memory/src/dynamic.rs`：`resolve_dynamic` 增加事务模式路径——新鲜求值、不读写共享缓存、环守卫保留；事务内标记方案实现并满足 B04 约束：防止后续 `begin_transaction`/`commit` 静默覆盖遗留标记，违约状态不作正确性承诺（标记覆盖反例在 Stage B 实现后实测验证）。
- `crates/implementations/meros-store-memory/src/store.rs`：三个注册方法成功后调用 `advance_revision()`；R02 按审查建议实现——内部注册接口改返 `Result<bool>`（Ok(true)=实际新增 / Ok(false)=已存在相同注册 / Err=失败），外层 `Store::register_type()` 等公开签名不变、仅在实际新增时推进；更新 `revision()` 与注册方法文档注释。
- `crates/implementations/meros-store-memory/src/transaction.rs`：模块文档按 B04 修正 forget 边界断言（违约 → Store 应废弃或从可信状态恢复）；与标记方案协同（Drop/commit/rollback/panic unwind 全生命周期正确结束事务状态）。
- `tests/`：先落 §8 矩阵的红先回归测试（含 §7 清单①②改写、lazy_chain 保留确认、store.rs 白盒绝对断言相对化），再实现修复转绿。
- 文档同步（Stage B 同批，按 §6 清单）：`dynamic.rs` resolve 文档、`scope.rs` 动态查询说明、`concepts.md` L78/L114 面向用户表述。
- 登记动作：新增 `specs/transaction-read-consistency.md`；按 §6 修订 scope-semantics / snapshot-semantics / object-model 条款与 transaction.rs 文档；更新知识库、上下文导航与检查注册表状态。
- 规模判断：**小规模源码修复、大语义影响**——作为独立工作包（M-001/M-002）先行完成合并，不与持久化或 derive() 交叉。

## 10. 治理：批准流程与 SRS/SAD 采纳立场登记

- **批准流程**：维护者批准本文档 → 按 §6/§9 登记 specs/ 并进入 Stage B（先红后绿）→ 全量相关验证 + UAH check → 知识导航状态更新。Stage A/B 是单项语义裁决的生命周期，与产品发展阶段 A–F 字母区分，二者不混用。
- **SRS/SAD 采纳立场**（维护者裁决 2026-12-14，随本稿登记）：接受总体架构方向、L1–L4 边界、动态反馈闭环、Actor 领域语义、按需规划与双场景驱动；单所有者协调器、SQLite、完整状态快照优先等**仅作为首版候选实现，不冻结为永久架构要求**；性能阈值、物理分包与具体协议仍需真实实验。暂不新增生产级上层 crate，不启动完整 Runtime、Compiler、DSL 或 GUI。
- **后续工作包顺序**（维护者既定）：本轮（M-001/M-002）→ derive() 收尾（M-007）、Codec 裁决（M-008）、协作 PoC（M-009，含 §4 #6 的历史/当前分配场景区分验证）。各工作包保持独立，不再开展全局架构重设计。
- **收敛门禁（P1-R1，审查建议随 r2 登记）**：本轮退出条件八项——①修正 Revision 测试影响范围、②补全 A1 旧测试迁移清单、③明确 B03 动态求值依赖边界、④修正 B04 事务遗忘后的保证、⑤登记全部被替代的冻结条款（以上五项由 r2 修订完成）；⑥维护者批准修订后裁决稿——**已确认（2026-12-14，r2 全文批准）**；⑦Stage B 回归测试先红后绿——**已完成：`tests/read_consistency.rs` 实现前实测 17 failed / 8 passed（失败项恰为全部行为变更行），实现后 25/25 全绿**；⑧Core 全量相关测试与 UAH check 通过——**已完成：`cargo test -p meros-core` 167 通过 / 0 失败，format、clippy（-D warnings）、example-poc、example-tour、UAH check 全部通过，scaling-bench release 实测摊销比率 build 0.77x / query 1.02x / rollback 1.13x（10k/1k，无超线性回归）**。八项门禁全部通过；按原定路线进入 derive() 收尾、Codec 裁决和协作 PoC，**不再追加与本轮状态一致性无关的设计需求**，不开展新一轮全局架构重设计。
- **维护者复核结案（2026-12-14）**：P1-R1 获维护者接受结案——不再停留于反复审查；两项测试问题（`panics()` 改纯 `catch_unwind`、`marker_forgotten` 只固定契约、违约残留结果改引 §4 #5 为边界证据）随工程清理单独提交（`3a1f91b`）。按既定顺序 M-007 derive() 立即启动，其后 M-008 Codec 裁决、M-009 协作 PoC。
