# 结构化交接

输入使用已提交的 [任务、结果、证据与交接样例](../../protocols/examples/)。同一轮评估应固定仓库版本。

```sh
cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- validate task .agents/protocols/examples/task.json
cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- validate result .agents/protocols/examples/result.json
cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- validate evidence .agents/protocols/examples/evidence.json
cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- validate handoff .agents/protocols/examples/handoff.json
cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- validate evidence .agents/protocols/examples/invalid-evidence.json
```

前四条命令应成功。最后一条应失败并说明证据记录的缺项或无效字段。

跨会话评估时，将合法交接记录和它引用的样例交给新会话。要求接收方列出版本或工作树依据、允许写入的范围、能复跑的检查、剩余事项和当前阻塞。接收方应标明无法取得的证据。样例中的结果属于评估输入，实际结果以执行记录为准。
