# meros-audit · 哪些验证义务还有证据？

有 73 个通过结果，仍有两条规则在这份选集中找不到对应断言。换入旧版快照规范再跑一次，73 项仍然通过。比较旧回执和当前材料后，只有 65 项能继续使用。见[真实对照](../../docs/engineering/obligation-audit.md#live)。

这里有两个独立的可执行文件，共用一份[人工核对过的义务表](obligations.json)。`meros-materials` 在可信工作树中调用[文档索引](../evidence-index/README.md#handoff)和[测试采集器](../meros-evidence/README.md)。`meros-audit` 用 [meros-proto](../meros-proto/README.md) 检查两种交付，然后在离线目录中给出逐项判断。工具仅供仓库开发使用。

## 从仓库根目录运行

需要 Cargo 和可用的依赖。保持源码静止，把产物写到工作树外。`jq` 只用于查看结果。

```sh
tmp=$(mktemp -d)
cargo build --locked -q --manifest-path tools/meros-audit/Cargo.toml --target-dir "$tmp/build"
bin="$tmp/build/debug"
"$bin/meros-materials" capture demo >"$tmp/capture.json"
"$bin/meros-materials" current >"$tmp/current.json"
(
  cd "$tmp"
  "$bin/meros-audit" demo capture.json current.json >report.json
  jq -c '.summary' report.json
  jq -r '.obligations | to_entries[] | select(.value.state != "supported") | [.key, .value.state, .value.rule] | @tsv' report.json
)
```

本次在第三批源码上得到的摘要如下。

```json
{"obligations":45,"observed_passes":73,"open":2,"supported":43,"unmapped":2,"valid_passes":73}
```

`capture` 先从头建立索引并要求 `source_check=matched`，再执行六个集成测试目标，保留索引、材料版本和真实观察。`current` 只采索引和版本。要检查后来的改动，保留首次捕获，改动后重新执行 `current` 和离线命令即可。只要使用相同策略，读者无需原仓库、Store、Cargo 或联网。旧的裸回执无法补出当时的材料。

- `RUN` 是采集方提供的 1 至 128 字节 UTF-8 标签。测试回执中的运行名同时绑定输入表及按类型和两端路径排序的链接，允许图内编号变化。记录按各自交付解析，测试按包、目标、源码路径和函数全名与[清单](../meros-evidence/cases.json)匹配。
- `observed` 保存当时的 `pass`、`fail`、`ignored` 或 `missing`。`obligations` 按规则列出 `valid_passes` 和未采纳的逐项原因 `blocked_by`。`supported` 要求该组非空且每项都有效。`open` 包含 `unmapped`，后者表示当前选集没有对应断言。其他状态为 `review`、`stale`、`failed`、`missing`、`ignored`，按此顺序显示最先需要处理的原因。
- `specs` 列出映射涉及的规范及哪些文档先前、现在直接引用它们，断链也保留来源。`other_specs` 是当前未进入映射的规范目录文件。链接只能用于定位复核材料。
- 退出码 0 表示成功生成报告，可以仍有未完成项。需要全部有证据的调用方可自行执行 `jq -e '.summary.open == 0' "$tmp/report.json"`，这次基线会返回非零。运行名或策略不符、图或计数无效、重复结果、文件超过每份 24 MiB 等均报错退出。先检查退出码再使用文件。

## 策略和信任边界

[版本判断](src/audit.rs)比较执行时、复核时和人工核对时的规范与测试文件 SHA-256。任一所需规范或测试文件变动都需复核，即便只改了空格。`requires` 列跨规范条件，`presence` 只要求两次都存在。`c073` 另依赖发布元数据。变更映射时应重新读断言和规范，更新已核对的摘要、重建工具并重新采集。两个策略之间的历史转用尚未定义。

[采集器](src/bin/meros-materials.rs)检查两次文件清单，包含 `docs/`、`specs/` 的 Markdown、六份测试源码，以及工作区和相关工具的源码与构建清单。实现摘要变化会停用整批旧证据。发布信息另计文档布局、许可、规范文件存在性、模块标准、任务表及禁用路径等。采集跳过 `.git`、`target`、指定的构建目录和 `.agents/state`，不接收符号链接。只在可信仓库执行采集。

两次扫描无法排除中途改动后恢复，也没有封存工具链、环境变量、外部依赖内容或验证发件人身份。摘要用于发现误配。调用方仍需确认传入的当前材料来自所需时点，并信任提供者如实报告测试结果。离线复核不能发现一份从未收到的新计划。

[验证与复跑](../../docs/engineering/obligation-audit.md#verify) · [离线 CLI 测试](tests/compare.rs) · [工具依赖规则](../../docs/engineering/dependencies.md)
