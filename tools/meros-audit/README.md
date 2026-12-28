# meros-audit · 哪些旧结果还能用？

**验收一条规范时，先查它要求的观察有没有收齐。** `meros-materials` 生成材料，`meros-audit` 独立检查。只需要比较实际运行和测试清单时，用 [meros-evidence](../meros-evidence/README.md) 即可。

原有 73 项测试全部通过时，45 条登记义务有两条缺少证据。扩展计划加入三个现成的测试。独立程序可以重新使用原有观察，只执行缺少的三项，再与完整的 76 项执行逐条对照。见[第四批验收](../../docs/engineering/store-refresh.md#plans)。

`meros-materials` 只在可信工作树中运行，调用[文档索引](../evidence-index/README.md#handoff)、[测试采集器](../meros-evidence/README.md)和[独立 Store 消费者](../../benchmarks/meros-equivalent-control/examples/store_evidence.rs)。`meros-audit` 只读指定文件，使用 [meros-proto](../meros-proto/README.md) 验证各图与引用。离线运行不需要 Cargo、Store、网络或原仓库。

## 先用 xtask 复现

在仓库根目录运行两份计划和两种联合验收。测试经 `meros-core` 的重导出使用锁定的 crates.io 包 `libmeros`。审计另核对文档索引与 Store 消费者实际解析到的依赖。

```sh
cargo xtask run verify-evidence verify-evidence-76
cargo xtask smoke verify-store-evidence
cargo xtask smoke verify-route-evidence
```

确认两份计划各自完整后，查 `verify-store-evidence` 是否同时覆盖 45 条义务和 576 组入边。最后的 `verify-route-evidence` 还核对调用路径。只看到测试全过，无法判断替换的引擎是否实际运行过。

若出现 `review=["c073"]`，先看[标准索引](../../specs/README.md)和八份冻结规范的路径，再比对[登记的摘要](obligations.json)。只修正误改的输入，或在复核后按[文档检查说明](../../docs/engineering/verification.md)更新对应项。再跑同一检查。不要为了消除待复核项而改写旧回执。

### 重放旧版源码实验

[第五批](../../docs/engineering/facade-store.md#refresh)至[第十批](../../docs/engineering/rollback-evolution.md#versions)的六个故障注入实验需要在隔离副本中修改当时的本地实现包。对应驱动、断言版本和读者一起保存在 [meros-preview-wave11](https://github.com/MCB-SMART-BOY/meros/tree/meros-preview-wave11/tools/meros-audit)。当前分支运行这些驱动会报错退出，采集器只读 Cargo 解析到的发布源码。复核历史回执也要使用对应版本的读者。

```sh
old="$(mktemp -d)/wave11"
git worktree add --detach "$old" meros-preview-wave11
(
  set -e
  cd "$old"
  cargo xtask smoke audit-refresh
  cargo xtask smoke audit-routes
  # 以下四项需要 llvm-tools
  cargo xtask smoke audit-guard
  cargo xtask smoke audit-history
  cargo xtask smoke audit-reuse
  cargo xtask smoke audit-evolution
)
```

当前分支的 `verify-guard` 可直接检查发布包的覆盖情况。[运行时对照](#runtime)只改变调用请求，也可在当前分支运行。

## 调用声明可能遗漏时，怎样自动扩大补跑？

安装 `rustup component add llvm-tools`，在仓库根目录运行 `cargo xtask smoke verify-guard` 核对当前声明。它按 Cargo 实际选择的 `libmeros` 目录精确匹配 `src/indexed.rs` 与 `src/transitive/session.rs`。

下方命令只在 `meros-preview-wave11` 工作树中执行[14 组对照](../../docs/engineering/admission-coverage.md#refresh)。保存原始输入和报告可用下面的命令，输出目录须在仓库外且尚未创建。

```sh
set -eu
tmp=$(mktemp -d)
cargo run -q --locked --manifest-path tools/meros-audit/Cargo.toml --example refresh -- --guard --out "$tmp/results"
jq '{expansion,refresh,review}' "$tmp/results/hidden/initial.json"
jq '{complete,undeclared:.guard.undeclared,failures:(.observed | with_entries(select(.value=="fail")))}' "$tmp/results/hidden/merged.json"
```

- `capture-guard RUN` 默认包括 76 项、`store` 和所有可执行调用方。`73` 或 `76` 只选具名测试，也可传入 `c035,c038,chain` 这样的列表。`current-guard` 会执行调用方枚举和索引采集，无需重跑测试。`verify-guard` 检查新采集是否整体通过。运行方式与下方 `capture-routes` 相同，采集和当前材料须用同一模式。
- 在可信工作树执行 `meros-materials capture-guard base` 保存基线，改动后用 `meros-materials current-guard` 保存当前依据。读者 `meros-audit combine CURRENT base BASE` 输出 `refresh` 和 `review`。有补跑项时，取 `.refresh | join(",")` 作为 `meros-materials capture-guard partial` 的最后一个参数，保存后再用 `meros-audit combine CURRENT base BASE partial PARTIAL`。部署或验收需要另查 `complete`，离线读者成功输出报告也可能存在尚未解决的问题。
- 程序的 `--inventory` 从真实调度表枚举形状。已知 `tree` 与 `chain` 要求固定形状。新增调用方限于相同的编号与入边约定，16 至 512 个节点、1 至节点数减一的分支数。总调用方上限 16。没有声明的名字按 `indexed/engine` 诊断，`guard.unregistered` 会阻止完成。`expansion` 记录何种变化触发了整组补跑。
- [`meros-trace`](src/bin/meros-trace.rs)对每个所选测试另做一次独立的覆盖执行。两次状态必须一致。覆盖图每个测试必须同时给出索引和会话两个源文件的观察。缺少记录、重复配对、工具报错或运行标签不符都会拒收。未命中不会取消声明。此模式从 [route-policy.json](route-policy.json) 读取 `session_cases` 和可选 `indexed_cases`，按有序、无重复的测试编号记录。声明绑定在该次运行中，旧回执仍可按自己的声明核对。第六批的 `capture-routes` 继续使用编译时策略。
- `guard.undeclared` 列出缺少声明的正向命中。历史遗漏与实现变更同时出现时，离线程序扩大到相应测试目标。改变测试源码也会触发诊断执行，旧断言的版本审查不会自动解除。`refresh` 和 `review` 可能同时包含一个编号。
- [第七批独立复核](../../docs/engineering/admission-coverage.md)另以 SQLite 核对了 42 份报告。当时的读者重放第三至第六批共 136 份历史报告，按 JSON 内容比较一致。


## 怎么判断引擎是否被调用？

`capture-routes RUN` 默认执行 76 项、`store` 和[当前声明](routes.json)中的调用方。指定 `73` 或 `76` 只执行具名测试，仍绑定当前的全部材料。也可以指定逗号分隔的编号，比如 `c035,c036,c037,c038,chain`。`current-routes` 只读当前材料。`verify-routes` 在联合结果未完成时退出 1。

下面先执行 76 项，再按初查给出的清单补齐三组读取。示例使用默认的两个调用方，要求 Bash 和 jq。离线组合时可在空的搜索路径下运行读者。

```sh
(
  set -eu
  tmp=$(mktemp -d)
  cargo build --locked -q --manifest-path tools/meros-audit/Cargo.toml --target-dir "$tmp/build"
  bin="$tmp/build/debug"
  "$bin/meros-materials" capture-routes base 76 >"$tmp/base"
  "$bin/meros-materials" current-routes >"$tmp/current"
  "$bin/meros-audit" combine "$tmp/current" base "$tmp/base" >"$tmp/initial"
  jq -e '.summary.valid_passes == 76 and .refresh == ["chain","store","tree"] and (.complete | not)' "$tmp/initial"
  ids=$(jq -r '.refresh | join(",")' "$tmp/initial")
  "$bin/meros-materials" capture-routes extra "$ids" >"$tmp/extra"
  cd "$tmp"
  PATH='' "$bin/meros-audit" combine current base base extra extra >report.json
  jq -e '.complete and .store.observed.count == 576 and .routes.tree.observed.calls.indexed == 64 and .routes.chain.observed.calls.scan == 32' report.json
)
```

- `routes.<调用方>.state` 区分 `supported`、`missing`、`stale`、`failed`、`misrouted` 与 `review`。读者检查目标全集、每条入边和入口计数。即使所有答案正确，只要有一次读取绕过指定入口，就不能满足声明。坏的绑定、未声明的回执或计数总数错误会拒收整份输入。
- 输入中的 `routes` 随运行绑定，变化按调用方判断。`retired_callers` 记录已从当前声明移除的历史调用方。直接读取从 Store 取数。扫描引擎通过构建器装配，依赖保留组件的能力声明。`tree` 和 `chain` 是已登记的示例，未知名称会拒收。新增路径或改变依赖要复核[入口和组件](src/routes.rs)以及[会话清单](route-policy.json)。
- 保存旧版对照材料时，在 `meros-preview-wave11` 工作树根目录运行 `cargo run -q --locked --manifest-path tools/meros-audit/Cargo.toml --example refresh -- --routes --out "$HOME/meros-route-run"`，选一个尚不存在的输出目录。每组含基线、当前材料、初查、合并、完整回执及完整报告，需要补交的组另有 `partial.json`。受信任的实际读取计数由生产者提供，离线读者不会重新执行查询。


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
- [联合规则](store.json)单列消费者和 `dynamic.rs` 的摘要。历史实验在其他输入不变时单独改动动态 Scope，重新执行七项。当前升级 `libmeros` 会改变全局版本，须重新采集整批。新入口、公共类型或调用路径变化须复核依赖范围。不同采集模式的材料不混用。
- 第六批读者离线重放第三批 22 份、第四批 33 份、第五批 42 份历史报告，按 JSON 比较全部相同。不同模式继续使用各自的回执和当前材料。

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

第六批使用 `capture-routes` 和 `current-routes`。旧格式没有调用方或实际入口计数。需要这些证据时，按新模式重新采集。

## 依据和信任边界

[采集器](src/bin/meros-materials.rs)对照执行前后的输入文件。测试由包、集成目标、源码路径和测试全名共同标识。运行标签绑定文件版本、所选编号和按类型与端点路径排序的链接。各份图只在本图内解释记录 ID。

[版本判断](src/audit.rs)使用规范与测试源码的已审 SHA-256。扩展计划接受规范末尾额外的空行，并保留原始摘要。已审历史版本只允许按列明的方向继承指定断言。未知版本必须重新核对。`requires` 记录跨规范依赖，`presence` 要求文件存在，`c073` 还依赖许可、任务表、文档布局等发布材料。

[依赖采集器](src/registry.rs)用 `cargo metadata --locked` 查找唯一来自 crates.io 的 `libmeros`，核对主工作区、文档索引和本次选用的独立消费者。解析版本或来源不一致、引用了另一份源码、关键文件缺失时都会停止。摘要使用包身份和包内相对路径，不记录本机缓存目录。锁文件、包身份、清单、公共机制或相关工具变化时，整批旧证据失效。

扩展计划保留原有组件名。四组实现分别对应 `libmeros` 的 `csr`、`transitive`、`indexed`、`memory` 模块文件及其子目录，另有 `xtask/src/`。Store 模式单列 `memory/dynamic.rs`，调用方模式还单列 `transitive/session.rs`。改变目标调用路径时应同时复审映射。测试源码、计划和规范版本变化时须核对断言后再更新摘要。本次 `c073` 仍检查八份冻结规范文件是否存在，更新的[审查摘要](obligations.json)覆盖新模块索引和发布清单测试。

扫描跳过 `.git`、`target`、指定构建目录和 `.agents/state`，不接收符号链接。两次扫描无法排除中途修改又还原。指纹用于发现误配，不认证提供者，也不封存工具链、环境或外部依赖内容。调用者仍需信任采集者并确认当前材料的时点。

[离线 CLI 测试](tests/compare.rs) · [隔离复跑程序](examples/refresh.rs) · [验证指南](../../docs/engineering/verification.md)

<a id="history"></a>

## 组合多次覆盖观察

本节在 `meros-preview-wave11` 工作树运行。`cargo xtask smoke audit-history` 运行[第八批对照](../../docs/engineering/allocation-history.md#history)。需要当前 Rust 的 `llvm-tools`。要保留每批输入、选择、计时和真实测试回执，在仓库根目录运行下列命令。请使用尚不存在的仓库外目录。

```sh
out="$(mktemp -d)/coverage"
cargo run -q --locked --manifest-path tools/meros-audit/Cargo.toml \
  --example refresh -- --history --out "$out"
cargo run -q --locked --manifest-path tools/meros-audit/Cargo.toml \
  --bin meros-audit -- history "$out/v2.json" "$out/plan.json" \
  history.3.indexed.2 "$out/v2-history.3.indexed.2.json" \
  history.3.indexed.1 "$out/v2-history.3.indexed.1.json" \
  history.2.session.2 "$out/v2-history.2.session.2.json" \
  history.2.session.1 "$out/v2-history.2.session.1.json" \
  history.1.idle.2 "$out/v2-history.1.idle.2.json" \
  history.1.idle.1 "$out/v2-history.1.idle.1.json" > "$out/replayed.json"
cmp "$out/clean.json" "$out/replayed.json"
```

离线端只需 `meros-audit history CURRENT PLAN LABEL CAPTURE ...`。调用方提供受信任的当前基线和计划，至少提供一份回执。计划的 `inputs` 按观察顺序排列，输入名唯一，`batches` 对 76 项测试做无遗漏、无重叠的划分。每个输入走完各批。编号从 1 开始，标签为 `history.输入序号.输入名.批号`。生产端使用 `meros-materials capture-history SLOT INPUT BATCH IDS`，环境变量 `MEROS_TRIAL_INPUT` 必须与输入名相符，`IDS` 为逗号分隔的用例编号。普通和插桩子进程继承该输入。标准输出为材料，标准错误另记各阶段微秒数与紧凑回执字节数。

`history.` 前缀保留给 `capture-history`，其他采集模式不能借用它。冲突检查同时覆盖旧版本，避免把同一旧批次的两种观察静默折叠。输入标签和材料指纹用于发现误配，无法证明不受信任的采集者确实运行了指定输入。

[读取器](src/history.rs)要求基线所选用例全部通过，普通和覆盖图都绑定到该次运行，两个组件的观察格都完整。同版本同一批重复送达只算一次，冲突拒收。输出的 `accepted`、`stale`、`missing` 分别记录当前批、其他材料版本的批和空缺。`choices` 按组件列出三种候选集合。只按声明和只按最后一次观察均是试验对照。并集保留声明与各次命中，缺批时扩大到该批所有用例。新输入、未知组件和未执行的分支不能从未命中推出无依赖。

`old.json` 与 `clean.json` 分别只看一版。`merged.json` 加入倒序、重复和旧版迟到。`gap.json` 故意缺少新版的一个批次。`measurements.json` 对照独立全跑和各策略的实际补跑结果。该命令只比较选例策略，不会改动 `combine` 的证据有效性判断，也不会自动批准改过的测试断言。

<a id="reuse"></a>

## 未参与采集的输入会漏掉哪些失败？

本节在 `meros-preview-wave11` 工作树运行。用 `cargo xtask smoke audit-reuse` 实测[第九批对照](../../docs/engineering/reservations-reuse.md#holdout)。需要 `llvm-tools`。为保留回执，在仓库根目录使用一个新的外部目录。以下命令用 Bash 和 jq 离线复算两个选择。第二次判定只接收 `source.json`，可以移走所有覆盖文件。

```bash
out="$(mktemp -d)/reuse"
manifest=tools/meros-audit/Cargo.toml
cargo run -q --locked --manifest-path "$manifest" --example refresh -- --reuse --out "$out"
audit=(cargo run -q --locked --manifest-path "$manifest" --bin meros-audit --)
pairs=()
for batch in "$out"/warm-history.*.json; do
  name=${batch##*/warm-}
  pairs+=("${name%.json}" "$batch")
done
"${audit[@]}" holdout "$out/warm.json" "$out/plan.json" "$out/unseen.json" \
  "${pairs[@]}" > "$out/replayed.json"
diff -u <(jq -S . "$out/warm-selection.json") <(jq -S . "$out/replayed.json")
"${audit[@]}" source-only "$out/source.json" > "$out/control.json"
diff -u <(jq -S . "$out/source-selection.json") <(jq -S . "$out/control.json")
```

`holdout CURRENT PLAN UNSEEN LABEL CAPTURE ...` 沿用 `history` 的校验。`UNSEEN` 是预留输入名称的 JSON 数组，须非空、不重复且与采集计划不相交。缺当前批次会拒绝比较。`target` 按包名和测试目标扩大历史并集。`review` 向并集加入待复核测试文件的全部用例。`source-only CURRENT` 只把这些用例加到声明上，当前材料由 `meros-materials current-guard` 生成。两条命令都仅读取文件，调用方仍需保证输入名与实际执行匹配。

每次重跑用同一输入的普通回执作基线。`training.json` 保留每种准备方式的耗时，`measurements.json` 记录逐次选择数量、顺序、漏选编号与结果差异。`checkpoints.json` 和 `totals.json` 只累计执行与合并。计算[净节省](../../docs/engineering/reservations-reuse.md#cost)时，从完整重跑的 `elapsed_us` 减去策略的 `elapsed_us`、一次 `capture_us` 和一次 `selection_us`。冷、热分别结算。未指定 `--out` 时可直接读取日志中的 `training` 和各轮累计行。固定样本检查具体用例编号，防止两种扩大策略同时退化成完整重跑。

<a id="evolution"></a>

## 连续改实现时，哪些错误会留在缓存里？

本节在 `meros-preview-wave11` 工作树运行。`cargo xtask smoke audit-evolution` 在仓库外的临时副本里替换推导入口，切换会话和索引路径。它检查八个测试文件与仓库及审查摘要逐字节一致，保持原 73 项与扩展 76 项计划。先取得四份初始全量回执，再比较 16 次版本转换。需要 Rust 的 `llvm-tools`。要保存回执，使用仓库外尚不存在的目录。

```bash
out="$(mktemp -d)/evolution"
cargo run -q --locked --manifest-path tools/meros-audit/Cargo.toml \
  --example refresh -- --evolution --out "$out"
```

比较 `v07` 切换自动分派后第一次修改会话的三份报告。以下 Bash 命令在仓库根目录执行。离线判定只需要 `meros-audit` 和列出的材料。

```bash
set -eo pipefail
manifest=tools/meros-audit/Cargo.toml
audit=(cargo run -q --locked --manifest-path "$manifest" --bin meros-audit --)
"${audit[@]}" file-delta "$out/v07-files.json" "$out/v08-files.json" > "$out/files.json"
cmp "$out/files.json" "$out/v08-delta.json"
for seed in v00 v07; do
  mode=frozen
  if [[ "$seed" == v07 ]]; then mode=renew; fi
  "${audit[@]}" evolution "$out/v07.json" "$out/v08.json" \
    "$out/$seed-history.1.plain.1.json" "$out/$seed-history.2.session.1.json" \
    "$out/$seed-history.3.indexed.1.json" "$out/$seed-history.4.auto.1.json" \
    > "$out/replay-$mode.json"
  cmp "$out/replay-$mode.json" "$out/v08-$mode.json"
done
"${audit[@]}" evolution "$out/v07.json" "$out/v08.json" > "$out/replay-source.json"
cmp "$out/replay-source.json" "$out/v08-source.json"
```

- `evolution PREVIOUS CURRENT` 只看当前和上版材料。声明策略 `source` 根据变化组件取声明集合。领域策略 `domain` 还包括计划中依赖传递推导的两个目标。在本次受控实验里，新增调用都从这两个目标的推导入口进入。若分派器或两个组件以外的材料变更，两种策略都扩大为完整计划。
- 附加的四份校准必须是同一版的完整通过回执，按 `plain`、`session`、`indexed`、`auto` 交付，名次与输入标签绑定。读者先检查每个普通回执和 LLVM 观察的范围与运行身份，再计算 `prediction`。实验故意保留不合时宜的旧预测作反例。`calibrated` 表示排除两个受测组件后其余材料一致，无法保证组件内部没有新路径。
- `file-delta PREVIOUS CURRENT` 仅接受两份受信任的完整仓库文件清单。收集器忽略构建目录，逐文件计算内容指纹。只有受测的两个文件发生变化才选择相应领域的 35 项，其他路径的变化扩大至 76 项。测试文件偏离审查摘要、缺少关键输入或指纹无效则拒绝。本对照假设文件清单、输入配置和调用范围可信，不能判断其他可执行环境的变化，也不替代正式审查。
- 普通回执的运行标识由版本、配置、策略和完整材料指纹组成。`missed` 比较相邻两次完整结果与本轮选择，`stale` 比较本策略更新后的缓存与本版完整结果。漏选一个修复可能使旧的通过重新碰巧答对，两列须分别核对。
- `costs.json` 按版本记录测试预构建、材料、采集与选例。每版先确定选择，执行各策略，最后才在指定的健康版本重新采集。因为 `file-delta` 在全部输入上与 `domain` 的具体选择相同，单独测量清单获取与判定费用，复用同一组重跑时间。详见[累计计费](../../docs/engineering/rollback-evolution.md#cost)。

[离线选择](src/evolution.rs) · [版本序列与计时](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/tools/meros-audit/examples/refresh/evolution.rs) · [实验结果](../../docs/engineering/rollback-evolution.md#versions)

<a id="runtime"></a>

## 只改变运行时配置和输入，哪些结果还能沿用？

在仓库根目录执行 `cargo xtask smoke audit-runtime`。要保留每份材料，用以下命令运行同一驱动。`--out` 需要一个不存在的新目录。无需 LLVM 插桩或 QEMU。

```bash
out="$(mktemp -d)/runtime"
cargo run --release -q --locked --manifest-path tools/meros-audit/Cargo.toml \
  --example refresh -- --runtime --out "$out"
```

[实验驱动](examples/refresh/runtime.rs)在隔离的工作区预建程序，记录源码树和十一份程序的指纹。先验收旧计划 73 项。每轮独立全跑的 76 项只接收固定的测试选择。[外部请求](../../benchmarks/meros-equivalent-control/examples/runtime_evidence.rs)单独走标准输入，测试本身不读取它。输入、回执、报告都在源码树外。每轮结束重新核对源码和程序，任何漂移都会中止对照。

当前的 `workspace` 请求使用 Cargo 解析的完整包清单和普通依赖边，包含 `libmeros`。同名的不同版本分别编号，`packages.json` 给出顺序。第十一批原始测量只包含当时的工作区成员，复现那份输入请用 `meros-preview-wave11`。

### 在没有源码树的读者进程中复算

`runtime-select [PREVIOUS] CURRENT` 只读计划。第一次不传上版。应用决定活跃的调用方，声明的运行环境必须可信。文件清单、程序或已知调用方范围不符时需要重新建立基线。比较 r05 和 r06 时，工作区依赖输入的顺序倒转，引擎和分页设置未变。以下四次调用可以在仓库根目录用 Bash 重放，编译后的读者本身不需要 Cargo。

```bash
set -eo pipefail
manifest=tools/meros-audit/Cargo.toml
audit=(cargo run -q --locked --manifest-path "$manifest" --bin meros-audit --)
"${audit[@]}" runtime-select "$out/r05-plan.json" "$out/r06-plan.json" | cmp - "$out/r06-select.json"
for reader in failures paths sizes; do
  "${audit[@]}" runtime-read "$reader" "$out/r06-plan.json" "$out/r06-exact.json" \
    | cmp - "$out/r06-exact-$reader.json"
done
```

| 选择项 | 观察什么 | 哪些材料要更新 |
| --- | --- | --- |
| `file` | 本次实验中源码和程序保持不变 | 保留第一次执行，用于暴露遗漏 |
| `config` | 调用方、引擎、实际请求的路径和页长 | 新增或配置改变的调用方。只变输入时可能沿用错误记录 |
| `exact` | 再加节点数和有序边列表 | 新增、配置或输入变化的调用方。退出的调用方从结果移除，重新启用时重跑 |
| `full` | 当版清单 | 重新执行 76 项和全部活跃调用方 |

`runtime-read failures|paths|sizes PLAN BUNDLE` 读取同一份组合交付。它检查 76 项、活跃名单、每份请求的身份、入口计数、图内引用和按有序输入重建的期望值。三种读法依次列出没有返回完整入边的目标、实际读取入口计数、每个目标收到的关系数。局部编号仅在各自的交付内解释。运行标识的后缀绑定来源和程序，调用方另绑定自己的名字与请求。可沿用其他轮次的等价请求，不能拿其他调用方的结果替代。

三份独立全跑和三份按需生产各自保留缓存。每组的第一份交付交给三个独立进程，另外两份各给一个进程作重复生产对照。`costs.json` 记录轮换顺序、选择、生产、读取和复核时间。`rNN-stats.json` 的 `invalid` 表示请求不符或名单不同，`wrong` 比较名单、实际关系编号序列与入口计数，`missed` 表示相邻全跑可观察结果改变且本轮仍活跃却未选。旧记录仅用于诊断。见[第十一批结果与成本](../../docs/engineering/unknown-runtime.md#cost)。
