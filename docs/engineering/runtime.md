# 进程内执行与事务回执

在 `meros 0.3.0` 中，同线程提交可以直接使用 `commit`。当多个调用线程要访问同一份可变状态时，启用 [facade](../../crates/meros/README.md) 的 `runtime` 特性。每个分区用一条所有者线程串行处理消息。业务持久化、进程间通信和跨机协调由应用负责。

```sh
cargo add meros@0.3.0 --features runtime
```

先区分三个时刻。提交成功表示作业获准入队，拿到事务回执表示 Store 已提交，文件或数据库何时耐久则取决于应用。

## 先选执行路径

| 需求 | 调用 | 所有权和代价 |
| --- | --- | --- |
| 已在 Store 所在的线程 | `meros::commit(&mut store, body)` | 独占借用到事务结束，同步返回 `Commit<T>`，无消息和强制引用计数 |
| 另一个阻塞线程需要立即取结果 | `rt.execute(job)` | 等队列有空位，再等待这项工作完成。普通作业的原子性由作业定义 |
| 异步提交查询或服务操作 | `rt.submit(job)?` | 尝试一次入队，得到单接收者 `Ticket<T>`，用 `.await` 或 `.wait()` 取一次结果 |
| 多位读者需要同一笔事务的结果 | `rt.submit_commit(body)?` | 事务成功后才构造 `Arc<Commit<T>>`。调用方按需复制 Arc，事务返回值需 `Send + Sync` |
| 多个独立索引或 Vault | 每个分区一个 `Runtime::new(name, capacity, init)` | 每个活跃分区各有一个线程、一个队列、一份状态。各分区可以并行，版本独立 |

[可编译示例](../../crates/meros/src/runtime.rs)展示了初始化、提交、读回和关闭。在异步函数内可以这样取结果。

```rust
use meros::{Commit, ObjectId, Provenance, Store, runtime::Runtime};
use std::sync::Arc;

async fn append(rt: &Runtime<Store>) -> Result<Arc<Commit<ObjectId>>, Box<dyn std::error::Error>> {
    // The caller has already registered the u64 type on this partition.
    let ticket = rt.submit_commit(|tx| tx.insert(7u64, Provenance::Declared))?;
    let committed = ticket.await??;
    Ok(committed)
}
```

每个 Runtime 在自己的线程上调用一次初始化函数。持有的状态可使用 `Rc` 或内部可变缓存。在线程间传递的是拥有所有权的输入和输出。禁止同一所有者同步调用自身，跨分区互相等待或在所有者内等待后续票据仍会死锁。保持事务闭包同步，把网络等待、结果消费和无关的计算移到闭包外。调用者可以用 `Arc<Runtime<S>>` 共享提交入口。

## 提交和失败

[commit](../../crates/meros/src/commit.rs) 通过 `TransactionalStore` 的借用式句柄执行。它记录事务前的修订号，闭包成功后执行后端提交，最后取后端的实际修订号。错误会回滚，应用可以返回实现 `From<MerosError>` 的领域错误。内存后端的第一处写失败优先于后来的闭包错误。之前直接调用 Store 和经 trait 或包装器调用时，可能选中不同的错误，现已[统一验证](../../crates/meros-core/tests/transaction.rs)。

- 回执的 `value` 由调用者选取。例如直接变化的 ID、查询行或拓扑是否改变。空事务可以成功且修订号不变。内存后端中，先创建再删除仍产生一次有效提交。用 `changed()` 判断版本是否推进。
- 修订号只在一个 Store 生命周期内可比较。两个分区或重建后的 Store 可以碰巧具有相同版本。同一个版本可以有多份回执。回执不包含自动差集、历史快照或幂等键。
- 队列容量只统计排队作业。队满时 `submit` 立即返回 `Full`，关闭后返回 `Closed`，同线程重入返回 `Reentrant`。这些错误都发生在入队前。服务须自行保留需要重试的输入。多个提交者的执行先后按实际入队顺序确定。
- 票据被丢弃时，已接纳的写仍执行。最后一个句柄释放后，线程排空已接纳的工作。`shutdown(self)` 另行等待线程退出。所有者或作业 panic 时该分区停止，已经入队但未拿到结果的调用收到 `ResponseLost`。外部写入可能已经生效，重试之前要核对业务状态。
- [票据实现](../../crates/meros/src/runtime/ticket.rs)在锁内完成状态交接，只唤醒已登记的等待者。唤醒回调在锁外执行。[测试](../../crates/meros/tests/runtime.rs)用通道控制时序，覆盖队满、丢弃、异步唤醒、异常退出、重入、共享回执及一个分区阻塞时另一分区独立推进。

## 实测的调度成本

Linux AArch64，Rust stable 1.100.1，release，CPU 18–19。8 组交错，每组每版两轮。每轮轮转覆盖 16 个计数器，共 16,384 次写。所有路径均返回相同的 Arc 回执并核对修订号和最终值。每写耗时计入计时、校验、调用线程上的 4 次 Arc 克隆与释放。回执延迟自提交前计至调用方取回，流水线还含按序收取时的等待。表中是 16 轮各自统计量的中位数。

| 路径 | 每事务写入数 | 每写墙钟 ns | 单事务回执 p50 / p95 µs |
| --- | ---: | ---: | ---: |
| 同线程直接提交 | 1 | 248 | 0.144 / 0.144 |
| 同步跨线程 | 1 | 5,322 | 4.984 / 5.320 |
| 异步提交后立即等 | 1 | 5,288 | 4.984 / 5.280 |
| 最多 8 笔在途 | 1 | 445 | 3.200 / 4.336 |
| 同线程直接提交 | 16 | 55 | 0.768 / 0.784 |
| 同步跨线程 | 16 | 392 | 5.920 / 6.408 |
| 异步提交后立即等 | 16 | 385 | 5.840 / 6.216 |
| 最多 8 笔在途 | 16 | 89 | 11.095 / 12.807 |

单写同步跨线程的平均分段约为排队及开启事务 2.483 µs、事务体 0.051 µs、提交及取回 2.458 µs。这个负载下，单次写的主要成本来自线程交接。初版对每个完成事件都通知条件变量。按等待者类型唤醒后，8 笔单写在途由 547 降至 445 ns/写，单个请求立即等待的成本基本不变。每事务 16 写的流水线吞吐更高，单事务等待则更久。先按业务决定原子边界，独立操作可以保持各自的事务再做有限并发。

```bash
cargo test --locked -p meros --features runtime
MEROS_RUNTIME_ROUNDS=2 taskset -c 18-19 cargo test --release --locked -p meros --features runtime --test runtime_cost -- --ignored --nocapture
```

## 真实消费者的边界

mcbtodo 使用 `Runtime<Worker>`，Worker 同时持有 LiveGraph、外部 UUID 目录和本地视图。调用 `submit` 执行业务批次，写入服务在原文件锁下取得已发布状态，随后释放文件锁。投影通过 `meros::commit` 原子更新图，成功后才更新目录。日历、提醒、大纲和搜索共用该次观察。投影失败后可以从已落盘的 Vault 重新构建。

128 节点、每次改两个文档、四位消费者时，分别读视图与共享同一结果的交付阶段分别为 270 µs 和 222 µs。两种路径的端到端 p50 分别为 780 µs 和 804 µs，p95 分别为 1,210 µs 和 1,155 µs。交付节省的时间可能被写入方的调度和等待抵消。单读者直接写后取图的 p50 为 485 µs，合并入队的 p50 为 510 µs。四个独立 Vault 在同一进程中达到约 7,648 个计划/秒，一个 Vault 单客户端约 1,973 个计划/秒。此项使用 tmpfs，未测设备同步、远程传输或故障接管。

下一步优先观察真实队列长度、请求合并、慢消费者和崩溃后的重建时间。跨进程传递需要应用定义可序列化的业务标识、版本和去重策略。跨机写主权与恢复协议需要单独验证。当前原型不会将线程间闭包、Arc 或本地 ObjectId 编码成远程操作。
