# 怎样验证一次修改

从仓库根目录运行。默认工作区记录为 **241 passed / 0 failed / 3 ignored**。这个计数只对应 `cargo test --locked --workspace`。启用 Runtime、显式运行忽略测试和独立工程会得到不同的数字。

## 选择检查范围

| 改动 | 命令 | 关注点 |
| --- | --- | --- |
| 入门说明与链接 | `cargo xtask docs`、`cargo test --locked -p xtask --test docs` | 路径存在性。另检查标题锚点和复制出来的示例 |
| 默认实现 | `cargo xtask check`，交付前 `cargo xtask verify` | 格式、严格 lint、工作区测试、依赖方向、模块一致性、示例与发布元数据 |
| 异步提交和回执 | `cargo test --locked -p meros --features runtime` | 队满、重入、唤醒、分区隔离、所有者异常退出 |
| 替换模块 | `cargo xtask run dependency-graph`、[一致性套件](../../crates/meros-conformance/README.md) | 组件类型与能力归属、独立 Store、事务回滚、错误顺序 |
| 公开 API | `cargo test --locked --workspace --all-features` 和下方 rustdoc 检查 | 公开示例、跨模块引用及可选功能 |
| 性能 | `cargo xtask benchmark`、`cargo xtask run performance-matrix` | 先验证等价性，再比较[分段成本](performance-matrix.md) |
| 发行材料 | `cargo xtask release-check`、`cargo xtask run package-check` | 预检 18 个包和归档内容。实际发布另行执行 |

```sh
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
cargo build --locked -p xtask
"${CARGO_TARGET_DIR:-target}/debug/xtask" evidence --check
```

`evidence --check` 重新运行默认测试，比较[自动汇总](verification.generated.md)、[工程架构](architecture.md)与本页的计数，并核对[兼容矩阵](../architecture/compatibility.md)和[发布表](../releases/v0.3.md)。确认计数或版本确实变化后，用同一个可执行文件的 `evidence --write` 更新记录，检查差异再复跑。

## 独立工程也要单独验证

```sh
cargo test --locked --manifest-path tools/evidence-index/Cargo.toml
cargo test --locked --manifest-path tools/projection-prototype/Cargo.toml
cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml
cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- check
```

- [evidence-index](../../tools/evidence-index/docs/validation.md)使用当前 facade。回归关注未变化的关系 ID、断链恢复、事务回滚和快照写入。
- [projection-prototype](../../tools/projection-prototype/docs/l2-validation.md)使用独立发布的 Core。覆盖外部身份、数据漂移、JSON 与 CSR 恢复，以及[查询策略](../../tools/projection-prototype/docs/dependency-strategies.md)。
- [等价对照](../../benchmarks/meros-equivalent-control/README.md)先核对输出，再测量。单看一次耗时无法判断语义是否一致。

## 如何解读发布证据

[v0.3.0 的 CI](https://github.com/MCB-SMART-BOY/meros/actions/runs/50301927587)对应发布提交 `96ba0c6`。发布核验中，全特性工作区有 250 项通过、4 项默认忽略，后者另在 release 模式通过。复查时以当前提交、特性和命令为准。

`cargo xtask published-audit --versions-only` 使用本地 registry 索引。比较源文件要有对应版本的归档，必要时通过 `--archive-dir` 提供已校验的文件。2026-12-17 对旧发布包的比较得到 11 项相同、7 项差异，彼时 `meros 0.2.0` 尚无新的 prelude。该结果只适用于当时的源码与归档。

[CI 定义](../../.github/workflows/ci.yml) · [早期发布验收](../archive/evidence/v0.1-release-gate.md) · [跨领域验证](../archive/evidence/m-009-cross-domain-validation.md) · [文档目录](../README.md)
