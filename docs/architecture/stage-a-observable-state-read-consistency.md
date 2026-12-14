# Stage A 裁决稿：可观察状态与事务读一致性（Observable State & Transaction Read Consistency）

> **状态**：**提议稿 · 待维护者批准 · 未登记 specs/**。本文档是工作包 M-001 的裁决稿，基线 `ec5d3fa`（知识登记 `aa50787`），2026-12-14 起草。批准后登记为 `specs/transaction-read-consistency.md`，并按 §6 处置清单修订受影响条款；批准前本文全部内容仅为提议，不构成要求（与 [Runtime 演进规则](../../.agents/rules/runtime.md) 的「演进提案不构成要求，冻结契约优先」护栏一致）。
>
> **轮次范围**：按维护者裁决（2026-12-14），A1（Dynamic Scope × Transaction 解析缓存污染）与 A2-REGISTRY-CACHE（注册表变更不失效动态解析缓存）**合并为同一轮语义裁决**——两者同根：动态解析缓存键（Revision）无法完整标识谓词可观察的状态变化。不得处理成两个独立的缓存补丁。本轮同时收录 §3 补充正确性核验的四项边界结论（§4）。

---

## 1. 术语四分：提交态 · 事务暂态 · Revision · 缓存有效性

| 术语 | 本裁决定义 |
| --- | --- |
| **已提交状态** | 事务之外可见的状态。其一切有效变化都恰好经过一次 `advance_revision()`（A2 后含成功注册表登记，见 R01/R03/R04）。 |
| **事务暂态** | 事务内已应用、未提交的写入（undo log 覆盖其逆操作）。仅经该事务的 `Deref` 读路径可见（RYOW）；对其他任何读取者不存在。 |
| **Revision** | 已提交状态的有效变化计数器：只在提交产生有效变更、或成功注册表登记时 +1；失败、只读观察、回滚、幂等无变化操作不推进。它回答「已提交状态何时变过」，**不表示事务暂态版本**。 |
| **缓存有效性** | 动态解析缓存条目当其键 revision 等于 Store 当前 revision 时有效；且**事务内一律不读写共享解析缓存**（C02），故缓存有效性只对提交态读取有意义。 |

四者的关系即本轮裁决的核心不变量：**谓词可观察的状态变化，恰好且必然地体现为 Revision 推进或事务暂态本身，二者之外不存在第三种被缓存掩盖的变化来源。** A1 与 A2 都是该不变量的破坏实例；§4 的 B01（载荷内部可变性）是唯一的例外来源，且被划归调用者责任而非机制修复对象。

## 2. 问题证据（全部实测复现，基线 `ec5d3fa`）

复现工程在仓库外临时 crate（`/tmp/opencode/dynamic-bug-check/`），主库测试不受影响；Stage B 将按 §8 矩阵把场景移入正式测试套件。

### 2.1 A1：事务内冷求值污染已提交缓存

- **机制**：`resolve_dynamic`（`src/dynamic.rs`）按当前 Revision 键控记忆化。事务内**冷**求值把 RYOW 状态（含未提交写入）缓存到已提交 revision 下；回滚不推进 Revision、因而永不清缓存——其后的提交态查询返回幽灵成员（`members()` 报出 `exists()` 为 false 的 id）。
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
- **B03 嵌套动态查询的错误处理**：环守卫保证互递归终止（实测，§4）；但 `bool` 谓词无法向上传播 `Result`——嵌套 `members()` 返回的 `Err(DynamicResolutionCycle)` 只能被吞掉（确定性但可能错误的答案）或引发 panic。**谓词作者责任**处理该边界；Core 不改变此语义。
- **B04 `mem::forget(Transaction)` 滥用边界**：`forget` 跳过 Drop → undo log 永不重放，写入留存而 Revision 不推进（实测）。此为调用者滥用，但 `src/transaction.rs` 模块文档「nothing can bypass the undo log or the abort state」的断言在该路径下为假，须按本节修正表述。**对 Stage B 设计的约束**：事务内标记若采用运行时标志，forget 后标志卡死的效果必须有界且安全——后续解析退化为恒新鲜求值（正确性保持、缓存失效），绝不可产生错误的提交态答案。

## 4. §3 补充核验结果（六项实测 + 分类）

全部于基线 `ec5d3fa` 实测（`/tmp/opencode/dynamic-bug-check/tests/review_round.rs`，六项通过；每项固定观测行为）。**未经实测的反例不在本表出现。**

| # | 测试 | 观测行为 | 分类 | 处置 |
| --- | --- | --- | --- | --- |
| 1 | `interior_mutability_payload_bypasses_revision_and_cache` | 经共享引用改 AtomicU64 载荷：无 `update_payload`、Revision 不变，动态查询命中陈旧缓存返回过期答案 | **调用者责任 + 契约缺口**（非 Core 缺陷） | B01 信任边界声明；服务层限制留待 L2 设计 |
| 2 | `non_deterministic_predicate_flips_across_invalidation` | 捕获可变状态的谓词被类型系统接受；缓存掩盖翻转，失效后同一对象答案改变而无任何相关状态变化 | **调用者责任**（纯性不可强制） | B02 声明；既有测试依赖副作用观测的事实一并记录 |
| 3 | `mutual_recursive_predicates_terminate_when_errors_swallowed` | 互递归谓词在环守卫下终止；吞掉的 Cycle 错误产生确定性空答案 | **符合契约（终止性保证）**；错误语义为作者责任 | B03 声明 |
| 4 | `mutual_recursive_predicates_panic_when_errors_propagated` | 同 wiring、谓词 unwrap 嵌套查询错误 → panic 携带 `DynamicResolutionCycle`，无栈溢出、无挂起 | 同上 | B03 声明 |
| 5 | `forget_transaction_skips_rollback_and_revision_advance` | `mem::forget(tx)` 后写入留存、回滚被跳过、Revision 不推进；Store 随后可用（借用结束） | **调用者滥用 + 文档/契约缺口** | B04：修正 transaction.rs 文档断言；Stage B 标记设计须保证后果有界 |
| 6 | `referenced_relation_instance_blocks_removal` | R2（review_of）绑定关系实例 R1 时，删除 R1 被 `Referenced` 阻断——转交（删旧建新）在历史引用存在时不可行 | **上层领域问题**：Core 行为完全符合冻结契约（object-model 严格阻断条款），非缺陷 | L2 须区分「历史分配记录」与「当前有效责任」（如 supersedes-by-new-instance 模式）；纳入协作 PoC（M-009）场景验证，不改 Core |

**分类口径**（维护者指令）：实测缺陷 = A1、A2（§2，机制修复对象）；契约缺陷 = A2 的「缓存键不完备」定性及 §2.3 条款冲突；调用者责任 = #1/#2/#5（B01/B02/B04 声明，不设 Core 机制）；上层领域问题 = #6（L2 设计输入）。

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

## 6. 受影响条款处置清单

批准后按下表登记；**批准前原条款继续有效，本表不产生效力**。不允许保留互相矛盾的有效契约——凡标「被取代」的条款在登记时须显式注明由新裁决接管。

| 位置 | 现行条款（摘引） | 处置 |
| --- | --- | --- |
| `specs/scope-semantics.md` 重解析时机 | 「未提交事务的写入不属于 Store 状态，不进入动态 Scope 求值」 | **被取代**：由 C01/C02 接管（事务内统一 RYOW、共享缓存隔离）；「每次查询对当前 Store 状态求值、缓存以 Revision 为键」主干维持 |
| `specs/scope-semantics.md` 缓存失效边界 | 「一切推进 Revision 的提交使全部动态 Scope 缓存失效；回滚/Drop/失败不推进 Revision，因而不触发失效」 | **修订**：推进 Revision 的事件集合按 R01/R03/R04 扩展（成功注册表登记计入「有效状态变化」）；回滚/失败不推进的表述维持 |
| `specs/snapshot-semantics.md` 可见性规则 2 | 「热缓存条目在 Revision 未变时命中……冷求值见 RYOW 状态」 | **被取代**：由 C01/C06 接管（冷热二分消除）；其引用的测试证据须在 Stage B 同步改写 |
| `specs/object-model.md` 版本（Revision）节 | 「Revision 只回答『状态何时变过』」；「动态 Scope 的缓存失效以 Revision 为边界」 | **修订**：明确「有效状态变化」涵盖成功注册表登记（元数据变化）；缓存边界引用维持、键语义按 C02/R06 |
| `specs/query-and-invariants.md` | 无 Revision/缓存直接断言（唯一命中 L58 为 P0 历史注记） | **不受影响**，无需修订；不变量清单如涉动态查询表述，Stage B 登记时复核 |
| `src/transaction.rs` 模块文档 | 「nothing can bypass the undo log or the abort state」 | **修订**（B04）：显式声明 `mem::forget` 为调用者滥用边界及其有界后果 |
| `specs/relation-semantics.md`、`specs/provenance-and-derivation.md` | — | **不受影响**（#6 核验确认 Core 删除阻断行为符合既有契约） |

## 7. 影响面审查（含实质性反例检查结论）

按维护者指令审查 A2 方案对现有公开契约、Revision 测试、注册表及快照语义的影响：

- **公开 API**：零签名变更。可观察变化仅一处——`register_type`/`register_schema`/`declare_algebra` 成功后 `revision()` +1（行为变化，Stage B 更新三处文档注释与 `revision()` 的「effective state changes」表述）。
- **现有测试冲突**：全仓核对无任何测试把注册路径与非推进断言绑定（`contracts.rs` 零 revision 引用；`dynamic_scopes.rs`/`transaction.rs`/`snapshot_composition.rs` 及 store.rs 白盒单测的 Revision 断言全部针对数据写路径）。**A2 不引入既有断言冲突。**
- **须按新裁决改写的旧断言**（A1 侧，Stage B 红先工作的一部分）：① `dynamic_scopes.rs::uncommitted_writes_are_invisible_and_commit_invalidates_once`——事务内热缓存不可见性断言及其文档注释与 C01 直接矛盾；② `snapshot_composition.rs::lazy_chain_dynamic_observation_follows_existing_cache_contract`——「同 Revision 热缓存命中（谓词计数不变）」断言固定了将被消除的冷热二分。两处必须依据新裁决改写，不得只增新测试而保留矛盾旧测试。
- **注册表面**：注册为低频 setup 期操作；每次成功登记全量失效缓存是保守且正确的选择，性能影响可忽略。R02 要求实现区分「实际登记」与「已存在」（幂等 Ok 不推进）。
- **快照语义**：规则 4（观察不推进）维持；登记表前后取得的 `StoreSnapshot` 锚点 Revision 不同——与扩展后的「状态变过」语义一致，非反例。snapshot-semantics L38「零重叠声明」（事务读路径保持 Deref + undo log、快照不参与提交机器）与 C02 兼容：隔离只作用于解析缓存，不触碰读取路径结构。
- **实质性反例检查**（四类，逐一排查）：(i) Revision 溢出——`checked_add(1)` 至 `u64::MAX` panic，注册仅添边际增量，非实质风险；(ii) 快照锚点语义——一致性变化而非破坏；(iii) 固定绝对 revision 数值的测试——未发现；(iv) 与 `add_member`/`remove_member`「幂等无变化不推进」既有先例——R02/R05 与之同构，模式一致。**结论：未发现实质性反例。** Stage B 实现中若出现新证据，必须回到本文档修订并重新提请裁决，不得静默改变方案。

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
| A1-9 | `tx.snapshot()` 动态观察 | 与其他事务查询一致（C06；改写旧断言②的冷热二分部分） |
| A1-10 | Dynamic Scope 嵌套解析 | 无共享缓存泄漏，环守卫有效（含 §4 #3/#4 互递归边界移植） |
| A1-11 | 事务内创建动态 Scope 后回滚 | 不保留无效缓存记录；id 不回退复用契约不变 |
| A1-12 | 空事务、幂等写入提交 | Revision 契约不变（不推进、不清缓存） |

**A2 组**：

| # | 场景 | 必须满足 |
| --- | --- | --- |
| A2-1 | 首次 `register_type` / `register_schema` / `declare_algebra` 成功 | Revision +1，全部动态缓存失效（§2.2 反例转红先回归） |
| A2-2 | 同 (T, key) 幂等重复注册 | Ok 且**不推进**、不清缓存 |
| A2-3 | 冲突/失败路径（TypeConflict、SchemaExists、IncompatibleAnnotation、空键等） | Err 且不推进行为不变 |
| A2-4 | 只读观察（`revision()`、`schema()`、查询） | 不推进 |
| A2-5 | 注册表变更前后快照锚点 | Revision 不同、语义一致；快照观察本身不推进 |

**边界固定组**（§4 六项测试移植为仓库内契约测试或文档证据，按各自分类口径标注）。

## 9. Stage B 实现缺口（批准后执行，先红后绿）

- `src/dynamic.rs`：`resolve_dynamic` 增加事务模式路径——新鲜求值、不读写共享缓存、环守卫保留；事务内标记方案实现并满足 B04 有界后果约束。
- `src/store.rs`：三个注册方法成功后调用 `advance_revision()`；R02 需要内部 register 区分「实际登记/已存在」；更新 `revision()` 与注册方法文档注释。
- `src/transaction.rs`：模块文档按 B04 修正 forget 边界断言；与标记方案协同（Drop/commit/rollback/panic unwind 全生命周期正确结束事务状态）。
- `tests/`：先落 §8 矩阵的红先回归测试（含旧断言①②改写），再实现修复转绿。
- 登记动作：新增 `specs/transaction-read-consistency.md`；按 §6 修订 scope-semantics / snapshot-semantics / object-model 条款与 transaction.rs 文档；更新知识库、上下文导航与检查注册表状态。
- 规模判断：**小规模源码修复、大语义影响**——作为独立工作包（M-001/M-002）先行完成合并，不与持久化或 derive() 交叉。

## 10. 治理：批准流程与 SRS/SAD 采纳立场登记

- **批准流程**：维护者批准本文档 → 按 §6/§9 登记 specs/ 并进入 Stage B（先红后绿）→ 全量相关验证 + UAH check → 知识导航状态更新。Stage A/B 是单项语义裁决的生命周期，与产品发展阶段 A–F 字母区分，二者不混用。
- **SRS/SAD 采纳立场**（维护者裁决 2026-12-14，随本稿登记）：接受总体架构方向、L1–L4 边界、动态反馈闭环、Actor 领域语义、按需规划与双场景驱动；单所有者协调器、SQLite、完整状态快照优先等**仅作为首版候选实现，不冻结为永久架构要求**；性能阈值、物理分包与具体协议仍需真实实验。暂不新增生产级上层 crate，不启动完整 Runtime、Compiler、DSL 或 GUI。
- **后续工作包顺序**（维护者既定）：本轮（M-001/M-002）→ derive() 收尾（M-007）、Codec 裁决（M-008）、协作 PoC（M-009，含 §4 #6 的历史/当前分配场景区分验证）。各工作包保持独立，不再开展全局架构重设计。