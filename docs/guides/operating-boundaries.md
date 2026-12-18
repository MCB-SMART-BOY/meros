# 操作边界指南：5 分钟了解 v0.1 能做什么、不能做什么

**一句话**：v0.1 是本地、单进程、单 `Store`、内存默认、单写者的 L1 关系语义核；业务身份、权限、外部效果与运行时由应用拥有。

## 1. 支持范围（先看边界）

- **Crate 形态**：18 个独立版本化 product/conformance crate；官方用户入口是 [`meros` facade](../../crates/meros/README.md)（`meros::prelude::*` + 默认组合），`meros-core` 是其下的默认组合与兼容 Facade。
- **状态形态**：默认 `Store` 在进程内存中；一次只允许一个写者（Rust `&mut` 借用约束保证），事务原子提交/回滚但内存默认无 WAL。
- **线程模型**：`Store` 与 `DefaultMerosCore` 为 **`!Sync`**（内部使用 `RefCell` 缓存/事务标记）；不要假设可以多线程并行读写同一 Store。
- 开发分支提供[可选的进程内 Runtime](../engineering/runtime.md)，没有内置工作流、Agent 编排、事件订阅、分布式一致性、多写者数据库、崩溃耐久存储或通用规则引擎。
- **冻结语义边界**：`derive()` 仅显式 `Transitive` 单调闭包、无撤回——删除源对象/关系不会自动撤回派生关系；Dynamic Scope 的 Rust 闭包不可持久化，CSR v1 明确拒绝含 Dynamic Scope 的 Store（`CodecError::DynamicScopeNotPersistable`）。

开发版新增 `meros::TransitiveSession`。需要反复闭合时，用 `let mut session = meros::TransitiveSession::new(&mut store);` 持有独占借用。首次 `session.derive()?` 从当前事实全量计算。此后通过会话的 `insert_relation` 和 `remove` 编辑，再调用 `derive()`。通过 `view()` 读取。输入操作各自提交，推导产品另行原子提交。若要求输入与产品一起回滚，请在普通事务内调用 `derive()`。结束会话不会触发推导，重新创建会话会重新计算。参见[实测与物化选择](../engineering/performance-matrix.md#repeated-derivation)。

## 2. 并发与线程模式

| 需要 | 当前可行做法 | 注意 |
| --- | --- | --- |
| 单线程拥有并读写 Store | 直接持有 `Store` / `DefaultMerosCore` | 单写者，天然串行 |
| 多线程调用方访问一个 Store | 可选 `meros::runtime::Runtime` 的 `execute` / `submit` / `submit_commit` | 一次只执行一项工作。只把拥有所有权的结果传出线程 |
| 多个独立的 Store | 每个分区创建一个 Runtime | 可并行执行，跨分区没有原子提交或全局顺序 |
| 必须跨线程加锁 | 外部 `Mutex<T>` / `RwLock` 包装整个 Store | 只是**串行化访问**，不会产生并行读者；锁内运行 `!Send` 需在 owner/包装层小心处理 |
| 同一个 Store 上的并行读者或并发写者 | 目前不支持；属于 Roadmap Conditional 的 `Sync` / 并发后端方向 | 需真实消费者证据与 Stage A；不要把外部锁宣传为并行读取 |

详见 [API Friction](../engineering/api-friction.md) 的 `Store !Sync` 行与 [`specs/`](../../specs/README.md)。

## 3. 持久化与恢复

- **CSR v1 是确定性状态快照交换格式**：通过 `BoundStore::export` / `BoundStore::recover` 绑定不可变 `StoreId`，全有或全无恢复（含身份高水位、Revision、Lineage 校验）。**它不是 WAL、不是实时复制协议、不是并发备份机制**；不含 Dynamic Scope。
- **L2 原子状态落盘**：`projection-prototype` 的 [`src/atomic.rs`](../../tools/projection-prototype/src/atomic.rs) 提供 L2 工具模式：先写完内存字节，再写 `*.tmp` 并 `sync_all`，保留上一份 `*.bak`，rename 到位并 sync 目录；失败保留旧状态。仍可能有一个极小的多文件 rename 窗口，由 `.bak` 回退覆盖，不构成崩溃耐久事务协议。
- **JSON vs CSR 恢复**：两者逻辑查询状态应一致，但 **Revision 语义不同**——CSR 精确恢复 store-local `Revision`；JSON 适配器校验后重建 Store，逻辑等价但 **Revision 重置**（从新 Store 的初始值开始）。不要依赖 JSON 恢复后 `Revision` 数值不变，也不要把 `Revision` 当全局序号。
- **身份边界**：`StoreId`、快照身份与 `ObjectId` 是不同层；跨 Store/跨设备/导入导出必须显式声明权威范围、生命周期与转换规则，永不自动合并或假定全局身份（见 [设计哲学](../philosophy.md) 与 [`specs/codec-and-identity.md`](../../specs/codec-and-identity.md)）。

验证记录见 [L2 Vertical Consumer Validation](../../tools/projection-prototype/docs/l2-validation.md) 与 [evidence-index](../../tools/evidence-index/README.md)。

## 4. 错误边界与诊断

| 层 | 类型 / 机制 | 负责范围 |
| --- | --- | --- |
| Core 操作 | `MerosError` | 对象/类型/Schema/关系/基数/引用完整性/删除阻断/事务等契约错误；领域无关，不带文件路径 |
| Codec / 持久化 | `CodecError` | 注册、身份绑定、截断/格式/资源限制（含 `ResourceLimit`、`DynamicScopeNotPersistable`、`StoreIdMismatch`） |
| Facade 上下文 | `meros::error::{ContextualError, ResultContext, MerosContextError, CodecContextError}` | 附加操作或 `path:line` 上下文，保留原始错误与 source chain；`MerosError` / `CodecError` 本身不变 |
| L2 适配器 | 本地诊断码 + 稳定 JSON 结果 | 将契约错误映射为领域码并附加 Vault/文件路径、行号等诊断；项目/文档状态见 [API Friction](../engineering/api-friction.md) |

错误优先级与精确变体以 [`specs/`](../../specs/) 和模块标准为准；适配器不得把未运行的检查或未来抽象写成已验证能力。

## 5. 规模证据与资源预算

**已有实测（都带明确边界，勿过度外推）**：

- 投影消费者（`projection-prototype`）：真实 mcbtodo Vault 小夹具微基准 + 合成规模探针覆盖 **1k / 10k / 100k 实体**；10k / 100k 规模下 import、增量更新、图查询、CSR/JSON 导出恢复均完成，20 次重复更新后 `VmRSS` 不单调增长。具体时间、内存与边界见 [L2 验证记录](../../tools/projection-prototype/docs/l2-validation.md#synthetic-scale-repeated-update-and-long-running-memory-measurements)。
- [构建与推导分段对照](../engineering/performance-matrix.md#build-and-derivation)记录了两个合成小图和 10k/100k 有界森林的实测。推导按 Schema 读取一次输入，最坏情况下仍会生成平方数量的关系和谱系。规划、写入和快照容量需要分别估算。使用 `cargo xtask run derive-stages` 复测小图。`100k-multi-forest` 可以完成推导，但导出超过 CSR v1 的 16 MiB 上限。
- 第二独立消费者 `evidence-index`：真实 `docs/`/`specs/` Markdown 扫描、文档/链接关系增量更新、CSR 恢复与漂移检查均在毫秒级运行；测试数、文档/链接计数与测量记录见 [evidence-index README](../../tools/evidence-index/README.md) 与 [validation.md](../../tools/evidence-index/docs/validation.md)。

**资源预算（默认实现）**：

- CSR v1 默认上限：整个流 `16 MiB`、单个字符串 `256 KiB`、单个 payload `8 MiB`、序列项 `1,000,000`；超限返回 `CodecError::ResourceLimit`，不会先无界分配。预算后果是真实存在的：性能矩阵中 100k dense 导出 16,200,098 bytes 恰好通过，而 100k multi-forest 派生状态超过 16 MiB 被拒绝（需缩小状态或另行裁决预算/编码，不能把 CSR 当无界持久化）。
- 内存 Store 没有硬性对象数上限，但内存随对象/关系/索引与事务 undo log 增长；100k 规模的 RSS 数据来自合成探针且包含同时持有的多份缓冲，生产规模应按实际负载测量。
- 事务与查询没有全局超时/取消预算（无 in-flight cancellation token）；长事务会持有内存 undo log，持续变更由应用自行分批，安全取消边界是显式回滚/闭包错误/丢弃未提交事务句柄。

## 6. 接下来读什么

- [Meros Roadmap](../roadmap.md)：唯一权威范围/下一步/Conditional 触发条件。
- [关系建模教程](relation-modeling.md)：Schema、角色、基数与 facade helpers 用法。
- [API Friction](../engineering/api-friction.md)：真实消费者摩擦与 helper 落地状态。
- [性能矩阵](../engineering/performance-matrix.md) 与 [L2 验证记录](../../tools/projection-prototype/docs/l2-validation.md)、[evidence-index](../../tools/evidence-index/README.md)。
- [`specs/`](../../specs/README.md)：八份冻结 Core 语义契约与模块标准（唯一语义权威）。
