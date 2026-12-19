# 参与 Meros 开发

从[第一个可运行示例](docs/guides/getting-started.md)了解调用方，再沿[事务路径](docs/engineering/architecture.md)找到代码。使用最新 stable Rust 与默认 Cargo。工程工具、测试与基准使用 Rust，由 `cargo xtask` 组织。

## 先决定改哪一层

| 变化 | 先读 | 验证重点 |
| --- | --- | --- |
| 应用调用方式、错误上下文与批量操作 | [API 分工](docs/engineering/api-friction.md) | facade 示例和真实消费者 |
| 模块实现或替换 | [兼容矩阵](docs/architecture/compatibility.md)与 [MMAS-001](docs/architecture/mmas-001-modular-architecture.md) | 实现公开契约，检查依赖方向并通过[相应一致性套件](crates/meros-conformance/README.md) |
| 身份、引用、可见性等可观察语义 | [冻结规范](specs/README.md) | 先做 Stage A 裁决，再在 Stage B 实现和登记测试 |
| 说明或示例 | [文档目录与维护位置](docs/README.md) | 核对版本、可执行示例和链接，保留历史测量条件 |

## 在仓库根目录验证

```sh
cargo xtask quick
cargo xtask verify
```

`quick` 覆盖快速回归，`verify` 与 `ci` 运行同一套完整检查。`cargo xtask smoke --list` 列出行为场景，`cargo xtask bench --list` 列出独立基准。改动任务组合或包版本后运行 `cargo xtask evidence --write`，并复查生成差异。

`cargo xtask docs` 可快速检查链接。独立消费者与基准各有自己的锁文件。按[验证清单](docs/engineering/verification.md)复查受影响目标，说明未跑的项目与原因。工程任务在 [tasks.toml](xtask/tasks.toml) 声明，协作约定见 [AGENTS.md](AGENTS.md)。

## 发布前

跟随最新 stable Rust。主线允许破坏性变更，切换时同步迁移调用方、测试和示例，删除旧实现、别名和双写路径。历史复现实验标明依赖来源。需要保留用户数据时由应用提供可核验的一次性转换，运行路径只维护当前格式。请在[变更记录](docs/releases/changelog.md)写明替换方式。每个正式 crate 独立版本化，维护各自的 README、CHANGELOG 和标准元数据。`cargo xtask release-check` 只做预检。打标签、上传 crate 和创建 GitHub Release 由维护者分别执行。

## Licensing and contributions

- **Source code** under `crates/`, `xtask/`, `benchmarks/`, `tools/`, and code examples is licensed under **MIT OR Apache-2.0** (`LICENSE-MIT`, `LICENSE-APACHE`).
- **Standards and documentation** under `specs/` and `docs/` are licensed under **CC-BY-4.0** (`specs/LICENSE`).
- Contributions are accepted under those same licenses. Please sign off every commit with the Developer Certificate of Origin (DCO), using `git commit -s` (or adding `Signed-off-by: Your Name <you@example.com>` to the commit message):
  ```sh
  git commit -s -m "your message"
  ```
  Your sign-off certifies that you have the right to submit the contribution under the applicable project license. By submitting a pull request or patch you agree to license your contribution under the project's current licenses for that path.
- See [`docs/legal/trademark.md`](docs/legal/trademark.md) for the project name and official conformance mark policy.
