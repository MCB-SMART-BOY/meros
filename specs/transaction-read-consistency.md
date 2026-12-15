# 可观察状态与事务读一致性

状态：**语义裁决已冻结（Stage A，维护者批准 2026-12-14）；Stage B 实现与测试登记已落地**。本文件是「可观察状态与事务读一致性」裁决（C01–C06 / R01–R06 / B01–B04）语义的唯一权威，裁决过程、备选方案与否决理由见 [stage-a-observable-state-read-consistency](../docs/architecture/stage-a-observable-state-read-consistency.md)（工作包 M-001/M-002）。实现载体：`src/{store,transaction,dynamic,types}.rs`；验收测试 `tests/read_consistency.rs`（25 项，逐行映射裁决稿 §8 矩阵）。基线 `ba37d0c`。

本文件与既有四份契约的关系：[scope-semantics](scope-semantics.md)「Dynamic Scope 边界契约」的重解析时机/纯只读谓词边界/缓存失效边界三条已按本轮修订（文内注记）；[snapshot-semantics](snapshot-semantics.md) 可见性规则 2 与裁决 5 衔接点 1 同步修订；[object-model](object-model.md)「版本」节推进规则扩展、「变更原子性」节补 B04 适用条件；[query-and-invariants](query-and-invariants.md) 增补不变量行与调用者契约前提注记。relation-semantics 与 provenance-and-derivation 不受影响（裁决稿 §6 核验）。

## 1. 术语四分与核心不变量

| 术语 | 定义（冻结） |
| --- | --- |
| **已提交状态** | 事务之外可见的状态。其一切有效变化都恰好经过一次 `advance_revision()`（含成功注册表登记，见 R01/R03/R04）。 |
| **事务暂态** | 事务内已应用、未提交的写入（undo log 覆盖其逆操作）。仅经该事务的读路径可见（RYOW）；对其他任何读取者不存在。 |
| **Revision** | 已提交状态的有效变化计数器：只在提交产生有效变更、或首次成功的注册表登记时 +1；失败、只读观察、回滚、幂等无变化操作不推进。它回答「已提交状态何时变过」，**不表示事务暂态版本**。 |
| **缓存有效性** | 动态解析缓存条目当其键 revision 等于 Store 当前 revision 时有效；且**活动事务内一律不读写共享解析缓存**（C02），故缓存有效性只对提交态读取有意义。 |

**核心不变量（冻结）**：在已提交读取 ∧ 同一 Store Revision ∧ 有效调用者契约之下，可观察查询状态一致——CommittedRead ∧ SameStoreRevision ∧ ValidCallerContract ⟹ SameObservableQueryState。「状态」指受契约约束的**可观察查询状态**，而非 Store 的全部内部字段、对象身份高水位或缓存自身的物理状态。

## 2. A1 组：事务读一致性（C01–C06）

- **C01 统一 RYOW**：一切事务内查询，包括 Dynamic Scope 求值，统一遵循 RYOW——求值输入为事务当前可见状态（已提交 + 本事务未提交写入），答案必须反映该暂态。冷热缓存之分在事务内不存在。（取代 scope-semantics 原「未提交事务的写入……不进入动态 Scope 求值」与 snapshot-semantics 原「冷求值见 RYOW 状态」的冲突二分。）
- **C02 共享缓存隔离**：活动事务内动态解析不得读取或写入已提交状态的共享解析缓存；每次直接新鲜求值。环守卫（`DynamicResolutionCycle`）继续生效。实现为 `Store::transaction_active` 标记对 `resolve_dynamic` 的双向绕过——不引入事务级缓存键，Revision 仍是唯一缓存键。
- **C03 首版从简**：第一版事务内动态解析不引入事务级缓存、写入世代、MVCC 或任何新公开 API；性能优化留待真实测量证明必要时另立裁决。
- **C04 回滚不污染**：回滚后原有已提交缓存条目保持有效（其键 revision 未变）——旁路不是逐出；未提交求值结果永不进入共享缓存，故无需任何「回滚清缓存」机制。仅当某 scope 原本未建缓存时，事务结束后的首个提交态查询才重新求值并建立缓存。
- **C05 提交统一失效**：提交产生有效变更时，继续通过现有 `advance_revision()` 机制（整批一次）失效全部共享动态缓存。空提交不推进、不清缓存（既有语义保持）。
- **C06 快照语义对齐**：`tx.snapshot()` 与普通事务查询具有相同读取语义；Revision 始终表示最后提交位置而非暂态版本；快照观察不推进 Revision（snapshot-semantics 规则 4 维持不变）。

## 3. A2 组：Revision 覆盖扩展（R01–R06）

- **R01** 首次成功的 `register_type`（新 (T, key) 配对实际写入注册表）推进 Revision +1，并经 `advance_revision()` 失效全部动态缓存。
- **R02** 幂等重复注册不推进：同一 (T, key) 配对再次注册为幂等成功路径，不得推进 Revision、不清缓存。实现以内部 `TypeRegistry::register` 返回 `Result<bool>`（Ok(true)=实际新增 / Ok(false)=已存在相同注册）区分；公开签名不变。冲突路径（同 T 异 key → `TypeConflict`；key 被另一类型占用 → `KeyConflict`；schema 重注册 → `SchemaExists`；注解重复声明 → `IncompatibleAnnotation`）均为失败，按 R05 不推进。
- **R03** 成功的 `register_schema` 推进 Revision +1（重复键被拒绝，不存在幂等成功路径——每次成功即新增）。
- **R04** 成功的 `declare_algebra` 推进 Revision +1（已注记 schema 被拒绝，每次成功即首个注解）。
- **R05** 一切失败、只读查询（含 `revision()` 观察）、事务回滚及幂等无变化操作不推进。注册表操作与活动事务在类型层面互斥（三者取 `&mut Store`，而 `Transaction` 独占可变借用）；未来若在事务内开放注册表入口，必须遵循同一规则。
- **R06** `advance_revision()` 保持为已提交动态缓存的**统一失效入口**；不设第二条失效路径。

## 4. B 组：调用者契约边界（B01–B04）

以下四项是**信任边界声明**，不属于机制修复范围：违反任一项时第 1 节不变量在调用者责任层面失效。实测反例与分类证据见裁决稿 §3.3/§4；其中的具体错误结果属历史边界证据，**不冻结为长期公开行为**。

- **B01 载荷逻辑不可变性**：两次 `update_payload` 之间，载荷的逻辑内容不得经共享引用改变（禁止内部可变性如 `AtomicU64` 穿透只读访问）。Core 无法在类型层面强制（`T: Any + Send + Sync` 容纳任意内部可变类型），此为可信 Core 调用者的契约责任。服务层（L2+）必须仅接受受控领域类型与谓词描述，不允许远程用户注入任意闭包或载荷。
- **B02 谓词纯性与确定性**：`DynamicPredicate` 必须无副作用、对相同可观察状态确定、且终止。类型系统无法表达这些义务；调用者责任，服务层不得接受不可信来源的任意闭包。查询可在事务内*触发*求值（C01 新鲜求值分支），但谓词依旧不能写入或加入事务。
- **B03 循环求值依赖是不受支持的边界**：支持任意合法的 Scope 成员环（`reachable` 有明确的集合闭包语义），但不承诺支持循环的 DynamicPredicate 求值依赖。环守卫只提供递归重入检测与终止性，不提供递归方程求解，不保证任意用户代码终止，也不保证循环谓词答案良定义或确定。**第一版契约边界：动态谓词求值依赖必须无环**——这是对实际求值依赖的要求，不要求 Scope 结构为 DAG。吞掉 `DynamicResolutionCycle` 后的结果不得普遍视为有效数学答案。不改变公开签名、不引入不动点求解机制；未来确有递归谓词需求时单独裁决。
- **B04 `mem::forget(Transaction)` 是契约违约，不是性能退化**：(i) `forget` 跳过 Drop——undo log 永不重放，未提交写入留存且 Revision 不推进，Store 失去提交一致性保证，**应当废弃或从可信状态恢复**；它仍可只读使用，但任何正确性承诺都不覆盖违约状态（新鲜求值只能读到当前内存中的数据，不能恢复事务原子性）。(ii) 活动事务标记有完整生命周期：begin 置位，commit / 失败 commit / panic 展开 / 普通 Drop 释放；显式 `rollback()` 不提前释放（句柄保持可用）。遗留标记存在期间 `begin_transaction` 被硬检查拒绝（release 构建同样生效），绝不静默覆盖。(iii) 上层可信服务优先使用闭包式事务入口，不向外部调用者暴露任意 Transaction 所有权。

## 5. 活动事务标记（实现契约）

- `Store::transaction_active: bool`：`Transaction::new` 置位；发现遗留标记即 panic（B04 消息：违约 Store 应废弃或从可信状态恢复），该检查在所有构建配置生效，不是 debug-only 断言。
- `Transaction::drop` 无条件释放标记——commit、失败 commit、panic 展开与普通 drop 均经此路径；显式 `rollback()` 不释放（句柄仍可用）。
- 标记为真时 `resolve_dynamic` 双向绕过共享缓存（C02）：缓存读与缓存写各包一层条件，环守卫与提交态路径共享。
- 公开 API 签名零变更；可观察行为变化仅两处——注册成功后 `revision()` +1（R01/R03/R04），以及事务内动态解析改走新鲜求值（C01/C02）。

## 6. 验收映射

| 条款 | 验收测试（`tests/read_consistency.rs`，另注明者除外） |
| --- | --- |
| C01 统一 RYOW / A1-1…A1-5 | `a1_01_cold_resolution_in_transaction_leaves_no_ghost_after_drop`、`a1_02_hot_cache_never_hides_transaction_writes`、`a1_03_transaction_removal_visible_inside_transaction`、`a1_04_payload_update_reflected_in_transaction_evaluation`、`a1_05_sequential_mutations_each_visible_within_one_transaction` |
| C04 回滚不污染 / A1-6、A1-7、A1-8 | `a1_06_rollback_then_more_writes_pollutes_nothing`、`a1_07_panic_unwind_restores_state_and_shares_no_cache_entry`、`a1_08_aborted_transaction_queries_never_pollute_committed_cache`；提交态缓存保留证据另见 `tests/dynamic_scopes.rs::uncommitted_writes_are_visible_within_the_transaction_and_commit_invalidates_once`（迁移后） |
| C06 快照对齐 / A1-9 | `a1_09_transaction_snapshot_observes_ryow_like_every_read`；提交态 lazy_chain 保留项 `tests/snapshot_composition.rs::lazy_chain_dynamic_observation_follows_existing_cache_contract`（不迁移，§7 清单③） |
| C02 隔离 / A1-10、A1-13 | `a1_10_nested_dynamic_resolution_in_transaction_terminates_without_shared_entries`、`a1_13_cold_in_transaction_evaluation_builds_no_shared_cache_entry`；尾段迁移证据 `tests/dynamic_scopes.rs::evaluation_is_side_effect_free` |
| A1-11 事务内建 scope 无残留 | `a1_11_dynamic_scope_created_in_transaction_leaves_no_residue`（id 不回退复用契约不变） |
| C05 / A1-12 空与幂等提交 | `a1_12_empty_and_idempotent_transactions_keep_revision_contract` |
| R01/R03/R04 + R06 / A2-1 | `a2_01_first_registrations_advance_revision_and_invalidate_all_caches`、`registry_interfaces_each_advance_by_exactly_one_on_first_success`；白盒相对化迁移 `crates/implementations/meros-store-memory/src/store.rs::every_successful_write_advances_the_revision_by_one`、`failed_writes_never_advance_the_revision` |
| R02 / A2-2 | `a2_02_idempotent_duplicate_registration_does_not_advance` |
| R05 失败路径 / A2-3 | `a2_03_failed_registrations_never_advance`、`crates/implementations/meros-store-memory/src/store.rs::failed_writes_never_advance_the_revision`（迁移后） |
| A2-4 只读观察 | `a2_04_read_only_observation_never_advances` |
| A2-5 快照锚点 / C06 | `a2_05_snapshot_anchors_differ_across_registry_change` |
| 标记生命周期（B04(ii)） | `marker_explicit_rollback_keeps_handle_and_marker_until_drop`、`marker_commit_failed_commit_and_closure_err_release_it`、`marker_panic_unwind_releases_marker_and_restores_state`、`marker_forgotten_transaction_blocks_new_transactions_store_stays_readable`（forget 违约后新事务被硬拒绝且拒绝不消耗标记；违约状态的具体残留结果属边界证据——裁决稿 §4 #5，按维护者审查 2026-12-14 §3.1 不由契约测试固定） |
| B03 / A1-10 边界移植 | `boundary_mutual_recursion_terminates_committed_and_in_transaction`（只断言终止性与冻结契约行为，不断言循环求值的具体答案） |
| §4 #6 删除阻断复核 | `boundary_relation_instance_blocks_removal_of_bound_object`（Core 符合既有严格阻断契约；历史/当前分配区分属 L2 协作 PoC 验证项） |

红先证据（Stage B 执行记录，2026-12-14）：实现落地前本文件矩阵实测 **17 failed / 8 passed**——失败项恰为全部行为变更行，通过项为守护与边界固定行；实现后 25/25 全绿。
