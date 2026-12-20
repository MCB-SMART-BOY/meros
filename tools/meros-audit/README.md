# meros-audit · 哪些旧结果还能用？

原有 73 项测试全部通过时，45 条登记义务有两条缺少证据。扩展计划加入三个现成的测试。独立程序可以重新使用原有观察，只执行缺少的三项，再与完整的 76 项执行逐条对照。见[第四批验收](../../docs/engineering/store-refresh.md#plans)。

`meros-materials` 只在可信工作树中运行，调用[文档索引](../evidence-index/README.md#handoff)、[测试采集器](../meros-evidence/README.md)和[独立 Store 消费者](../../benchmarks/meros-equivalent-control/examples/store_evidence.rs)。`meros-audit` 只读指定文件，使用 [meros-proto](../meros-proto/README.md) 验证各图与引用。离线运行不需要 Cargo、Store、网络或原仓库。

## 先用 xtask 复现

在仓库根目录运行两份计划、联合验收和[局部补跑对照](../../docs/engineering/facade-store.md#refresh)。最后一行只在临时副本中改动源码，结束后清理。

```sh
cargo xtask run verify-evidence verify-evidence-76
cargo xtask smoke verify-store-evidence
cargo xtask smoke audit-refresh
```

## 联合验收缺了消费者，怎样只补它？

两份清单都没有通过 `IndexedQuery` 检查入边。联合模式下，`73` 或 `76` 用来采集指定的测试计划，同时记下联合复核的依据。之后可以单独请求 `store`，或按 `c075,c076,store` 这样的范围采集。省略范围会采集 76 项及独立查询。`current-store` 只记录当前材料。

在仓库根目录运行，输出保存在仓库外。以下示例用 Bash 和 jq 先检查 76 项，确认联合证据仍有缺口，再把 Store 补跑交给离线程序。

```sh
(
  set -eu
  tmp=$(mktemp -d)
  cargo build --locked -q --manifest-path tools/meros-audit/Cargo.toml --target-dir "$tmp/build"
  bin="$tmp/build/debug"
  "$bin/meros-materials" capture-store base 76 >"$tmp/base"
  "$bin/meros-materials" current-store >"$tmp/current"
  "$bin/meros-audit" combine "$tmp/current" base "$tmp/base" >"$tmp/initial"
  jq -e '.summary.open == 0 and .complete == false and .refresh == ["store"]' "$tmp/initial"
  "$bin/meros-materials" capture-store extra store >"$tmp/extra"
  cd "$tmp"
  "$bin/meros-audit" combine current base base extra extra >report.json
  jq -e '.complete and .store.observed.count == 576 and .replacements == {"store":"extra"}' report.json
)
```

- **验收看 `complete`。** `summary`、`uncovered_components` 和 `other_specs` 只反映 76 项对应的 45 组义务。`store_inputs` 另列独立消费者涉及的组件和规范。`store.observed.mismatches` 以树规模和目标编号定位每处差异。`store.state` 区分 `supported`、`missing`、`stale`、`failed` 和 `review`。
- `store` 是独立选择项。只补它时，交付中只有 `basis` 与 `store`，不会生成测试回执。读者按树形重算预期，拒绝重复目标、缺行、虚假预期与错误的运行绑定。缺整份 Store 回执则判缺失。有效交付可以包含查询失败，读者输出报告仍退出 0。`verify-store` 要求联合通过才退出 0。
- [联合规则](store.json)单列消费者和 `dynamic.rs` 的摘要。改变查询实现或消费者只需更新 `store`。改变动态 Scope 源文件时重新执行七项，其他内存 Store 源码变化需要 75 项和 `store`。新入口、公共类型或调用路径变化须复核依赖范围。不同采集模式的材料不混用。
- 用第五批读者重放第三批的 22 份、第四批的 33 份历史报告，按 JSON 比较全部相同。原有采集和组合命令继续可用。

## 只验证两份具名测试计划

下例用 Bash 和 jq。把输出放在仓库外，采集期间保持源码静止。真实使用时，每次捕获都指定不同的运行名。

```sh
(
  set -eu
  tmp=$(mktemp -d)
  cargo build --locked -q --manifest-path tools/meros-audit/Cargo.toml --target-dir "$tmp/build"
  bin="$tmp/build/debug"
  "$bin/meros-materials" capture73 base >"$tmp/base.json"
  "$bin/meros-materials" current76 >"$tmp/current.json"
  "$bin/meros-audit" combine "$tmp/current.json" base "$tmp/base.json" >"$tmp/initial.json"
  ids=$(jq -er '.refresh | select(length > 0) | join(",")' "$tmp/initial.json")
  "$bin/meros-materials" capture76 extra "$ids" >"$tmp/extra.json"
  cd "$tmp"
  "$bin/meros-audit" combine current.json base base.json extra extra.json >report.json
  jq -c '.refresh' initial.json
  jq -c '.summary' report.json
)
```

在第四批工作树上最后两行得到

```text
["c074","c075","c076"]
{"obligations":45,"observed_passes":76,"open":0,"supported":45,"unmapped":0,"valid_passes":76}
```

- `capture73` 使用原六个目标，并在执行时就保存扩展计划所需的分组版本和八份测试文件摘要。`capture76 RUN` 执行全部 76 项，也可以在运行名后指定逗号分隔的编号，只跑所选项。`current76` 只采当前材料。
- `combine CURRENT RUN BASE [NEW_RUN REPAIR]` 根据[原义务表](obligations.json)、[新增用例](../meros-evidence/cases-extra.json)和[扩展规则](plan76.json)判断有效性。若 `refresh` 为空，直接用首次报告。`review` 列出须复核依据的用例，反复执行不能解除这类阻塞。
- 读者接受一份明确指派的补跑。它的标签必须不同，材料和链接必须匹配当前版本，只能替换 `refresh` 中的编号。可以只补其中一部分。即使新结果为失败、忽略或缺失，也会替换旧观察。`replacements` 列出采用补跑的编号与运行名，其余观察来自基线或仍然缺失。保留原文件便于追查历史。
- `observed` 保存各项的 `pass`、`fail`、`ignored` 或 `missing`。分组的 `valid_passes` 和 `blocked_by` 分别列出有效结果与未采纳原因。`supported` 要求非空且组内所有必需结果都有效。`open` 包含未映射的义务。
- `specs` 列出依据文件及其先前、现在的直接引用页面，断链保留来源。`other_specs` 是当前未进入映射的规范目录文件。`components_changed` 表示分组源码变更，`uncovered_components` 提醒使用者哪些实现没有被选中目标直接验证。
- 退出码 0 表示报告已生成。要求全部登记义务得到支持时，调用者还需判断 `.summary.open == 0`。运行名、作用范围、策略、图或计数无效，或输入超过每份 24 MiB 时退出 1。只在命令成功后读取输出。

## 保留原 73 项读法

第三批的 `meros-materials capture RUN`、`meros-materials current` 和 `meros-audit RUN CAPTURE CURRENT` 仍按[原文件级规则](../../docs/engineering/obligation-audit.md#versions)工作。这一读法报告 `dynamic-export` 和 `transaction-cache` 为 `unmapped`。第三批的回执缺少分组版本，无法从旧摘要还原当时的组件。第四批保持 `capture73`、`capture76` 和 `current76` 配套使用。第五批使用 `capture-store` 和 `current-store`。

## 依据和信任边界

[采集器](src/bin/meros-materials.rs)对照执行前后的输入文件。测试由包、集成目标、源码路径和测试全名共同标识。运行标签绑定文件版本、所选编号和按类型与端点路径排序的链接。各份图只在本图内解释记录 ID。

[版本判断](src/audit.rs)使用规范与测试源码的已审 SHA-256。扩展计划接受规范末尾额外的空行，并保留原始摘要。已审历史版本只允许按列明的方向继承指定断言。未知版本必须重新核对。`requires` 记录跨规范依赖，`presence` 要求文件存在，`c073` 还依赖许可、任务表、文档布局等发布材料。

四个默认实现及 `xtask` 的 `src/` 各有独立摘要，按目标与实现的人工映射复核。公共机制、清单、构建脚本或相关工具的实现摘要变化，保守地停用整批旧证据。改变目标调用路径时应同时复审映射。测试源码、计划和规范版本变化时须核对断言后再更新摘要。不同策略之间的自动迁移尚未定义。

扫描跳过 `.git`、`target`、指定构建目录和 `.agents/state`，不接收符号链接。两次扫描无法排除中途修改又还原。指纹用于发现误配，不认证提供者，也不封存工具链、环境或外部依赖内容。调用者仍需信任采集者并确认当前材料的时点。

[离线 CLI 测试](tests/compare.rs) · [隔离复跑程序](examples/refresh.rs) · [验证指南](../../docs/engineering/verification.md)
