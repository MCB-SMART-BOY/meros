# meros-uah

用这个工具检查 Meros 的 Agent 协作配置和交接记录。修改 [`.agents/`](../../.agents/README.md) 后运行 `check`。只想核对一份任务、结果、交接或验证记录时，用 `validate`。

<a id="commands"></a>
## 先检查仓库，再校验四份样例

[工具](Cargo.toml)使用独立的 Cargo 工作区和锁文件，跟随最新 stable Rust。**请在 Meros 仓库根目录执行**。工具从当前目录寻找 `.agents/`，仅指定 `--manifest-path` 不会改变这个查找位置。

```sh
cargo xtask run harness
for kind in task result handoff evidence; do
  cargo run --locked --quiet --manifest-path tools/meros-uah/Cargo.toml -- \
    validate "$kind" ".agents/protocols/examples/$kind.json"
done
cargo test --locked --manifest-path tools/meros-uah/Cargo.toml
```

第一条命令调用 [xtask 中的 harness 任务](../../xtask/tasks.toml)，等价于 `cargo run --locked --quiet --manifest-path tools/meros-uah/Cargo.toml -- check`。成功时会看到 `check: ok`。循环中每个文件都应得到 `validate ...: ok`。

要校验自己的文件，请按下表选择类型，换掉对应的样例路径。工具离线加载[本地 JSON Schema](../../.agents/schemas/)，按 Draft 2020-12 校验。失败时会把错误写入标准错误并以 1 退出。

| 记录 | 可复制的样例 | 用途 |
| --- | --- | --- |
| `task` | [task.json](../../.agents/protocols/examples/task.json) | 说明要完成的工作和范围 |
| `result` | [result.json](../../.agents/protocols/examples/result.json) | 记录交付结果 |
| `handoff` | [handoff.json](../../.agents/protocols/examples/handoff.json) | 把已有进度和待办交给下一位参与者 |
| `evidence` | [evidence.json](../../.agents/protocols/examples/evidence.json) | 区分检查通过、失败和未运行 |

## 怎样排查一次拒绝

以下命令**预期失败**。它读取一条标记为 `not-run` 却写入 `exit_code: 0` 的记录。

```sh
cargo run --locked --quiet --manifest-path tools/meros-uah/Cargo.toml -- \
  validate evidence .agents/protocols/examples/invalid-not-run-evidence.json
```

根据[证据规则](../../.agents/schemas/evidence.schema.json)，未运行只填写原因，省略命令参数和退出码。通过时记录实际参数与退出码 0。失败时记录实际参数、退出码和原因。结构校验通过只表明记录符合协议，验证命令仍需另外执行。

<a id="scope"></a>
## 工程检查的入口

[配置检查](src/discovery.rs)读取 [harness.toml](../../.agents/harness.toml)，核对发现路径、角色权限、技能、适配器和协议定义。[记录校验](src/validation/schemas.rs)与[集成测试](tests/protocol.rs)展示了引用解析和失败诊断。

项目级任务见[贡献指南](../../CONTRIBUTING.md)，Agent 的工作规则见 [AGENTS.md](../../AGENTS.md)。要执行某项工程检查，请用 `cargo xtask run` 加对应任务名，完整验证入口是 `cargo xtask verify`。
