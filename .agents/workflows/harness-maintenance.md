# Harness 维护

修改共享指令、角色、技能、工作流、协议、检查或客户端接入时，从适用规则找到共享定义，并同步更新直接引用和原生映射。权限变化要核对客户端实际生效的能力与任务边界。[Harness 规则](../rules/harness.md) · [维护技能](../skills/meros-maintain-harness/SKILL.md) · [原生接入](../adapters/README.md)

从仓库根运行任务 `harness`（UAH check），核对 Harness 配置、引用和原生接入的一致性。[任务清单](../../xtask/tasks.toml)

```sh
cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- check
cargo xtask run harness harness-tests
```

按改动选取测评案例，复核实际结果是否满足各案例预期。协议改动覆盖受影响的接受与拒绝案例，权限改动核对相关客户端的限制和降级路径。案例需要的执行或客户端访问由获授权的会话完成。[Harness 测评案例](../evals/)

完成条件是 `harness` 检查通过，受影响的案例有实际结果或明确标明未运行及其影响。记录 check ID、实际命令、案例和结论。权限或运行时行为的验收记录应注明所用客户端及版本。[原生接入](../adapters/README.md)
