# Meros 0.3.1 操作边界指南

桌面程序或命令行工具可以直接持有内存 `Store`。常驻服务有多个提交方时，可以让可选的 [Runtime](../engineering/runtime.md) 持有 Store。需要从进程崩溃中恢复时，还要决定谁保存权威数据、怎样发布快照、怎样识别已执行的请求。

## 1. 支持范围（先看边界）

| 想要的保证 | 选择 | 要额外考虑什么 |
| --- | --- | --- |
| 读到同一时刻的数据 | `StoreSnapshot` 借用当前状态 | 需要在修改后保留结果时，先复制值或收集 ID |
| 多个修改共同成功或失败 | `transaction` 或 `meros::commit` | 回滚只涵盖事务内的 Store 写入，文件和网络操作自行协调 |
| 多个读者消费同一次提交 | `submit_commit` 返回共享回执 | 事务闭包要返回读者真正需要的值，事后查询可能已看到下一次写入 |
| 恢复 Store 身份和修订号 | `BoundStore` 与 CSR v1 | 应用负责持久化字节、校验数据来源和选择恢复点 |

## 2. 并发与线程模式

默认 `Store` 与 `DefaultMerosCore` 都是 `!Sync`。开启 `runtime` 后，一条所有者线程处理一个分区的有界队列。在已建好的 Rust 项目内运行 `cargo add meros@0.3.1 --features runtime`，替换 `src/main.rs`，再执行 `cargo run`。成功时程序静默退出。

```rust
use meros::{Provenance, Store, runtime::Runtime};
use std::sync::Arc;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let owner = Runtime::new("notes", 32, Store::new)?;
    owner.execute(|s| s.register_type::<u64>("note.number"))??;

    let ticket = owner.submit_commit(|tx| tx.insert(7_u64, Provenance::Declared))?;
    let receipt = ticket.wait()??;
    let shared = Arc::clone(&receipt);
    let id = shared.value;
    assert!(receipt.changed());
    assert_eq!(owner.execute(move |s| s.get::<u64>(id).copied())??, 7);
    owner.shutdown()?;
    Ok(())
}
```

- `execute` 阻塞等待入队和结果。`submit` 与 `submit_commit` 立即尝试入队，成功才会给出 `Ticket`。只有后者自动开启事务。
- 一张票据只能接收一次。阻塞线程用 `wait()`，异步调用方用 `.await`。上面的第一个 `?` 处理运行时错误，第二个 `?` 处理业务或存储错误。成功后才克隆 `Arc<Commit<T>>` 交给多个消费者。
- 传递拥有所有权的值。任务在分区内同步执行，长任务会延后同一分区的所有读写。独立分区可以并行，跨分区操作没有全局顺序或原子提交。
- 丢弃票据只会放弃回信，已接收的写入仍会执行。正常停止时用 `shutdown` 等待队列清空和线程退出。任务 panic 会终止该分区。

| 进一步需求 | 当前状态 | 前提 |
| --- | --- | --- |
| 同一个 Store 上的并行读者或并发写者 | 目前不支持；属于 Roadmap Conditional 的 `Sync` / 并发后端方向 | 需真实消费者证据与 Stage A；不要把外部锁宣传为并行读取 |

## 3. 持久化与恢复

1. **定义身份范围。** `ObjectId` 只在对应 Store 中有意义。`Revision` 是本地修订号，`Commit::changed()` 表示修订号推进，即使两次有效写入最终相互抵消。跨库导入需要业务键和冲突策略。
2. **准备可编码的状态。** 用 `BoundStore` 绑定不可变 `StoreId`，准备匹配载荷的 `CodecRegistry`。CSR v1 遇到动态 Scope 会返回 `DynamicScopeNotPersistable`。将动态谓词放在可重建的视图层或另一个 Store。
3. **发布。** `export` 产生确定性快照，内存事务没有预写日志。应用仍要写临时文件、同步、替换、同步目录并保留上一个可恢复版本。[投影原型的实现](../../tools/projection-prototype/src/atomic.rs)演示这一过程。多次文件重命名之间仍有中断窗口。
4. **恢复。** `recover` 核对身份、ID 高水位、修订号与谱系等约束。损坏或身份不符时保留原件并使用已验证的备份。[投影原型](../../tools/projection-prototype/README.md)的 JSON 路径会重建 Store，不能用它的修订号与旧 Store 判等。CSR 会恢复快照中的修订号。

## 4. 错误边界与诊断

| 收到的结果 | 建议动作 |
| --- | --- |
| `RuntimeError::Full` 或 `Closed` | 本次请求未入队。等队列腾出空间或恢复服务后再提交 |
| `Reentrant` | 在同一所有者线程上递归提交有死锁风险，直接调用当前状态的操作 |
| `ResponseLost` | **执行结果未知**。先按业务操作 ID 核对持久状态，再决定能否重试 |
| `MerosError` | 处理未注册类型、非法角色或删除阻断等具体原因。用 `ResultContext` 附文件和行号，保留原错误 |
| `CodecError` | 排查版本、身份、预算或损坏。不要用空库覆盖仍有恢复价值的文件 |

错误优先级与精确变体以 [`specs/`](../../specs/) 和模块标准为准；适配器不得把未运行的检查或未来抽象写成已验证能力。

## 5. 规模证据与资源预算

**先量输出规模。** 长链传递闭包可能生成平方数量的关系和谱系。`derive()` 只对显式标注 `Transitive` 的 Schema 计算单调闭包，删除输入不会自动撤回旧结论。需要结果随删除收缩时，可按需查询，或让应用从权威直接关系重建受影响的投影。

重复推导时用 `meros::TransitiveSession::new(&mut store)` 独占借用 Store。首次 `derive()` 全量计算，后续用会话的 `insert_relation` 与 `remove` 更新输入，显式再调 `derive()`，通过 `view()` 读取。输入分别提交，推导结果另行原子提交。若需一起回滚，请在同一普通事务里写入并推导。结束会话不会自动推导，重建会话会重新计算。见[重复推导实测](../engineering/performance-matrix.md#repeated-derivation)。

**单独预算快照和内存。** CSR v1 默认限制整个流为 16 MiB、单个字符串为 256 KiB、单个载荷为 8 MiB、序列项为 1,000,000。超限会返回 `ResourceLimit`。例如 [100k 森林实验](../engineering/performance-matrix.md#build-and-derivation)能完成推导，部分结果却无法导出。内存还要容纳索引、撤销日志和并存的输入输出缓冲。长事务没有全局超时或执行中取消机制，可在业务允许的原子边界分批。

## 6. 接下来读什么

- [关系建模](relation-modeling.md)与[应用反馈](../engineering/api-friction.md)说明如何选择写入和诊断接口。
- [投影规模与恢复实验](../../tools/projection-prototype/docs/l2-validation.md)和[证据索引测量](../../tools/evidence-index/docs/validation.md)给出复测方式。
- 语义约束见[模块标准](../../specs/README.md)、[身份与编解码](../../specs/codec-and-identity.md)和[设计哲学](../philosophy.md)。后续方向见[路线图](../roadmap.md)。
