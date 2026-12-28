# 73 项计划，72 项通过，缺的是哪一项？

**两个独立程序都找到了故意漏掉的用例。** 它们没有读取 Meros 源码，也没看到执行命令。它们只拿到了运行前保存的计划和运行后交付的具名结果。把同样的 72 条通过记录交给它们，计划是 73 项时，两者都报出同一个缺口。计划事先缩为 72 项时，两者都报告齐全。

正常基线实际运行了全部 73 项，全部通过。下面的缺口、日志损坏和失败都是对照实验。**发现一次交付里缺少结果，不能单凭这一点断定测试从未执行。**

[复现一个缺口](#replay) · [清单从哪里来](#plan) · [离线读者](#readers) · [实验结果](#results) · [实际读了哪份文件](#roots) · [成本与复跑](#cost)

<a id="replay"></a>

## 在仓库里复现一个缺口

[验证指南](verification.md)建议用 `derivation-reference` 检查两条路径先后中断时的推导结果。[任务清单](../../xtask/tasks.toml)选取整个 `derivation_reference` 目标。先列出这个目标的全部用例，再故意让执行命令少选一个。应用没有改动，执行命令仍会成功。

在仓库根目录用 Bash、Cargo、sed、sort、grep 和 comm 运行。这里限定为当前这个目标的八项具名测试，预期七项通过、一项被过滤。若列表、输出格式或汇总不符合这个小例子的前提，就停止比较。

```sh
set -euo pipefail
export LC_ALL=C CARGO_TERM_COLOR=never
work=$(mktemp -d)
test_cmd=(cargo test --locked -p meros-core --test derivation_reference)
"${test_cmd[@]}" -- --list --format terse > "$work/list"
sed -n 's/: test$//p' "$work/list" | sort -u > "$work/plan"
test "$(wc -l < "$work/plan")" -eq 8

omit=two_paths_distinguish_live_reachability_from_historical_products
"${test_cmd[@]}" -- --exact --skip "$omit" > "$work/log"
grep -Fq 'test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out;' "$work/log"
sed -n 's/^test \([^ ]*\) \.\.\. ok$/\1/p' "$work/log" | sort -u > "$work/observed"
test "$(wc -l < "$work/observed")" -eq 7
test -z "$(comm -13 "$work/plan" "$work/observed")"
comm -23 "$work/plan" "$work/observed"
```

```text
two_paths_distinguish_live_reachability_from_historical_products
```

最后一行的 `comm` 只读两份已排序的名字清单，找出计划里有、具名结果里没有的用例。它看不到 `omit`。这个小例子只处理已知其余七项全部通过的情况。若有失败或忽略，还要把它们算作已有记录。

<a id="plan"></a>

## 谁决定哪些用例应该运行？

本轮沿用[上次人工核对的六个集成测试目标](read-only-composition.md)，要求在同一构建配置下运行这六个目标列出的全部测试。此选择只约束本次实验。文档链接可以引路，不能单靠提及一份规范，就断定某个用例必须执行或已经验证了该条款。

我们固定了 `080ef70` 上包含本地修改的 398 个文件，清单指纹前缀为 `e1d0180a7820`，采集早于本文写入。工具链为 Linux aarch64、rustc 和 Cargo 1.100.1。用 [evidence-index](../../tools/evidence-index/README.md) 检查 `docs/` 和 `specs/` 中的 70 份文档，两个查询均无漂移。按规范文件名搜索集成测试入口，用 Cargo 元数据核对包、目标和文件，再逐目标运行 `--list --format terse`。

| 规范 | 有链接的来源页 | 提及文件名的目标 | 这些目标列出的用例 |
| --- | ---: | ---: | ---: |
| `specs/provenance-and-derivation.md` | 18 | 5 | 65 |
| `specs/snapshot-semantics.md` | 11 | 2 | 9 |
| 去重后 | 22 | 6 | 73 |

`meros-core` 的 `contracts`、`derivation`、`derivation_reference`、`provenance`、`snapshot_composition` 分别列出 23、27、8、6、8 项。`xtask` 的 `release_metadata` 只有一项。[它同时提及两份规范](../../xtask/tests/release_metadata.rs#L318-L332)，对它们只检查文件是否存在。73 是计划用例数，无法换算成规范覆盖率。

我们在两次运行中分别排除了一项能追到具体断言的测试。

| 用例 | 从说明到断言 | 漏掉它，少了哪份证据 |
| --- | --- | --- |
| `two_paths_distinguish_live_reachability_from_historical_products` | [推导标准](../../specs/derivation/standard.md)把裁决 5 对应到测试文件。[双路径断言](../../crates/meros-core/tests/derivation_reference.rs#L700-L731)比较两次切断后的状态 | 用仍有效的直接关系重建后，终点先可达、后不可达。原库仍保留历史产品及谱系 |
| `role_join_acceptance_on_snapshot_anchored_streams` | [查询标准](../../specs/query/standard.md)指向快照裁决 3。[连接断言](../../crates/meros-core/tests/snapshot_composition.rs#L340-L360)检查五对结果 | 两个不同关系实例产生同一对端点时，这一对出现两次。快照查询与直接读取的序列一致 |

<a id="readers"></a>

## 提供者退出后，读者凭什么判断？

每次执行前单独保存计划。用输入快照、选择清单和运行标识限定本次比较。在该范围内，一个用例用 **包名、集成目标、仓库相对源码路径、完整用例名** 四项定位。一次重跑有自己的运行标识，不能用后来通过的结果填平早先的空白。

执行端保存命令、退出状态、标准输出和诊断。采集器将具名行与汇总数逐项对照，标出给了哪些状态、是否收齐、提供方是否成功结束。随后才启动读者。采集器可以成功报告一次断言失败，调用方仍须把该测试判为失败。

- jq 只列出确实见到通过或失败结果的用例，按目标分组。它无需读取计划。
- Rust 读者把计划放入有序集合，逐条删除已报告的键。Python 读者把计划和结果放入内存 SQLite，按四列做左连接。两份实现由同一模型的隔离会话仅凭文字约定编写，封存后才接入实测数据。
- 先拒绝跨输入、跨选择、跨运行、重复或计划之外的记录。通过、失败、明确忽略都占据一个计划位置。只有交付包含所有状态、采集完整且提供者成功结束，才将余项列为**缺结果**。否则余项为**未知**。即使所有名字都出现，不完整的交付也不能单独作为整轮成功凭据。

<a id="results"></a>

## 把缺结果、失败、忽略和未知分开

两套读者在 16 组有效输入上逐项符合事先设计的预期。下表合并了同类对照。前四行来自真实运行，后面的文件改动和进程故障另有标记。

| 输入和干预 | 离线读者的判断 |
| --- | --- |
| 按目标运行六次。再换一种提供方式，每个测试进程只执行一个精确名字 | 两轮各 73 项通过，结果键逐项一致 |
| 保持 73 项计划，用 `--skip` 分别排除上述两个用例之一 | 各 72 项通过，各缺一份结果。两轮缺的名字不同，所有目标命令均退出 0 |
| 运行前就把快照用例移出计划，执行与上次相同的筛选命令 | 同样的 72 条结果，这次没有缺口 |
| 单独计划快照用例，分别正确点名和故意拼错名字 | 正确点名通过 1 项，拼错时运行 0 项、退出 0、缺 1 项 |
| 从完整基线的日志副本中去掉该用例的具名行，保留汇总 | 采集器发现数量不符，拒绝该日志。另取基线中其余 72 条构造未收齐的交付，读者报 72 项通过、1 项未知 |
| 仅交付通过项，或模拟上游写出 72 条结果后退出 23 | 未出现的用例归为未知。只给 73 项成功记录的对照仍标明交付范围受限 |
| 单独选择[默认忽略的 `gated_ten_thousand_steps_per_tick_identity`](../../crates/meros-core/tests/state_machine.rs) | 具名报告显示忽略 1 项。只交付通过项时变成未知 |
| 临时副本少一份商标文档，独立构建后运行发布信息检查 | Cargo 退出 101，有具名失败 1 项，缺 0 项。只交付通过项时变成未知 |
| 运行 `cargo xtask run release-metadata` 的安静输出 | 汇总为 1 项通过。按本轮要求逐项具名的规则，无法核对名字，记 1 项未知 |

另给两端各 16 组无效输入，覆盖无计划、输入或运行不符、计数失配、同名换包、重复或冲突结果等。共 32 次均退出 1、标准输出为空并给出诊断。用重复项顶替另一项，即使总数没变也会被拒绝。

**读者有一个共同的盲点。** 我们从已通过的 73 条中删掉快照用例，连同计数一起改成 72，再谎称采集完整。两套程序都报缺一项，尽管原始日志证明它运行过。要判断缺在调度、执行还是交付，需要回到选择参数、原生日志和采集过程。一个布尔标记无法自行证明完整。

<a id="roots"></a>

## 还有一种更隐蔽的错误，结果来自另一份工作树

实验当时的发布信息测试用编译时的 `CARGO_MANIFEST_DIR` 定位项目根目录。首次做失败对照时，B 明明缺少 `docs/legal/trademark.md`，测试却通过了。我们在两个临时副本里单独复现了这个现象。当前[测试](../../xtask/tests/release_metadata.rs#L134-L146)已改用运行时目录，见[第二批重构的复测](evidence-verification.md#roots)。

| 从哪里启动 | 使用的测试程序 | 实际观察 |
| --- | --- | --- |
| 完整副本 A | 首次构建 | 通过 |
| 缺文件的 B | 共用 A 的构建目录，程序路径和文件散列与 A 相同 | 通过 |
| 缺文件的 B | 在独立目录构建，程序包含 B 的路径 | 失败，退出 101 |
| 固定在 B，直接启动同一个共享程序两次 | 第一次保留 A 的文档，第二次只移走 A 的文档 | 从通过变为失败，B 的内容未变 |

这说明该共享程序检查了 A 的文档。工作目录、用例名和退出码都不足以确认实际读取的材料。正式失败对照使用独立的 `CARGO_TARGET_DIR`。跨副本核验此类测试时，记录构建来源，另用一项只在目标副本发生的变化验证路径。这里报告的是这次工具链和副本布局下的观察。

<a id="cost"></a>

## 哪些成本还在？

基线按目标采集六份标准输出，共 5,417 字节。另一种方式从 Cargo 构建消息定位测试程序，按完整名字逐个调用 73 次，核对每次恰好执行一项。它省去了从结果行还原名字的工作，仍需解析汇总，标准输出共 8,299 字节。上述数字均不含标准错误和构建日志。

两种方式都交付了同样的结果键。基线的 JSON 计划为 9,482 字节，结果为 11,372 字节。保留四段名字便于独立核对，也增加了重复。两套读者不需要知道上游选择了哪种方式，连接时未加逐对转换。来源解析、测试选择、结果核对和构建隔离仍有成本。未测延迟或峰值内存。

本轮沿用应用自己的清单和 JSON，在仓库外用 Rust、SQLite 和 jq 验证。没有改动测试、Cargo、xtask 或 Core。两套实验读者不能代表两个已采用此约定的产品。

[下一轮实测](batch-replay.md#runs)把这 73 项拆成六批。本轮要求每项只出现一次，所以同一个名字出现两次会被拒绝。加入重试后先区分尝试编号。同一次尝试重复交付相同记录只计一次，另一次尝试可以给出不同结果。保留历史才能看出失败后是否真的重试过。

完整材料保存在 `meros-results-lab` 包。`captures/native/` 保留原始执行记录，`captures/` 下各轮的 `plan.json`、`batch.json` 可单独交给读者。`results/summary.json` 和 `roots/runs.json` 分别记录结果分类与跨副本对照。

比较脚本会构建 Rust 读者。已有依赖缓存时，在包目录运行 `CARGO_NET_OFFLINE=true python3 -B compare.py --out replay` 可离线重算已有记录。重新执行测试用 `python3 -B capture.py --out fresh`，再运行 `python3 -B compare.py --input fresh --out fresh-results`。说明和依赖见包内 README。仓库的 `cargo xtask verify` 不自动重做这项实验。
