# meros-evidence

**六个测试目标都执行成功，仍可能少跑一项。** 例如某个测试被标记为忽略，进程成功退出，也没有失败用例。要知道计划中的每个测试是否完成，需要核对名字和各自结果。已收到了回执的读者可直接看[离线核对](#offline)。

工具把每条具名观察和预先审定的清单对照。[原计划](cases.json)取自第二至第四轮试验，六个集成目标共 73 项。扩展计划保留全部原编号，再加[三个具名测试](cases-extra.json)，共 76 项，分布在八个目标中。完整项目检查仍用 `cargo xtask verify`。

## 在仓库根目录运行

```sh
cargo xtask run verify-evidence
cargo xtask run verify-evidence-76
```

先检查两条命令是否分别以 `verify-evidence: exit=0` 与 `verify-evidence-76: exit=0` 结束。第一条命令调用 `verify` 核对 73 项，第二条调用 `verify76` 核对 76 项。两者都在本次调用中运行测试，将观察编码为 [meros-proto](../meros-proto/README.md) 记录图，再从字节重新解析，检查完整图并核对计划。这两个入口不接受预先生成的回执。`cargo xtask evidence --check` 另行核对生成清单和版本。

测试仍从 `crates/meros-core/tests/` 运行。`meros-core` 重导出 `libmeros::composition`，测试使用 Cargo 锁定的发布实现。`c073` 继续在 `xtask` 检查发布材料。联合审计还会[核对依赖来源和源码版本](../meros-audit/README.md#依据和信任边界)。

对照不符时，先确认测试名、目标和过滤条件，用同一份计划重跑。不要删掉缺失项来凑齐总数。若两份计划都通过但还要判断能否支撑规范条款，转到[联合验收](../meros-audit/README.md)。

要把记录带走，在仓库根目录用 Bash 执行以下命令。正式使用时给每次执行单独的运行名并保存构建来源。只有采集命令成功后才能使用文件。

```sh
(
  set -eu
  tmp=$(mktemp -d)
  cargo build --locked --manifest-path tools/meros-evidence/Cargo.toml --target-dir "$tmp/build"
  tool="$tmp/build/debug/meros-evidence"
  "$tool" capture review-1 > "$tmp/receipt.json"
  cd "$tmp"
  "$tool" check review-1 < receipt.json
)
```

本次执行的标准输出为

```json
{"complete":true,"failed":[],"ignored":[],"missing":[],"passed":73,"planned":73,"run":"review-1","success":true,"unknown":[]}
```

| 命令 | 退出 0 表示什么 | 其他情况 |
| --- | --- | --- |
| `verify`、`verify76`、`check RUN`、`check76 RUN [ID,...]` | 指定范围中每项都通过 | 有合法报告但未全通过时仍输出报告并退出 2。无效输入或采集错误退出 1 |
| `capture RUN`、`capture76 RUN [ID,...]` | 收齐并核对了本次所选目标的具名报告，可以交给读者 | 即使有失败、缺项或忽略也能采集。无有效报告时退出 1 |
| `gaps`、`batch`、`plan` | 输入合法，已输出判定 | 失败、等待和当前未知都可以是合法答案。无效输入退出 1 |

`check` 仅读取标准输入和编译进程序的清单。`complete` 表示每个计划项都有通过或失败判定。显式忽略列入 `ignored`，完整采集中缺少的名字列入 `missing`。截断、汇总不符和上游异常会阻止本地采集发布，`unknown` 在该路径上为空。`success` 还要求零失败。命令返回 1 时诊断写入标准错误，调用方应丢弃标准输出，包括写入设备发生故障时可能留下的前缀。

## 只补跑扩展计划里的三项

[上一批复核](../../docs/engineering/obligation-audit.md#live)留下两条选集内无对应测试的义务。新增的 `c074` 检查动态 Scope 导出，`c075` 和 `c076` 检查事务内的热缓存与冷缓存。下面只执行这三项，再把回执交给离线读者。

```sh
(
  set -eu
  tmp=$(mktemp -d)
  cargo build --locked --manifest-path tools/meros-evidence/Cargo.toml --target-dir "$tmp/build"
  tool="$tmp/build/debug/meros-evidence"
  "$tool" capture76 follow-up c074,c075,c076 > "$tmp/extra.json"
  cd "$tmp"
  "$tool" check76 follow-up c074,c075,c076 < extra.json
)
```

```json
{"complete":true,"failed":[],"ignored":[],"missing":[],"passed":3,"planned":3,"run":"follow-up","success":true,"unknown":[]}
```

`capture76` 和 `check76` 都接受一个逗号分隔的编号列表。省略列表时使用全部 76 项，空列表、未知编号和重复编号都会报错。读者以调用方给出的清单为准。将 73 项全部通过的回执交给 `check76` 并省略列表，会得到三条 `missing`。单独核对补跑结果也只说明这三项通过。组合时还需要执行依据和版本判断，见 [meros-audit](../meros-audit/README.md)。

## 核对依据

- [采集器](src/capture.rs)按 Cargo 元数据复核包名、集成目标和源码相对路径，按目标分别执行 `cargo test --locked`，使用 Cargo 报告的构建目录中的 `meros-evidence` 子目录，默认是 `target/meros-evidence`，也支持单独指定 `CARGO_TARGET_DIR`。普通主机配置，与工作区的全特性运行分开。要求 libtest 的 `pretty` 格式、无颜色和单测试线程。原计划执行六个完整目标，要求零筛除。扩展计划按目标把所选函数全名传给 `--exact`，允许筛除选集外的用例。选定测试没有运行时，读者根据清单报告缺项。具名行、汇总和退出码必须一致。编译出错或输出格式不符合预期时停止。只对可信的本地代码运行。
- [回执](src/receipt.rs)只有 `run`、`count`、`graph` 三个字段。`run` 是非空标签，`count` 是观察数。图使用 `meros-trial/1` 和 `urn:example:meros:test-observations:1`。`pass`、`fail`、`ignored` 都是关系，每条通过 `package`、`target`、`source`、`test` 四个角色分别引用同种类的名字。每个名字最多 512 字节，同类去重，必须被引用。全图最多 365 条记录。
- 局部编号和行序均可变。读者按四个名字精确核对身份，拒绝未知测试、重复结果、悬空引用和错误数量。运行名相同不能证明来源、时间或源码相同，离线文件只适用于所记录的一次运行。验证现在的工作树请执行 `verify`。
- 调整测试时一并审查 `cases.json` 和 `cases-extra.json`。保持已有编号的含义，若改动计划规模，同步更新 `PLANNED`、`EXTENDED`、测试及说明。请独立审查新增、移除和重命名的原因。运行后的名单不能自行决定原本应该执行什么。

若要判断**规范修改后哪些通过记录仍可用**，请从 [`meros-materials`](../meros-audit/README.md) 开始。它把回执与文档索引、测试源码和实现等输入版本关联起来，供 `meros-audit` 按[审查过的义务](../meros-audit/obligations.json)离线复查。单份回执缺少这些材料。

保留[第三批复核](../../docs/engineering/obligation-audit.md#versions)时使用 `meros-materials capture RUN`。准备从 73 项扩充到 76 项时，先用 `meros-materials capture73 RUN` 按原计划执行，同时记录扩展复核所需的组件和测试版本。补跑用 `meros-materials capture76 RUN ID,...`。旧版故障注入命令 `cargo xtask smoke audit-refresh` 需要在 [meros-preview-wave11 工作树](../meros-audit/README.md#重放旧版源码实验)执行。

需要核对默认查询引擎时，使用[联合材料](../meros-audit/README.md)。`cargo xtask smoke verify-store-evidence` 同时核对 76 项和独立消费者交付的 576 次入边查询。`store` 只在联合采集和复核中表示这份观察。两份测试计划的编号与执行入口保持原样。

[按调用方复核](../../docs/engineering/budgets-routes.md#routes)用 `cargo xtask smoke verify-route-evidence`。除上述范围外还检查 `tree` 和 `chain`，它们只用于 `meros-materials capture-routes`。原 73 项和 76 项的测试编号、身份及通过条件不变。旧版 `cargo xtask smoke audit-routes` 只在 `meros-preview-wave11` 工作树运行。

[检查依赖漏登记](../../docs/engineering/admission-coverage.md#discovery)时，`cargo xtask smoke verify-guard` 会为同一批选定的测试另做逐项 LLVM 覆盖执行。每个覆盖进程的状态必须和普通回执一致。`meros-evidence` 的原始 73 项与 76 项计划继续独立运行，无需 LLVM 工具。

<a id="offline"></a>

## 离线判断三种交付

以下三个命令只读取指定文件。每份 JSON 输入、输出预算各为 4 MiB，拒绝重名键和非整数数字。各轮输入的字段与判定规则不同，不能直接混用。历史输入和对照程序见[第二批验收](../../docs/engineering/evidence-verification.md#replay)。

| 调用方式 | 依据和观察范围 |
| --- | --- |
| `gaps PLAN OBSERVATIONS` | [第二轮](../../docs/engineering/test-result-gaps.md#readers)的 `test-plan/1` 和 `test-observations/1`。这里 `complete` 描述报告是否完整。只有全部状态均纳入、采集结束且上游正常时才把缺项记为 `missing`，其余缺项归为 `unknown` |
| `batch CHECKPOINT EVENTS` | [第三轮](../../docs/engineering/batch-replay.md#rules)的 `schedule/1` 及事件数组。整批重试以后采用最高派发序号。历史、被替代和选中的尝试分别保留。另报重复数、历史完整、计划完成和成功 |
| `plan INPUT` | [第四轮](../../docs/engineering/plan-replay.md)的基线、变更、回执与可选时点。只推进到连续修订。`as_of`、`gap`、`reset` 均保留局部结论，只有 `confirmed` 才给出 `current` |

用仓库内的[真实重试样本](../../docs/proposals/examples/retry-release.json)和 jq 试运行。在这里 jq 只拆分输入、选取输出列。

```sh
(
  set -eu
  tmp=$(mktemp -d)
  sample=docs/proposals/examples/retry-release.json
  jq .checkpoint "$sample" > "$tmp/checkpoint"
  jq .events "$sample" > "$tmp/events"
  cargo run --locked -q --manifest-path tools/meros-evidence/Cargo.toml -- \
    batch "$tmp/checkpoint" "$tmp/events" > "$tmp/report"
  jq -c '{duplicates,complete,success,history_complete,passed}' "$tmp/report"
)
```

```json
{"duplicates":2,"complete":true,"success":true,"history_complete":true,"passed":["c073"]}
```

这些文件用于重放。工具不会派发重试、请求最新计划、认证来源或决定是否发布。`meros-evidence` 是未发布的独立 Rust 工具，调度规则和适配代码留在应用层。
