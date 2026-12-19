# 怎样验证一次修改

使用最新 stable Rust，从仓库根目录运行。工程驱动只需 Cargo、rustfmt、Clippy 和项目自身的 Rust 代码。`cargo xtask list` 显示[任务清单](../../xtask/tasks.toml)里的完整参数、影响范围和执行顺序。给下列入口加 `--dry-run` 可查看展开后的计划，不启动子任务。

| 目的 | 命令 | 验收范围 |
| --- | --- | --- |
| 快速回归 | `cargo xtask quick` | 格式、Core 依赖边界、模块 DAG、关系身份、传递推导参考模型和文档消费者 |
| 提交前检查 | `cargo xtask verify` 或 `cargo xtask ci` | 两者等价。全特性工作区测试含默认模块、一致性、文档链接和发布元数据。另验不启用 Runtime 的 facade、严格 rustdoc、独立 Harness、示例、消费者、等价对照和 10,000 步逐项检查 |
| 验证特定行为 | `cargo xtask smoke --list` | 从下表按风险选取。必须看到实际运行的用例与断言 |
| 比较成本 | `cargo xtask bench --list` | 每次选一项 release 实验，`cargo xtask profile performance` 跑常用组合。时间不影响常规 CI |
| 复核打包 | `cargo xtask release-check` | 完整 CI 只跑一次，然后 `cargo package` 构建并编译验证 19 个公开归档。允许未提交改动以便预演，结果只代表本次源码。不会打标签或发布 |

如在同一未发布版本上反复验证归档，Cargo 的临时注册表可能复用之前解开的同名依赖。若工作区编译通过而解包后缺少新接口，给这一轮 `cargo xtask release-check` 设置空的 `CARGO_TARGET_DIR`，同时核对归档中的锁文件和依赖版本。

## 先固定可观察行为

| 风险 | 行为回归 | 能抓住的错误 |
| --- | --- | --- |
| 修改后顺序漂移或出现环 | `cargo xtask smoke dag-edits` | [独立最小就绪算法](../../crates/mechanisms/meros-dag/tests/order.rs)核对每步顺序、环、位置和旧计划拒绝 |
| 换一条边伤及另一条 | `cargo xtask smoke relation-identity` | [被引用的边](../../crates/meros/tests/relation_identity.rs)必须保持身份。整组替换遭拒后完全回滚，精确修改成功，空提交不增版本 |
| 删除一条支持导致错误撤回 | `cargo xtask smoke derivation-reference` | [独立 Warshall 对照](../../crates/meros-core/tests/derivation_reference.rs)逐次删除菱形图两条支持。重建图只在最后一条消失后失去可达性，历史 Store 仍保有原产品与谱系 |
| 长序列状态漂移 | `cargo xtask smoke state-machine-long` | [状态机](../../crates/meros-core/tests/state_machine.rs)使用固定种子，将每一步与独立参考模型比对，按操作和错误类型确认覆盖。普通测试跳过的长回放在完整检查中以 release 模式执行 |
| 排队与交付 | `cargo xtask smoke runtime` | [Runtime](../../crates/meros/tests/runtime.rs)检查队满、重入、放弃接收结果、分区互不阻塞和所有者异常退出 |
| 增量工作区与重建结果分叉 | `cargo xtask smoke evidence-index` | [真实规范文档的私有副本](../../tools/evidence-index/tests/evidence.rs)移动目标、修复断链、无变化重放。每次保存后重新加载并与完整导入比较，未变关系保留身份 |
| 批内抵消、最后一个支持和过期订阅 | `cargo xtask smoke relation-identity` | 两个后端逐步比较重建结果、保留 ID、直接支持和版本。还检查引用保护、联合删除与订阅缺口 |
| 拓扑改变成本结论 | `cargo xtask bench relation-propagation` | 每次编辑和逆向恢复都核对身份、目标与直接支持数。分开记录计数写入、存在性翻转、回执容量和版本查找 |
| 两条实现共享同一错误 | `cargo xtask smoke evidence-reference` | [独立解析器与关系模型](../../tools/evidence-index/examples/plain_equivalence.rs)扫描当前 docs、specs，检查文档、连边、反链、增删改和恢复 |

`cargo xtask run dependency-graph conformance` 可单独核对替换边界。[验证清单](verification.generated.md)记录各任务组合和 crate 版本，不记录通过数。`cargo xtask evidence --check` 只检查清单与[兼容矩阵](../architecture/compatibility.md)，不重跑测试。改动组合或版本后用 `cargo xtask evidence --write` 更新清单，检查差异。发布时点的包版本始终由发布记录保存。

## 基准、历史复现和日志

纯算法采用明确的 Rust bench 目标，跨工具测量由 Rust 独立工程承担。`cargo xtask bench relation-updates` 检查身份与修订，`cargo xtask bench runtime-cost` 比较交付成本，`cargo xtask bench evidence-update` 在私有副本上比较正文、链接和无变化更新。更多决策依据与测量边界见[性能矩阵](performance-matrix.md)。记录实际命令、编译器、来源提交、未提交状态、机器和样本。计时用例输出到标准输出，xtask 运行信息写入标准错误。构建目录由 Cargo 解析。

[旧投影原型](../../tools/projection-prototype/docs/l2-validation.md)依赖已发布的 `meros-core 0.3.0`。需要复现时单独执行 `cargo xtask smoke projection-history` 或 `cargo xtask bench dependency-strategies`。两者不参与当前源码的默认验证与计时。

## 如何解读发布证据

[v0.3.0 的 CI](https://github.com/MCB-SMART-BOY/meros/actions/runs/50301927587)对应发布提交 `96ba0c6`。发布核验中，全特性工作区有 250 项通过、4 项默认忽略，后者另在 release 模式通过。复查时以当前提交、特性和命令为准。

`cargo xtask published-audit --versions-only` 使用本地 registry 索引。比较源文件要有对应版本的归档，必要时通过 `--archive-dir` 提供已校验的文件。2026-12-17 对旧发布包的比较得到 11 项相同、7 项差异，彼时 `meros 0.2.0` 尚无新的 prelude。该结果只适用于当时的源码与归档。

[CI 定义](../../.github/workflows/ci.yml) · [早期发布验收](../archive/evidence/v0.1-release-gate.md) · [跨领域验证](../archive/evidence/m-009-cross-domain-validation.md) · [文档目录](../README.md)
