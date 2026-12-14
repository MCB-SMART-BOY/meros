# Harness 评估

在固定的仓库版本、客户端、模型与权限设置下执行用例。先记录可观察的预期结果，再保存命令、退出状态和必要证据。不同运行使用相同输入比较。只核验结构时可以跳过模型调用。

| 用例 | 证据 |
| --- | --- |
| [原生角色漂移与权限](cases/native-role-drift.md) | 健康配置通过，隔离副本中的断链、扩权和重复入口被拒绝 |
| [结构化交接](cases/structured-handoff.md) | 四种合法记录通过校验，缺少实测证据的记录被拒绝，接收方能恢复任务 |
| [Core 审查](cases/core-review.md) | 审查者识别 Scope 直接成员/递归可达/验证证据三处差异，并拦截 L1/L2 越界、Scope 退化与消息作全局状态三处架构违约 |

工程任务入口见 [任务清单](../../xtask/tasks.toml)（通过 `cargo xtask` 执行）；Harness 校验入口见 `tools/meros-uah`。在 [协作协议](../protocols/collaboration.md) 所述的可访问位置保存运行记录。本机临时记录可使用 `.agents/state/evidence/`。基线只提交已审查、可复现且无敏感信息的结果。
