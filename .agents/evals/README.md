# Harness 评估

检查一条回执能否区分成功和未运行，可直接跑[离线反例](../../tools/meros-uah/README.md#怎样排查一次拒绝)。检查客户端是否发现角色，需要在固定的仓库版本、客户端、模型与权限设置下执行用例。先记录可观察的预期结果，再保存命令、退出状态和必要证据。不同运行使用相同输入比较。只核验结构时可以跳过模型调用。

| 用例 | 证据 |
| --- | --- |
| [原生角色漂移与权限](cases/native-role-drift.md) | 健康配置通过，隔离副本中的断链、扩权和重复入口被拒绝 |
| 技能发现与任务路由 | `cargo xtask run harness harness-tests` 检查技能名、描述和引用。`cargo test --locked -p xtask --test runner` 拒绝向 smoke 传入基准或向 bench 传入发布命令 |
| [结构化交接](cases/structured-handoff.md) | 四种合法记录通过校验，缺少实测证据的记录被拒绝，接收方能恢复任务 |
| [Core 审查](cases/core-review.md) | 审查者核对成员、可达性、验证证据和上层提案的适用边界，区分管理归属、图提交、耐久提交与格式变更 |

工程任务入口见 [任务清单](../../xtask/tasks.toml)（通过 `cargo xtask` 执行）；Harness 校验入口见 `tools/meros-uah`。在 [协作协议](../protocols/collaboration.md) 所述的可访问位置保存运行记录。本机临时记录可使用 `.agents/state/evidence/`。基线只提交已审查、可复现且无敏感信息的结果。
