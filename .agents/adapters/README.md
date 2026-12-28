# 原生接入与验证

先在仓库根运行 `cargo +stable xtask run harness` 检查声明。要验证一个客户端是否实际发现项目规则，再从 Meros 仓库根启动它，记录版本、可见角色和适用权限。下表列出已检查的客户端版本。接入路径见 [适配注册表](registry.toml)，权限要求与客户端限制见 [权限声明](../policies/permissions.toml)。

| 客户端 | 项目指令与技能 | 限权角色 |
| --- | --- | --- |
| OMP 19.4.10 | 原生发现 `AGENTS.md` 和 `.agents/skills/` | [`.omp/agents/`](../../.omp/agents/) |
| Claude Code 2.1.341 | `AGENTS.md` 由 **Project instructions** 设置决定。项目技能通过 [`.claude/commands/`](../../.claude/commands/) 的同名命令引用 | [`.claude/agents/`](../../.claude/agents/) |
| OpenCode 2.5.1 | 原生发现 `AGENTS.md` 和 `.agents/skills/` | [`.opencode/agents/`](../../.opencode/agents/)，使用 v2 `permissions` |
| Codex 0.175.0 | 原生发现 `AGENTS.md` 和 `.agents/skills/` | 独立限权角色不受支持。自定义角色可关闭部分能力，仍继承父会话的沙箱、审批和 MCP。由具备对应限制的主会话读取共享角色并执行任务 |

前三个客户端各发现一次 `meros-build-research`、`meros-core-research`、`meros-docs-research`、`meros-test-research` 和 `meros-review`。它们通过普通文件指向同名 [共享角色](../roles/)。`meros-verify` 仅作为可移植角色，由获授权的主会话或受限环境按 [协作与交接](../protocols/collaboration.md) 执行。

项目权限取当前任务授权、角色约束、客户端实际权限和执行环境的交集。技能正文和 Claude 命令别名只提供指令入口。客户端的工具限制允许读取，但读取范围仍受任务约束。需要严格的文件系统、进程或联网隔离时，使用相应的沙箱或受限环境。

## 接入检查

维护时运行 `cargo xtask run harness`（任务见 [任务清单](../../xtask/tasks.toml)），核对角色 ID、描述、权限及角色和技能的正文指针。每个技能在 [共享技能目录](../skills/) 只定义一次。升级客户端或改变权限时，从仓库根复查实际发现结果、来源和工具权限，确认同名定义没有覆盖项目入口。静态检查仅覆盖仓库配置。

- **OMP**。用 `omp render-system --tool task --no-project --no-skills --no-rules` 核对五个角色各出现一次，并用 `omp render-system` 核对项目指令与技能。需要单独的只读调派会话时，可用 `omp --no-tools --tools=read,grep,glob,task` 启动，再核查实际子会话工具。参见 [OMP 角色发现](https://github.com/can1357/oh-my-pi/blob/v19.4.10/docs/task-agent-discovery.md)。
- **Claude Code**。在启用项目指令的会话中用 `/context all` 核对 `AGENTS.md` 的来源。在 `/` 补全中核对每个 `meros-*` 技能别名。请主会话调派 `meros-review`，让它仅从根 `Cargo.toml` 引用一项 workspace 配置。检查调用的角色、实际工具范围和返回的引用位置。参见 [Claude Code 子智能体](https://code.claude.com/docs/en/sub-agents) 和 [项目指令](https://code.claude.com/docs/en/memory#agents-md)。
- **OpenCode**。依次运行 `opencode debug agents` 和 `opencode api get /api/skill`，两条命令使用同一个本地服务。从仓库根核对五个 `subagent` 的有序否决规则及每个项目技能的唯一 ID 和来源。2.5.1 的独立冷查询可能返回空列表或不完整的清单。`debug agents` 等待初始化，查询技能时不要使用另起服务的 `--standalone`。参见 [技能冷启动记录](../knowledge/README.md)、[OpenCode 权限](https://opencode.ai/docs/permissions/) 和 [技能发现](https://opencode.ai/docs/skills/)。
- **Codex**。用 `codex debug prompt-input` 核对项目指令与项目技能各出现一次，并确认没有项目限权角色的原生定义。执行只读任务时先确认主会话有效权限，再读取对应共享角色。参见 [Codex 子智能体权限与配置](https://learn.chatgpt.com/docs/agent-configuration/subagents#approvals-and-sandbox-controls)。
