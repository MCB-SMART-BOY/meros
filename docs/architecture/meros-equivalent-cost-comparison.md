# 功能等价工程成本对照（plain Rust vs meros-core）

> **Status**: Historical — 功能等价成本对照证据记录；当前范围与方向见 [Meros Roadmap](../roadmap.md)。

> **定位**：回应审查对 `plain_baseline.rs`「功能不等价」的批评。新增 [`benchmarks/meros-equivalent-control`](../../benchmarks/meros-equivalent-control/) 在同一工作负载下对照两种实现：**纯 std 的普通 Rust 状态库** 与 **`meros-core` 公共 API 驱动**。两边必须通过同一 shared 工作负载、同一数据、同一操作序列与**相同数量的断言**，并都具备稳定身份、Schema 校验、事务回滚、持久化恢复、推导与谱系等可比能力。结果用实际运行数据说话，不用 Vec 下标失效演示代替等价对照。

## 1. 等价功能覆盖

`meros-equivalent-control` 为两种实现定义统一 `Backend` 接口，`shared::run_workload` 执行完全相同的步骤与断言：

| 能力 | plain Rust 实现（`src/plain.rs`，纯 std，不依赖 meros-core） | meros-core 驱动（`src/meros_impl.rs`） |
| --- | --- | --- |
| 稳定身份 | 单调 u64 ID，对象/关系共用，删除/回滚/事务失败均不复用 | `Store`/`BoundStore` 的 `ObjectId`/`next_id` 高水位 |
| Schema/绑定校验 | 显式类型/Schema/角色/基数/目标/引用校验；非法绑定拒绝且不推进 Revision/不耗 ID | `register_type`/`register_schema`/`validate` 等既有契约 |
| 事务 | 增量 undo/索引维护；成功提交 Revision 整笔 +1，失败/显式 rollback 零残留；回滚保留已消耗 ID | `BoundStore::transaction`/`Transaction` 既有契约 |
| 推导与谱系 | 显式 `Transitive`、显式 derive、固定点、内容去重、2 输入谱系/规则/产物 ID 顺序/`produced_at`；未注记不推导 | `declare_algebra`/`Store::derive`/`lineage_of` |
| 历史与当前 | 删除基础边后历史 Derived 与谱系不撤回；当前基础闭包可独立重算并区分 | 同左（单调闭包，无 TMS 边界） |
| 持久化恢复 | 自有版本化二进制格式（magic/version/label/长度/标签/FNV-1a 校验和/尾随检查），全量恢复校验并保持身份/Revision/高水位 | `BoundStore::export`/`recover` CSR v1 全量校验 |
| 查询 | 关系/参与/角色查找、等价查找、谱系/Provenance 查询；结果与独立参考闭包/图对拍 | `objects_of_type`/`relations_of`/`involving*`/`bindings_of`/`find_equivalent`/`lineage_of`/`provenance_of` |
| 断言/正确性 | 同一 shared 断言函数；60 节点/120 边与 120 节点/240 边两档 | 同左，断言数逐项相等 |

说明：plain 实现自己也具备索引、增量 undo 与全量恢复校验，不是「缺功能少写代码」的弱基线；Meros 侧驱动只调用 Core 公开 API，不修改 Core。

## 2. 代码成本与实测指标（release，2026-12-17 实跑）

文件行数（`wc -l benchmarks/meros-equivalent-control/src/*.rs`，2026-12-17 未见变化）：

| 模块 | 行数 | 说明 |
| --- | ---: | --- |
| `plain.rs` | 1923 | 其中 plain 状态库主体约 1308 行、plain→trait 适配约 204、内置单测约 411 |
| `meros_impl.rs` | 304 | meros-core 公共 API 驱动（约 285 行）加 1 个等价测试 |
| `shared.rs` | 947 | trait/确定性图/独立参考闭包/断言（271）、等价工作负载断言（527）、基准框架（149） |
| `main.rs` | 103 | 两档规模功能校验与性能输出 |
| **合计** | **3277** | 非测试代码约 2847 行 |

**应用侧工程成本**：普通 Rust 需要自行实现状态库主体 + 适配（约 1512 行）才能达到同等保证；Meros 侧驱动约 285 行即可复用 `meros-core` 的语义实现，但显然没有把 `meros-core` 自身的实现成本算入——因此这组数据支持「使用 Meros 的应用侧语义接入更薄、正确性边界由统一 Core 提供」，**不等同于证明 Meros 总代码量更小**。

功能一致性与断言（2026-12-17 实跑）：

```text
workload scale=60n/120e plain PASS checks=12255 relations=900 products=780 bytes=88895 final_revision=186
workload scale=60n/120e meros PASS checks=12255 relations=900 products=780 bytes=90923 final_revision=186
workload scale=120n/240e plain PASS checks=32235 relations=2400 products=2160 bytes=240035 final_revision=366
workload scale=120n/240e meros PASS checks=32235 relations=2400 products=2160 bytes=244703 final_revision=366
equivalent assertions matched across both implementations (44490 checks per implementation across both scales)
```

性能（`cargo run --offline --locked --release -q --manifest-path benchmarks/meros-equivalent-control/Cargo.toml`，2026-12-17 本机单次实跑；阈值/数字受机器噪声影响，仅作本次可复现记录）：

```text
benchmark scale=60n/120e
  build+derive     plain[ 5 rounds:   951.002 us      960611.8 ns/op]  meros[ 5 rounds: 11031.618 us    11037234.2 ns/op]
  txn commit       plain[51 rounds:     0.720 us         808.8 ns/op]  meros[51 rounds:     0.624 us         718.4 ns/op]
  txn rollback     plain[51 rounds:     1.696 us        1840.0 ns/op]  meros[51 rounds:     1.152 us        1306.7 ns/op]
  persist save+rec plain[bytes=88895 :   914.601 us      919960.5 ns/op]  meros[bytes=90923 :   802.248 us      808400.9 ns/op]
benchmark scale=120n/240e
  build+derive     plain[ 5 rounds:  2900.670 us     2907380.6 ns/op]  meros[ 5 rounds: 59918.108 us    59966867.2 ns/op]
  txn commit       plain[51 rounds:     0.800 us         876.3 ns/op]  meros[51 rounds:     0.640 us         718.1 ns/op]
  txn rollback     plain[51 rounds:     1.760 us        1942.6 ns/op]  meros[51 rounds:     1.184 us        1337.7 ns/op]
  persist save+rec plain[bytes=240035 :  2623.019 us     2630797.3 ns/op]  meros[bytes=244703 :  2274.248 us     2275757.9 ns/op]
```

## 3. 可复现验证与结论

```sh
cargo run --offline --locked --release -q --manifest-path benchmarks/meros-equivalent-control/Cargo.toml
cargo test --offline --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml
cargo clippy --offline --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml --all-targets -- -D warnings
```

- **正确性**：两档规模、每个实现各 44,490 次断言，全部一致通过；plain 单测覆盖 ID 不复用、Schema/引用/基数拒绝、事务提交/回滚零残留、derive 与独立参考闭包一致、持久化格式版本/label/截断/尾随/校验和拒绝；meros 驱动测试覆盖同一 shared 工作负载。
- **数据支持的结论**：在这个等价工作负载上，Meros 侧驱动代码显著更薄（约 285 行 vs plain 独立库+适配约 1512 行），功能与断言数量完全等价。2026-12-17 实测显示：**性能风险集中在 build+derive**——Meros 在 60n 约为 plain 的 **11.6x** 慢，在 120n 约为 **20.7x** 慢（本轮 Meros build+derive 11.03 ms / 59.92 ms vs plain 0.95 ms / 2.90 ms）；而事务提交/回滚与持久化 save+recover 处于同量级或 Meros 略快（事务 718 ns vs 809–876 ns、回滚 1.31–1.34 us vs 1.84–1.94 us、save+recover 0.81–2.27 ms vs 0.92–2.63 ms）。
- **数据不支持的结论**：不能据此证明 Meros 总工程成本更低（未计 `meros-core` 自身约数千行实现）；不能宣称 Meros 在构造/推导路径具有性能优势；不能把事务/持久化的同量级或略快结果外推为其他规模、并发或磁盘故障场景的性能优势；持久化是语义等价而非字节一致（本轮字节数仍为 90,923 vs 88,895 与 244,703 vs 240,035）；Meros CSR 当前无整体校验和（manifest 损坏检测不等同任意位翻转检测）。
- **后续测量入口**：更大规模（10k/100k）、稀疏/稠密关系图与推导分离的测量与边界说明见 [性能矩阵](../engineering/performance-matrix.md)；本轮结论仅对应本工作负载与 60n/120n 两档。
- **对照范围限制**：仅覆盖本工作负载的 Object/Relation/Schema/固定 Transitive 推导/Lineage/事务/CSR 恢复语义；不覆盖 Scope/Dynamic Scope/`RelationOf`/全部 Multiplicity 组合/并发/真实磁盘崩溃恢复。此前 `plain_baseline.rs` 仅保留为早期探索、不再作为等价对照依据。
