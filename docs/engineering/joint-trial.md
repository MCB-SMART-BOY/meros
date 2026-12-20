# 同一个 Store，先筛选还是先交付？

**在这次引用与评审试验的 16 组输入上，两条路径选出的记录逐字段一致。** 还有一个容易漏掉的区别。只交付评审所需的材料，读者仍能复查每份评审，却无法列出所有从未被评审的引用。下面用两个真实的 Store 复现这个信息损失。

[在仓库内复算](#replay) · [两份库的反例](#coverage) · [跨程序实测](#results) · [失败发生在哪里](#failures) · [接入成本与边界](#cost)

<a id="replay"></a>

## 从一次提交得到两条路径

[输入](../proposals/examples/citation-review.json)里，A 两次引用 B，分别叫 `r1` 和 `r2`。张三 P 根据报告 E 作了两次评审 `v1`、`v2`，都指向 `r2`。要把**每份评审及其直接或间接引用的全部记录**交给读者。两次引用的端点相同，按端点查找不足以决定该带走哪一次。

[试验程序](../../tools/composition-trial/src/main.rs)把数据、引用、评审依次写入同一事务。`subject` 必须指向一个 `citation` 实例。提交后只取一次 `store.snapshot()`。这次允许读取整个库，局部名与 `ObjectId` 一一对应。

| 路径 | 从同一个只读视图取什么 | 在哪里筛选 |
| --- | --- | --- |
| 先计算再交付 | 从 `relations_of("review")` 开始，沿 `bindings_of` 访问目标，按库内编号去重，再从视图取回选中记录的载荷和绑定 | Store 进程写出 `selected.json` |
| 先交付再计算 | 从 `object_ids()` 枚举所有对象，按同一份名字表导出 `full.json` | 待进程成功退出后，另一个程序只读全量文件，用局部名筛选 |

两次导出都从视图重新读取内容。`audit.json` 单独记录修订号、名字表和按 `involving_role("review", "subject", id)` 查出的次数，只供核对。读者得不到这些提示。

在仓库根目录用 Bash、Cargo 和 jq 执行以下两段命令。第一段用 jq 作独立读者，适合这份已核对的无环输入。加载器和 jq 都没有实现[完整输入校验](../proposals/proto-trial.md#task)，仅用于可信样本。

```sh
set -euo pipefail
sample=docs/proposals/examples/citation-review.json
manifest=tools/composition-trial/Cargo.toml
work=$(mktemp -d)
cargo run --quiet --locked --manifest-path "$manifest" -- "$work" < "$sample"

jq -ce '
  INDEX(.records[]; .id) as $by_id
  | [.records[] | select(.kind == "review")
     | recurse((.roles // {})[] | $by_id[.]) | .id] as $needed
  | .records |= map(select(.id as $id | $needed | index($id) != null))
' "$work/full.json" > "$work/remote.json"

jq -cse '
  map(.records |= sort_by(.id))
  | . as [$original, $full, $local, $remote]
  | select($full == $original and $local == $remote)
  | select($local == ($original | .records |= map(select(.id != "r1"))))
  | [$local.records[].id]
  | select(. == ["A","B","E","P","r2","v1","v2"])
' "$sample" "$work/full.json" "$work/selected.json" "$work/remote.json"
```

```json
["A","B","E","P","r2","v1","v2"]
```

比较器最后才按局部名排列记录。它核对原件与全量导出，再逐项核对两份筛选结果和手写预期。名字、种类、角色、目标、载荷、封装和约定标识都参与比较。记录顺序和 JSON 对象的键顺序不影响答案。若漏了一份评审，即使指向同一次引用也会失败。

<a id="coverage"></a>

## 七条记录能证明原来有几条引用吗？

在同一个 Shell 继续。另建一个从来没有 `r1` 的库。用相同程序筛选，再对照各自的原始计数。

```sh
other=$(mktemp -d)
jq '.records |= map(select(.id != "r1"))' "$sample" |
  cargo run --quiet --locked --manifest-path "$manifest" -- "$other"
cmp "$work/selected.json" "$other/selected.json"
jq -cse 'map(.counts) | select(. == [{"r1":0,"r2":2},{"r2":2}])' \
  "$work/audit.json" "$other/audit.json"
```

```json
[{"r1":0,"r2":2},{"r2":2}]
```

`cmp` 比较的两份文件各 509 字节，逐字节相同。第一份库里的 `r1` 没有被评审，第二份库里没有 `r1`。任何只看筛选文件的程序都分不出这两种情况。**要列出零次的引用，必须另外保留范围内的引用全集，或在筛选前把含零项的计数算好交付。** 只传一个「已完成」标记无法补回缺失的名字。

<a id="results"></a>

## 用两套封存程序复核

本次使用 `080ef70` 基线的本地工作树、现行 `meros` 源码和新增的独立工具。没有应用 [`no_std` 实验补丁](portable-computation.md#portability)。主机使用 rustc 1.100.1、Python 3.11.18、SQLite 3.53.1 和 jq 1.8.2。

1. 先核验[上轮封存的实现和题面](../proposals/proto-trial.md#trial-report)的七项校验和。Python 用待访问列表跟随引用，独立 Rust 程序按领域类型读取角色。两者都不依赖 Meros。每组单独建库，每组内两条路径共用一次快照。
2. 提供者退出后，分别把 `full.json` 的原始字节交给两套筛选器。每份结果再分别交给两个读者，组成四种搭配。另让两者直接读全量和本地筛选结果，检查重放、重复筛选和六列答案。连接处没有按程序转换数据。
3. 用原始输入按六个位置直接查找记录，取所有行中出现的名字并回取原文。另用 SQLite 按记录和角色建两张表，以递归查询求闭包、左连接计数。两种对照都从原始样本开始。另在全量交付上用 [jq 数入向引用](../proposals/proto-trial.md#structural-reader)，只比较 `citation` 的计数。本题中只有 `review.subject` 能指向引用。

| 输入 | 组数 | 交付前后共同选中的记录数 | 专门检验什么 |
| --- | ---: | --- | --- |
| `v1`、`v2` 各自缺席或指向 `r1`、`r2`，含原例 | 9 | 无评审 0，一次评审 6，两次同指 7，分别指向 8 | 身份、零项和重复评审 |
| 逆转输入记录与角色键顺序、统一改名 | 2 | 各 7 | 改变内部编号，或同步改写名字和全部指向 |
| 空库、`r2` 改为自引、补至 128 条 | 3 | 依次 0、6、7 | 空结果、共享目标、记录数上限 |
| 两套封存实现各自提供的样本 | 2 | 13 条留 10，17 条留 13 | 题面之外的名字、载荷和关系组合 |

16 组的全量还原、选中记录、重复筛选、报表和全量计数都与预期一致。原例在修订 5 读出，`r1`、`r2` 的库内编号为 5、6。装载顺序倒过来后变成 6、5，仍选中 `r2`。六列依次是评审、引用、起点、终点、评审人、报告。

```json
[["v1","r2","A","B","P","E"],["v2","r2","A","B","P","E"]]
```

原例全量 575 字节，三份筛选输出各 509 字节。三种编码的键顺序不同，按字节比较会误报差异。反过来，只比六列会漏掉下面两类错误。

<a id="failures"></a>

## 哪一端能发现错误？

| 在哪一步做什么 | 实测结果 | 需要的检查 |
| --- | --- | --- |
| 把全量冒充筛选结果，或只改 P 的名字 | 两个读者仍给出相同六列。前者多出 `r1`，后者丢失原姓名 | 核对选中集合和每条原文 |
| 全量中删掉 `r2` 并把评审都改指 `r1` | 两套程序正常接受，报表变成 `r1`，次数变为 `r1 = 2` | 在源头核对实例与指向，合法输入也可能与原库不符 |
| 全量中删掉 `r1` | 两套筛选器仍得到正确的七条，计数却少了零项 | 对照原始范围，见[两份库](#coverage) |
| 让未入选的 `r1` 指向不存在的目标，另测截断、未知约定、重复键、65,537 字节 | 5 种输入 × 两个程序 × 筛选和读取两个入口，20 次均退出 1，标准输出为空，有错误诊断 | 先校验整份输入，再筛选 |
| `team` 模式允许多人，实际提交 P、Q 同时评审，再尝试单值导出 | 导出程序在修订 5 拒绝 `v1` 的第二个 `reviewer`，退出 1，输出目录为空 | 发送者在编码前检查表达能力 |
| 用管道重放全量，模拟上游写完才退出 23 | 两个下游都退出 0，各写出正确的 509 字节。调用方只留下暂存文件。上游退出 0 的两次对照均发布成功 | 等所有必要进程成功并核对内容后才发布 |

多人评审验证的是编码拒绝。普通写文件遇到 I/O 错误仍可能留下部分文件。实际调用方需要私有暂存位置，不能把三次写文件视为一次原子提交。

<a id="cost"></a>

## 这次省了什么，还要做什么？

两份既有程序修改 **0 处**，新增逐对转换 **0 个**。新增了一份 Store 适配，负责类型、模式、名字表、按角色选取、读取载荷和单值检查。原例先筛选少交付 66 字节，两次评审分指不同引用时则一字节也没省。SQLite 也能完成这两项计算，仍要装载记录和角色、解释字段并取回原文。本次没有测延迟、峰值内存或维护成本，不能据此给实现排性能名次。

[仓库测试](../../tools/composition-trial/tests/joint.rs)用落盘全量独立重算，覆盖原例、两次评审改指 `r1`、两条引用各获一次评审、两份库的反例和多人评审拒绝。在仓库根运行 `cargo test --locked --manifest-path tools/composition-trial/Cargo.toml`。上面的 jq 复算和这组测试都不需要外部实验包。

完整的跨语言试验保存在仓库外的 `meros-joint-lab` 包。包内运行 `python3 -B run.py --out replay`，使用新的输出目录。`results/summary.json` 列出 16 组，`results/base/` 保存原始输入、两条路径、预期、SQL 对照和逐项差异，`results/controls/checks.json` 记录反例和退出状态。常规 `cargo xtask verify` 不重跑这个包。

本次只验证固定单值约定下的筛选和计数。它没有证明任意计算都能移动，也没有测试跨库长期身份、权限过滤或更新。两套练习实现来自同一模型的隔离会话。

后续把「如何找出零次的引用」换成了[如何找出缺结果的测试](test-result-gaps.md)。两次运行给出相同的 72 条通过记录，只有一次少于计划。独立程序要看运行前的清单，也要知道运行后收到了哪些状态。
