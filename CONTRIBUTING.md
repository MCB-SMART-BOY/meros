# 参与 Meros 开发

从[第一个可运行示例](docs/guides/getting-started.md)了解调用方，再沿[事务路径](docs/engineering/architecture.md)找到代码。使用最新 stable Rust 与默认 Cargo。仓库工具优先用 Rust 和 `xtask`，新增其他脚本语言文件之前先说明原因并取得维护者同意。

## 先决定改哪一层

| 变化 | 先读 | 验证重点 |
| --- | --- | --- |
| 应用调用方式、错误上下文与批量操作 | [API 分工](docs/engineering/api-friction.md) | facade 示例和真实消费者 |
| 模块实现或替换 | [兼容矩阵](docs/architecture/compatibility.md)与 [MMAS-001](docs/architecture/mmas-001-modular-architecture.md) | 实现公开契约，检查依赖方向并通过[相应一致性套件](crates/meros-conformance/README.md) |
| 身份、引用、可见性等可观察语义 | [冻结规范](specs/README.md) | 先做 Stage A 裁决，再在 Stage B 实现和登记测试 |
| 说明或示例 | [文档目录与维护位置](docs/README.md) | 核对版本、可执行示例和链接，保留历史测量条件 |

## 在仓库根目录验证

```sh
cargo xtask check
cargo xtask verify
cargo test --locked -p meros --features runtime
cargo test --locked --manifest-path tools/evidence-index/Cargo.toml
```

`cargo xtask docs` 可快速检查链接。独立消费者与基准各有自己的锁文件。按[验证清单](docs/engineering/verification.md)复查受影响目标，说明未跑的项目与原因。工程任务在 [tasks.toml](xtask/tasks.toml) 声明，协作约定见 [AGENTS.md](AGENTS.md)。

## 发布前

`0.x` 可以引入破坏性的 Rust 接口变动。同步迁移调用方、测试和示例，并在[变更记录](docs/releases/changelog.md)写明替换方式。每个正式 crate 独立版本化，维护各自的 README、CHANGELOG 和标准元数据。`cargo xtask release-check` 只做预检。打标签、上传 crate 和创建 GitHub Release 由维护者分别执行。

## Licensing and contributions

- **Source code** under `crates/`, `xtask/`, `benchmarks/`, `tools/`, and code examples is licensed under **MIT OR Apache-2.0** (`LICENSE-MIT`, `LICENSE-APACHE`).
- **Standards and documentation** under `specs/` and `docs/` are licensed under **CC-BY-4.0** (`specs/LICENSE`).
- Contributions are accepted under those same licenses. Please sign off every commit with the Developer Certificate of Origin (DCO), using `git commit -s` (or adding `Signed-off-by: Your Name <you@example.com>` to the commit message):
  ```sh
  git commit -s -m "your message"
  ```
  Your sign-off certifies that you have the right to submit the contribution under the applicable project license. By submitting a pull request or patch you agree to license your contribution under the project's current licenses for that path.
- See [`docs/legal/trademark.md`](docs/legal/trademark.md) for the project name and official conformance mark policy.
