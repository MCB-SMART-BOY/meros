# Compose 实践 · 从一个工具的输出开始

即使笔记 A 两次引用 B，改名时也只需列出来源页 A 一次。若要辨认被评的那一次引用，请改用[逐条交付教程](citation-review.md)。准备给 B 改名时，你想知道哪些页面要跟着改。用仓库自带的 [evidence-index](../../tools/evidence-index/README.md) 找出引用，再交给通用 JSON 工具 jq 取出你需要的字段。两个程序可以先后运行，读者只接触一份结果。

这里先用应用原有的查询 JSON。若想在提供者退出后再指定目标页，试用[索引的 `export` 和 `read`](../../tools/evidence-index/README.md#handoff)。它们使用[本地 Rust 参考库](../../tools/meros-proto/README.md)。Meros 目前没有要求所有程序实现统一的交换协议。若关心两个独立实现怎样只靠公开约定直接接上，可以跳到[第二个问题](#instance)。

## 第一个问题 · 能直接拿这份名单改文件吗？

在 Meros 仓库根目录打开 Bash。需要 Cargo、jq 和 mktemp。以下命令在同一个终端里运行，只在新建的临时目录生成两篇小文档和索引。首次构建可能需要下载依赖。

```sh
work=$(mktemp -d) || exit 1
mkdir -p "$work/demo/docs" "$work/demo/specs"
printf '# A\n\n%s%s\n\n%s%s\n' '[说明]' '(b.md)' '[复查]' '(b.md)' > "$work/demo/docs/a.md"
printf '# B\n' > "$work/demo/docs/b.md"

cargo run --locked -q --manifest-path tools/evidence-index/Cargo.toml -- \
  update --root "$work/demo" --state "$work/index" > "$work/load.json"
cargo run --locked -q --manifest-path tools/evidence-index/Cargo.toml -- \
  query --root "$work/demo" --state "$work/index" --backlinks docs/b.md > "$work/answer.json"
```

先确认两条 Cargo 命令都成功。现在索引进程已经退出。jq 不需要打开原始库，也不用认识 Meros 的对象编号。

```sh
jq -c '{target:.backlinks_for,from:.backlinks,clean:.drift.clean}' "$work/answer.json"
```

```json
{"target":"docs/b.md","from":["docs/a.md"],"clean":true}
```

两处引用只得到一个来源页。接下来删去 A 的两处引用，**先不更新索引**。带 `--root` 查询可以比较文件与索引。这里的管道只做显示。

```sh
set -o pipefail
printf '# A\n' > "$work/demo/docs/a.md"
cargo run --locked -q --manifest-path tools/evidence-index/Cargo.toml -- \
  query --root "$work/demo" --state "$work/index" --backlinks docs/b.md |
  jq -c '{from:.backlinks,clean:.drift.clean,changed:.drift.changed}'
```

```json
{"from":["docs/a.md"],"clean":false,"changed":["docs/a.md"]}
```

名单里仍有 A。两次回答都来自保存的索引，第二次已发现文件发生变化。旧名单有历史价值。若下一步要按最新材料改文件，应更新后重查，并在实际写入处核对原文件版本。即使第一次的 `clean` 为真，也只说明那次扫描没有发现差异。

重建当前视图，再试一次。这里用 `&&` 确保上一步成功才读取结果，用 `jq -e` 拒绝没有检查来源或发现漂移的回答。

```sh
cargo run --locked -q --manifest-path tools/evidence-index/Cargo.toml -- \
  update --root "$work/demo" --state "$work/index" > "$work/load.json" &&
cargo run --locked -q --manifest-path tools/evidence-index/Cargo.toml -- \
  query --root "$work/demo" --state "$work/index" --backlinks docs/b.md > "$work/fresh.json" &&
jq -ce 'select(.outcome == "queried" and .backlinks_for == "docs/b.md" and .drift.clean == true) | .backlinks' "$work/fresh.json"
```

```json
[]
```

这个空数组表示该索引在这次范围内没有找到反向链接。其他目录、未授权的文件、当时未扫描的来源都不在保证内。实验文件留在 `$work`，可随时重新查看。

**数据能否直连和能否直接写入是两个问题。** 标准输出里可能已经有完整的 JSON，生产者随后才以失败退出。管道能报告错误，无法自动撤销已写的草稿。若依赖整个批次成功，先暂存，等进程成功结束、校验内容之后再交给写入方。见[保存与故障边界](operating-boundaries.md)。

<a id="instance"></a>

## 第二个问题 · 能找到被评审的那一次引用吗？

在 A 里写两次相同的链接，这个文档索引仍然只需要报告一次 A。它[按目标路径去重](../../tools/evidence-index/src/model.rs)。即使知道这两个文档的完整路径，也无法从名单恢复两次引用的区别。

如果要把评审意见挂到**其中一次**，第一步必须发生在原始信息还存在的地方。让采集方分别保留两次引用的名字，再让评审指向其中一个。应用内部可以用 [Relation 与 RelationOf](relation-modeling.md) 实现。交给独立程序时，双方还要约定这些名字在哪份结果里有效。

[阅读一个八条记录的输入](../proposals/examples/citation-review.json)。这是下一阶段的**试验数据**，并非 evidence-index 的输出。无需 Rust 库，直接用 jq 查看两个同端点实例各自收到了几次评审。

```sh
jq -c '
  .records as $r
  | [$r[] | select(.kind=="citation") | .id as $id
     | [$id, ([$r[] | select(.kind=="review" and .roles.subject==$id)] | length)]]
  | sort_by(.[0])
' docs/proposals/examples/citation-review.json
```

```json
[["r1",0],["r2",2]]
```

这段查询只适合已知合法的例子。它用到了「评审的 subject 指向那一次引用」这一点，没有用到软件名称、文件路径或数据库。另一家程序只要也能提供相同含义的结果，就能交给同一读者。若对方只能提供去重后的路径，转换 JSON 的外观也无济于事。

现在[把这八条写进 Store 再导出](../engineering/joint-trial.md#replay)。用同一条 jq 查询分别读 `"$work/full.json"` 和 `"$work/selected.json"`。前者还能看到 `["r1",0]`，后者只剩 `[["r2",2]]`。如果要提醒作者补做评审，应当在筛选前统计，或另取[完整的引用清单](../engineering/joint-trial.md#coverage)。

## 第三个问题 · 哪个测试没有结果？

假设拿到 72 条通过记录。列出通过的测试，只需读取记录本身。要列出缺结果的测试，还得拿到运行前的清单。如果日志只列成功项，余下的测试可能失败了、被忽略了，或没有执行。只凭这份日志无法区分。

在[真实的推导测试上试一次](../engineering/test-result-gaps.md#replay)。先让 Cargo 列出全部用例，下一条命令故意少选一个。等执行程序退出，再用 `comm` 读取两份文件。它能给出缺少的完整名字。再看[两次都通过 72 项的对照](../engineering/test-result-gaps.md#results)，为什么只有一次缺了结果。

## 第四个问题 · 重试成功后又收到失败，应该采信哪条？

[同一项发布检查](../proposals/examples/retry-release.json)在文件描述符不足时失败，恢复正常限制后通过。若成功消息先到，用最后一条消息覆盖前面的结果，就会把已经恢复的检查误报成失败。反过来，迟到的旧版通过也能掩盖本轮失败。

跟着[单批回放](../engineering/batch-replay.md#try)用 jq 试一次。先从调度清单找到当前运行和这批最后签发的尝试，再查它的结果。最后再问一个问题。假如新一轮复查刚刚发出，还没收到任何消息，手上的成功记录能证明这轮复查通过了吗？[相同结果、两个检查时点](../engineering/batch-replay.md#validity)给出了实测答案。

## 第五个问题 · 计划的最后一条变更丢了呢？

先看[这个样本](../proposals/examples/plan-head.json)。本地只有第 1、2 条变更，编号连续。先不看计划方答复，试着判断是否存在第 3 条。再用[同一条 jq 命令](../engineering/plan-replay.md#try)分别读离线、计划停在第 2 版、计划已到第 3 版三种情况。注意第 3 版的答复里只有版本号。读者得取回变更，才知道需要重查哪个测试。

## 接下来可以做什么

- **日常使用**　只需要反查来源时，继续使用[现有文档索引](../../tools/evidence-index/README.md)。无需增加新的依赖。
- **提供输出**　写下后续操作必须区分的两种情况，在导出前检查是否仍然分得清。见[应用与库的分工](../engineering/api-friction.md#compose)。
- **跟踪真实执行**　[从一条规范追到一次断言](../engineering/read-only-composition.md)，比较文档索引、测试发现与实际执行。
- **验证互操作**　第一次实现请只看[题面](../proposals/proto-trial.md#task)，封存源码后再读验收材料。若已经看过上面的示例，可换一份未见过的业务题验收。
- **换一个问题**　把同一段遍历用在[分工与交接](../engineering/portable-computation.md#views)上，检查换了起点后需要哪些材料。
- **参与设计**　[libmeros](library-choice.md) 提供进程内计算，[数据视图提案](../proposals/libmeros.md)讨论如何复用已有数据，[Meros Proto](../proposals/meros-proto.md) 讨论如何交付结果。[路线图](../roadmap.md#joint-trial)记录实际验证过的范围与后续问题。
