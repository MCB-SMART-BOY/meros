# evidence-index 命令与输出

用 [README 的构建步骤](../README.md#准备命令)准备 `"$index"`。以下是 `"$index" --help` 的完整输出。`<repo>` 是要检查的项目根目录，`<dir>` 是一个项目专用的状态目录，`<path>` 是项目里的文档路径。

```text
usage:
  evidence-index scan --root <repo>
  evidence-index update --state <dir> --root <repo>
  evidence-index recover --state <dir>
  evidence-index query --state <dir> [--root <repo>] [--backlinks <path>]
  evidence-index export --state <dir> [--root <repo>]
  evidence-index read --backlinks <path> < snapshot.json
  evidence-index help
```

<a id="lookup"></a>

## 改名前查谁引用了这篇文档

以下示例在 Meros 源码根目录运行。首次导入用空目录，后续在同一项目复用这个目录。换项目时，替换 `--root` 和 `--backlinks`，同时给新项目分配单独的状态目录。

```sh
(
  set -eu
  state=$(mktemp -d)
  printf '状态目录 %s\n' "$state"
  "$index" update --root . --state "$state"
  "$index" query --state "$state" --root . --backlinks docs/README.md
)
```

检查 `backlinks_for` 是否为预期的目标，再读 `backlinks` 中的来源页。路径按字典序排列。若 `drift.clean` 为 `false`，名单来自旧索引。先查 `missing`、`changed`、`added`，确认没有误删或漏挂载的文档，再更新并重查。省略 `--root` 时 `drift` 为 `null`。

`--backlinks` 接受 `docs/a.md` 或 `specs/b.md` 这类从项目根目录起算的路径。用斜杠分隔，省略开头的 `./`，去掉章节名和查询参数。不能含空路径段、`.` 或 `..` 段。目标可以尚未收录。`query` 和 `read` 都会先检查参数，再读状态或标准输入。

<a id="scope"></a>

## 扫描范围

`scan` 递归读取根目录下 `docs/` 和 `specs/` 中扩展名为 `.md` 的普通文件，跳过以点开头的子项。根目录、路径和内容须为 UTF-8。Unix 文件名不能含反斜杠。根目录下若有普通文件占用 `docs` 或 `specs`，扫描会失败。

**缺少整个目录仍可扫描成功。** 例如 `specs/` 临时不可见时，成功的 `update` 可能把其中的旧文档视为删除。批量更新前先确认目录齐全，并检查 `scan` 的 `documents` 数量。

- 识别 Markdown 行内链接。从来源文件所在目录解析相对路径，允许 `..` 指向上层。以 `/` 开头从项目根目录算起。去掉查询参数和章节名后，目标必须仍在这两个目录下并以 `.md` 结尾。
- 忽略外部网址、纯章节链接、图片、反斜杠路径和越界目标。不检查标题是否存在。按文本提取，代码示例中形如链接的文字也可能被计入。
- 统计单位是去重后的来源和目标路径对。A 写两次指向 B 的链接，`links` 算 1。B 不存在时，`broken_link_count` 也只算 1。打开 `broken_links` 中的 `source`，查找并修正指向 `target` 的每一处链接。

要检查 Meros 仓库首页、包内 README 等其他位置，请用[仓库文档检查](../../../docs/engineering/verification.md)。

## 哪个命令读哪一份数据

| 命令 | 输入和影响 | 标准输出中值得先看的字段 |
| --- | --- | --- |
| `scan` | 重读原文，不用状态目录 | `documents`、`links`、`resolved_links`、`broken_link_count`、`broken_links` |
| `update` | 扫描全部原文，首次建索引或保存变化 | `mode`、`generation`、`added`、`updated`、`removed`、`relations_added`、`relations_removed` |
| `recover` | 只读主文件或可用的备份 | `generation`、`documents`、`relations`、`broken_link_count`。同时检查标准错误中的告警 |
| `query` | 查询已保存的索引。加 `--root` 比较原文，不刷新索引 | `backlinks_for`、`backlinks`、`drift`。省略目标时仍有索引摘要 |
| `export` | 导出已保存的路径和链接。加 `--root` 比较原文 | `source_check`、`generation`、`revision`、`graph` |
| `read` | 从标准输入读取一份完整导出，无需状态目录或原文 | `indexed`、`backlinks`、`broken_from` |

首次导入的 `mode` 为 `fresh`。有变化时为 `incremental`，文档路径和链接数量分别报告。`noop` 表示无变化，保留文件与代次。`generation` 是索引代次，`revision` 是内部存储的修订号。二者都只适合在同一段连续的索引历史中比较。

<a id="wire"></a>

## 接收离线导出

让生成方在 `export` 成功退出后交出完整的 JSON 文件。接收方可对同一份文件多次运行 `read`。详见[改名前后的两份结果](../README.md#handoff)。

| `indexed` | 名单 | 含义 |
| --- | --- | --- |
| `true` | `backlinks` 可为空 | 目标已收录，名单是直接引用它的来源页 |
| `false` | `broken_from` 非空 | 目标未收录，仍有页面引用它 |
| `false` | 两份名单都为空 | 没有收录该目标，也没有识别出指向它的链接 |

`source_check` 只反映导出时的比较。未传 `--root` 时为 `unchecked`，传入后为 `matched` 或 `drifted`。即便发现差异，导出的仍是原索引。`matched` 不能证明今天的文件没变，也不能证明原文没有断链。

### 自行读取 JSON

[导出与读取实现](../src/handoff.rs)使用 [meros-proto](../../meros-proto/README.md) 传递局部记录图。`graph.wire` 为实验格式 `meros-trial/1`，`graph.contract` 为 `urn:example:meros:evidence-links:1`。整份 JSON 上限 16 MiB，图最多 100,000 条记录。

| `graph.records` 种类 | 约束 |
| --- | --- |
| `document` | `name` 是已收录的根相对 Markdown 路径，包括无人引用的文档 |
| `missing` | `name` 是未收录且被引用的路径。两类路径合计无重复 |
| `link` | `roles.source` 和 `roles.target` 分别引用两篇文档的局部 `id` |
| `broken` | 来源是文档，目标为 `missing`。每个缺失路径至少有一个来源 |

用本次导出的局部编号关联两端。同一有序路径对只出现一次。核对外层 `documents`、`relations`、`broken_links` 分别等于 `document`、`link`、`broken` 的数量。注意这里的 `broken_links` 是数字，`scan` 和 `query` 的同名字段是列表。

文件不含绝对根路径、内部对象编号、正文或删除历史。公开路径仍可能泄露项目结构。格式校验只能发现部分损坏，交付双方需自行核对来源和读取权限。

<a id="diagnostics"></a>

## 退出码与失败处置

成功为 0，运行失败为 1，参数错误为 2。断链数大于 0 时扫描依然能成功。程序调用时直接执行 `evidence-index`，将标准输出和标准错误分开。失败时丢弃本次标准输出，包括看似完整的 JSON。

发生错误或回退时，标准错误有一行 JSON。失败时 `outcome` 为 `error`。用 `outcome` 区分错误和告警，按 `code`、`stage`、`action` 决定下一步。旧版从标准输出取错误或解析 `message` 的调用方需要调整。

| 诊断 | 下一步 |
| --- | --- |
| `invalid_query_path` | 修正 `--backlinks` 的写法。更换状态目录没有帮助 |
| `source_io`、`invalid_source_path`、`invalid_markdown_utf8` | 按阶段检查文件。按根相对路径排序后，`document_index` 给出文档序号，`offset` 给出字节偏移，均从 0 开始 |
| `state_missing`、`root_mismatch`、`legacy_state` | 分别检查状态目录、使用绑定的原根目录、保留旧文件另建索引 |
| `truncated`、`checksum_mismatch`、`invalid_csr`、`inconsistent_state` | 保留主文件与备份。`file` 标明 `primary` 或 `backup`。校验和偏移指向校验字段，CSR 偏移指向嵌入区起点。两份都失败时，`secondary` 保留备份错误码 |
| `state_io`、`meros_error` | 按阶段检查读取、事务、临时文件、轮换或发布。`secondary=cleanup_failed` 表示删除临时文件也失败了 |
| `invalid_json`、`invalid_snapshot`、`missing_target`、`wrong_target_kind` | 核对整份导出。图错误可带从 0 开始的 `record_index` 和预定义 `role` |
| `action=recover_and_compare` | 先[读回并比较](recovery.md)，不要自动重发写入 |

成功回退时，标准输出仍有业务结果，标准错误另报 `outcome=warning`、`action=verify_backup` 和备份代次。回退后写出结果又失败时，错误中的 `backup_warning.generation` 保留备份代次。若执行了 `update`，外层 `generation` 才是本次更新的结果代次。

`publication=published` 表示新文件已经发布，`unchanged` 表示无需写入。`visible_sync_failed` 表示替换已成功，目录同步失败，掉电后能否保留未知。没有这项信息时也不要自行推断写入已撤销。

[诊断](../src/diagnostic.rs)不回显路径、标题、正文、参数、内部编号或宿主错误文本。成功结果可含路径和文档状态，记录日志前核对权限。

[回到使用指南](../README.md) · [恢复和重建](recovery.md) · [索引原理](design.md)
