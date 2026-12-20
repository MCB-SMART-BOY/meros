# 从一条规范追到一次断言

把「相同端点输出两次」改成「只输出一次」，再跑原有测试，它还会通过吗？在隔离副本上，答案是**会**。新正文的反向链接没有变化，测试名没有变化，原断言也没有变化。等我们把测试期望一并改成一次，测试才失败。

这是 [Compose 第一阶段](../roadmap.md#next) 的一次真实工具对照。目标是判断一条规范改动后，哪些页面提到它，哪些测试值得复查，哪一次执行能支持哪一个具体判断。全程只读取原项目。反例中的相反要求只存在于临时副本。没有改动冻结规则、测试、产品代码或现行格式。

## 先核对什么真的发生了

基线为 `080ef70` 加采集时已有的本地修改，包括未跟踪文件。采集时有 390 个文件，工作树内容指纹前缀为 `13de1e4e5e33`，早于本文登记。工具链为 Rust 1.100.1、Linux aarch64。下表是那次运行的记录，不随仓库演进更新。为避免本报告自己成为新的反链，两份规范在这里按原始路径列出。

| 规范 | 有链接的来源页 | 文字提及它的测试目标 | 目标内列出的用例 | 基线中有逐例通过记录的用例 |
| --- | ---: | ---: | ---: | ---: |
| `specs/provenance-and-derivation.md` | 18 | 5 | 65 | 65 |
| `specs/snapshot-semantics.md` | 9 | 2 | 9 | 9 |
| 合并后去重 | **21** | **6** | **73** | **73** |

两份规范共享 6 个来源页和一个测试目标。一个目标是一个 Cargo 集成测试入口，里面可以有许多用例。一个页面指向同一文件的多条链接在这里算一个来源页。重复执行的回执分别保存，计算基线用例数时按包、目标、源码路径和完整用例名去重。

| Cargo 包与目标 | 用例 | 索引找到的显式任务 | 实际核对了什么 |
| --- | ---: | --- | --- |
| `meros-core / contracts` | 23 | 无 | [文件里的局部注释](../../crates/meros-core/tests/contracts.rs#L949)提及来源规则 |
| `meros-core / derivation` | 27 | 无 | [文件开头](../../crates/meros-core/tests/derivation.rs)写了裁决范围 |
| `meros-core / derivation_reference` | 8 | `derivation-reference` | [删除后的产品与谱系](../../crates/meros-core/tests/derivation_reference.rs#L459)和[双路径切断](../../crates/meros-core/tests/derivation_reference.rs#L700) |
| `meros-core / provenance` | 6 | 无 | [来源标记测试](../../crates/meros-core/tests/provenance.rs)指向裁决 1、2 |
| `meros-core / snapshot_composition` | 8 | 无 | [角色连接的期望序列](../../crates/meros-core/tests/snapshot_composition.rs#L344) |
| `xtask / release_metadata` | 1 | `release-metadata` | [文件存在性检查](../../xtask/tests/release_metadata.rs#L318-L332)对这两份规范只要求文件存在 |

**64 个确实跑过的用例所在的目标没有显式任务连线。** 旧索引从任务参数提取 `--test` 等选择项。工作区任务还可能一次选中许多目标。反过来，有任务连线也不能说明任务执行过。

### 有三个判断经过逐条复核

1. 来源规范第 118 行，裁决 5 第 4 项。`deleting_a_trigger_input_preserves_product_and_historical_lineage` 删除输入 bc，检查 bc 已消失、旧产品仍存在、原谱系仍可读。该例支持删除触发输入不会自动撤回历史产品。
2. 同一条款的另一个例子。`two_paths_distinguish_live_reachability_from_historical_products` 依次切断两条路径。由当前声明重建的结果先可达、后不可达，历史实例与谱系始终保留。由此能分别回答「曾推导出什么」和「现在仍可达吗」。
3. 快照规范第 53 行，裁决 3。`role_join_acceptance_on_snapshot_anchored_streams` 的期望向量有五个元素，其中 `(l1, r1)` 出现两次。测试分别比较快照与直接读取。该例支持两个关系实例中的同一对端点在连接结果中出现两次。

上述判断由阅读源码和断言后单独登记，分别绑定规范内容、测试源码内容和一个完整用例名。其余用例保留执行记录，未逐条审查它们的断言范围。不能把 73 当作验证过的条款数，或从这三例推算覆盖率。

## 三个副本给出的反例

| 观察 | A 原文与原断言 | B 只反转一条要求 | C 在 B 上把期望也改为只输出一次 |
| --- | --- | --- | --- |
| 快照规范的来源页 | 9 | 9 | 9 |
| 仓库发现索引导出 | 修订 8 | 与 A 逐字节相同 | 与 A 逐字节相同 |
| 该用例单独执行 | 通过，退出 0 | 通过，退出 0 | 失败，退出 101 |
| 断言比较 | 五对符合期望 | 仍比较旧的五对 | 实际五对，期望四对 |
| 应如何报告 | 此例能支持原要求 | 测试执行成功，原解释待复核 | 核对新断言后，反例中的新要求未满足 |

B 在更新前查询时报告 `drift.clean=false`，命中这一份正文。更新后世代从 1 到 2，关系增删均为 0。把 B 导入一个全新状态目录，世代又为 1。两个索引各自的修订、世代和局部对象编号都不能证明不同程序看到同一份输入。

测试运行期间不读取这条规范正文。重新执行能证明当时的程序满足原断言。只有核对断言与主张的对应，才能跨到最后一步。对另一份未改的来源规范，B 与 C 没有重跑相关目标，报告保留 A 的历史回执，当前输入下标为未取得回执。这里按整树保守比较，将来可测量按实际依赖缩小范围的收益。

另有五个容易误判的对照。

- 精确选择不存在的用例，退出 0，执行 0 个。选中默认忽略的长测试，退出 0，忽略 1 个。两次均没有目标断言通过的证据。
- 现有 `release-metadata` 使用安静输出，能确认汇总结果。要独立核对用例身份，本次又显式执行了该目标并保留具名结果。
- 查询不存在的规范路径也可能得到无漂移和空列表。必须独立确认查询对象存在。没有提供根目录时漂移状态未知。
- 用例同名但包不同、同名项目路径来自另一份输入、残缺日志、重复回执编号都不能直接合并。冲突回执分别保留。这些输入错误另用离线构造的数据验证。
- 重新编号仓库导出中的实体，同时改写绑定并反转角色顺序，得到相同的提及关系。沿角色名解析，局部编号只在该份导出内使用。

## 组合时实际增加了哪些代码

| 原有输出 | 本次必须补的解释 | 可留在生产工具内部的部分 |
| --- | --- | --- |
| [文档索引](../../tools/evidence-index/README.md)的 JSON | 核对查询对象、扫描范围与漂移。按来源页面计数 | Markdown 识别、路径归一化、缓存、恢复和存储格式 |
| [旧仓库索引器](../archive/evidence/meros-repo-index-consumer.md)的导出 | 把 `index.validates` 解读为文本提及。按绑定角色找目标。把 `index.checked_by` 解读为显式任务选择 | 扫描算法、关系索引、局部编号和数据库修订 |
| Cargo 元数据与 libtest 列表 | 用包、目标、入口路径和完整用例名消除歧义。只报告本轮构建选择内的发现 | 目标发现、编译、过滤、测试框架 |
| [xtask](../../xtask/tasks.toml) 或直接 Cargo 的进程输出 | 记录真实选择、运行实例、进程结束状态与逐例结果，核对数量，无法解释的日志不参与判断 | 命令行选项、调度、输出语法、退出码数值 |
| 独立复核的断言说明 | 写明判断、依据和适用版本，允许复核者拒绝映射 | 条款解释、证据门槛、是否采纳或发布 |

没有改上游程序的源码。外置的 `meros-repo-index 0.1.0` 要求 `meros-core ^0.3.0`，直接构建失败。仅在副本里把依赖改为本地 0.4.1 并重新解析锁文件，其 5 个测试通过。这是旧消费者接入成本。两个索引器的原生格式不能直接互读，仍需上表中的来源解释代码。

对照读者直接解析原生输出，用 SQLite 在内存中关联数据。另一个读者先将各来源投影为独立记录，再用 jq 读取。两个读者逐项核对了基线中的来源页、目标、显式任务、发现用例与通过用例，完全一致。SQLite 对照只覆盖成功基线，未对条款作决定。

换用 `rg` 搜索规范文件名，本次得到相同的提及集合。只搜完整路径时，两边各少一个目标，正是只写了文件名的发布检查。两种扫描规则在其他仓库中未必等价。把 `derivation-reference` 换成直接 Cargo 执行，八个用例的结果相同，两次运行各有自己的回执。采集完成后又增加了查找共享目标及无显式连线目标的读者，未修改或重启上游程序。

## 对 Proto 的取舍

**只为本次工作共享三类保证。** 一份结果由谁在什么范围内完整交付，一条有名字的记录指向谁并表达何种判断，一次实际执行针对哪一份输入及其结果。语义需要可辨别，表示可以沿用现有文件格式。对于跨批次比较，还要能关联具体输入与执行实例。只做单批次结构查询的程序无需为长期复核付出这些成本。

本次用项目范围、仓库相对路径和工作树内容指纹关联输入，包与目标限定测试名。每次执行有独立编号。接收者区分「提到」「列出」「选中」「运行」「例子支持判断」，拿不到某层证据就停在上一层。具体词汇属于这个应用。无需把 Markdown、Cargo、测试状态枚举或审批规则写进公共核心。

这些试验能证明共同语义有用，尚不能证明需要新编码、统一服务或公共 SDK。文件和普通 SQL 已能完成基础关联。见 [Proto 设计](../proposals/meros-proto.md#decision)。

后续[查找缺结果的测试](test-result-gaps.md#plan)在更新后的工作树重新扫描两份规范，固定这六个目标的清单。将一次运行按目标采集，另一次逐例执行，两个离线读者得到相同的 73 项通过结果。故意漏跑一项时，即使所有命令都成功，读者仍能定位缺口。若原始日志少了一行，采集器能从汇总发现不一致，读者只能把该项列为未知。两轮扫描的来源页数量各自对应当时的工作树。

## 用当前仓库复查主要观察

在仓库根目录使用 Bash、Cargo、rg 和 jq。仓库外旧索引器与完整离线实验包都不属于发布依赖。下列命令可独立复查基础链路，保留退出状态与标准输出，未包含反例中的正文编辑。

```sh
set -eo pipefail
w=$(mktemp -d)
meros_trial_index() { cargo run -q --locked --manifest-path tools/evidence-index/Cargo.toml -- "$@" ; }
meros_trial_index update --root . --state "$w/docs" > "$w/update.json"
for name in snapshot-semantics provenance-and-derivation
do
  meros_trial_index query --root . --state "$w/docs" --backlinks "specs/$name.md" > "$w/$name.json"
  jq -ce 'select(.outcome=="queried" and .drift.clean==true) | [.backlinks_for, (.backlinks|length)]' "$w/$name.json"
  rg -l -F "$name.md" crates xtask -g '**/tests/*.rs' | sort
done
for target in contracts derivation derivation_reference provenance snapshot_composition
do
  cargo test --locked -p meros-core --test "$target" -- --list --format terse > "$w/$target.list"
done
cargo test --locked -p xtask --test release_metadata -- --list --format terse > "$w/release_metadata.list"
wc -l "$w"/*.list
cargo xtask smoke derivation-reference > "$w/derivation_reference.run"
for target in contracts derivation provenance snapshot_composition
do
  cargo test --locked -p meros-core --test "$target" > "$w/$target.run"
done
cargo test --locked -p xtask --test release_metadata > "$w/release_metadata.run"
rg '^test result:' "$w"/*.run
```

这里固定了已审查的六个集成目标。新增、改名、重名、切换特性或平台时先重新核对选择。列表与运行记录可按完整名称逐项比对，仅看最后的汇总行无法确认某个用例确实执行。基线使用的独立脚本与原始回执在实验包中，`cargo xtask verify` 不自动重做这个跨仓库试验。
