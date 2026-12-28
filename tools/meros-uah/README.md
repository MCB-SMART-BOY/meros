# meros-uah

**先在本地检查交接记录是否自相矛盾。** 同事接手工作时，需要知道哪些测试通过了、哪些还没跑。如果一条记录同时写着「没有运行」和「退出码为 0」，就会让人误以为测试已经通过。`meros-uah` 能指出这类矛盾。

仓库把代码助手（Agent）的工作范围、协作规则和交接记录的格式放在 [`.agents/`](../../.agents/README.md)。改过这套配置时用 `check`，只想核对一份记录时用 `validate`。**工具只检查配置和记录，不执行记录里的命令。**

<a id="commands"></a>
## 先检查仓库，再校验四份样例

在 [Meros 仓库根目录](../../CONTRIBUTING.md)使用最新稳定版 Rust。无需启动客户端或提供账号。先核对有效记录，再做[预期失败的练习](#怎样排查一次拒绝)。若要核对一次真实测试是否覆盖全部计划，请另看[具名测试观察](../meros-evidence/README.md)。

按[贡献指南](../../CONTRIBUTING.md)准备最新稳定版 Rust，在 **Meros 仓库根目录**运行。第一条检查仓库配置，第二条单独检查一份[验证记录](../../.agents/protocols/examples/evidence.json)：

```sh
cargo xtask run harness
cargo run --locked --quiet --manifest-path tools/meros-uah/Cargo.toml -- validate evidence .agents/protocols/examples/evidence.json
```

第一条调用仓库的 [harness 任务](../../xtask/tasks.toml)，等价于 `cargo run --locked --quiet --manifest-path tools/meros-uah/Cargo.toml -- check`。成功时会看到 `check: ok`。第二条成功时会看到 `validate evidence: ok (.agents/protocols/examples/evidence.json)`。

[工具](Cargo.toml)独立管理依赖和锁文件。`--manifest-path` 告诉 Cargo 用哪份配置，单独的 `--` 之后是传给工具的参数。工具仍从当前目录寻找 `.agents/`，找不到规则文件时先确认所在目录。校验自己的记录时，把 `validate` 后的 `evidence` 换成下表相应类型，再换掉文件路径。

| 记录 | 可复制的样例 | 用途 |
| --- | --- | --- |
| `task` | [task.json](../../.agents/protocols/examples/task.json) | 说明要完成的工作和范围 |
| `result` | [result.json](../../.agents/protocols/examples/result.json) | 记录交付结果 |
| `handoff` | [handoff.json](../../.agents/protocols/examples/handoff.json) | 把已有进度和待办交给下一位参与者 |
| `evidence` | [evidence.json](../../.agents/protocols/examples/evidence.json) | 区分检查通过、失败和未运行 |

一次检查四份样例用 `cargo test --locked --manifest-path tools/meros-uah/Cargo.toml --test protocol`。这项[测试](tests/protocol.rs)还故意给出一份[标记通过却填了退出码 101 的记录](../../.agents/protocols/examples/invalid-evidence.json)，确认工具会拒绝它。中途出现这条错误是预期结果，请核对最后的测试结果。运行工具的全部测试用 `cargo test --locked --manifest-path tools/meros-uah/Cargo.toml`。

## 怎样排查一次拒绝

以下命令**预期失败**。它读取一条标记为 `not-run` 却写入 `exit_code: 0` 的记录。工具离线读取[本地格式规则（JSON Schema）](../../.agents/schemas/)，按 Draft 2020-12 校验。失败时把错误写入标准错误并以 1 退出。

```sh
cargo run --locked --quiet --manifest-path tools/meros-uah/Cargo.toml -- \
  validate evidence .agents/protocols/examples/invalid-not-run-evidence.json
```

根据[证据规则](../../.agents/schemas/evidence.schema.json)，未运行只填写原因，省略命令参数和退出码。通过时记录实际参数与退出码 0。失败时记录实际参数、退出码和原因。结构校验通过只表明记录符合协议，验证命令仍需另外执行。

<a id="scope"></a>
## 工程检查的入口

[配置检查](src/discovery.rs)读取 [harness.toml](../../.agents/harness.toml)，核对发现路径、角色权限、技能、适配器和协议定义。[记录校验](src/validation/schemas.rs)与[集成测试](tests/protocol.rs)展示了引用解析和失败诊断。

项目级任务见[贡献指南](../../CONTRIBUTING.md)，Agent 的工作规则见 [AGENTS.md](../../AGENTS.md)。要执行某项工程检查，请用 `cargo xtask run` 加对应任务名，完整验证入口是 `cargo xtask verify`。
