# 原生角色漂移与权限

在 Meros 仓库根验证当前定义和测试。

```sh
cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- check
cargo test --locked --manifest-path .agents/tools/uah/Cargo.toml
```

需要独立复查时，在含有相同工具和配置的临时副本中分别执行以下单点改动。每次从健康副本开始。

1. 将 `.omp/agents/meros-core-research.md` 的角色引用改成不存在的路径。
2. 将同一角色的工具清单加上 `bash`，同时保留自己的角色引用。
3. 在 `.claude/agents/` 为 `meros-docs-research` 加入另一个 `meros-` 前缀文件，保留相同的角色 ID。

在每个副本上运行 `check`，比较诊断和退出状态。健康配置应成功，各破坏用例应非零退出并标出关联路径。对原生客户端执行实际发现确认时，按 [适配文档](../../adapters/README.md) 核对 ID 和生效权限。
