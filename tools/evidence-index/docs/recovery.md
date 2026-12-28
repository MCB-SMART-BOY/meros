# 更新失败后，怎样确认索引还能用？

## 遇到真实中断时

先暂停写入，保留原始 Markdown 和整个状态目录。一次失败可能发生在读取原文时，也可能发生在新索引已经保存、命令准备输出结果时。不要按退出码自动重发更新。

1. 读[标准错误里的诊断](cli.md#diagnostics)。若出现 `publication=published`，新文件已经发布。若为 `visible_sync_failed`，新文件已经可见，掉电后的持久性仍不确定。
2. 用 `recover` 只读打开状态目录，比较上次成功更新的代次、文档数和有效链接数。若同时收到 `action=verify_backup`，记录告警中的备份代次。`recover` 不会把备份提升为主文件。
3. 用 `query` 加上原有的 `--root` 比较当前文件。核对预期修改的路径和代表性的来源页。代次相同也可能属于不同历史，尤其是在回退或重建后。

已按[使用指南](../README.md#准备命令)准备 `"$index"` 后，在 Bash 中将 `state` 设为已有状态目录，`root` 设为原项目根目录。以下两条命令都不写入。

```sh
(
  set -eu
  "$index" recover --state "${state:?请先指定已有的状态目录}"
  "$index" query --state "$state" --root "${root:?请先指定原项目根目录}"
)
```

| 观察结果 | 接下来 |
| --- | --- |
| 主文件可读，`drift.clean` 为 `true`，引用符合预期 | 保留这份结果。如果只是输出失败，重新查询所需内容 |
| 从备份回退，或发现 `missing`、`changed`、`added` | 核对 Markdown 和告警代次。确认改动后决定是否更新或另建索引。无变化的 `noop` 不会补写主文件 |
| 主文件因权限或其他 I/O 问题无法读取 | 先排查目录和权限。工具不会用备份覆盖一个可能更新的不可读文件 |
| 两份快照都无效，项目已移动，或只有旧版双文件 | 核对原件后在新目录重建。若原件也缺失，先从可信副本找回原文 |

<a id="rebuild"></a>

## 另建索引

确认 `docs/` 和 `specs/` 中应有的原件齐全，再把 `root` 设为当前项目根目录。保留旧目录直到验收完毕。下面在当前工作目录创建一个新目录。请在适合长期保存索引的位置运行，若需要切换目录，先把 `root` 设为绝对路径。

```sh
(
  set -eu
  rebuilt=$(mktemp -d ./evidence-rebuilt.XXXXXXXX)
  printf '新状态目录 %s\n' "$rebuilt"
  "$index" update --state "$rebuilt" --root "${root:?请先指定完整的项目根目录}"
  "$index" recover --state "$rebuilt"
  "$index" query --state "$rebuilt" --root "$root"
)
```

检查 `drift.clean`、断链、文档数，再加 `--backlinks` 抽查来源页。通过后再切换调用方使用的状态目录。重建会重置代次和修订历史，重新分配对象编号，也不会带回旧删除记录。从早期备份继续更新时，后来分配过的编号也可能再次出现。两种情况下都要按路径重新查询编号。

## 在临时目录亲手验证

这段 Bash 命令只依赖准备好的 `"$index"` 和 `mktemp`，无需已有状态或文档。它先让一次更新因无效 UTF-8 失败，再修正编码和链接，最后只复制备份来模拟主文件缺失。原来的两代索引都保留。

```sh
(
  set -eu
  work=$(mktemp -d)
  cd "$work"
  printf '练习目录 %s\n' "$work"
  mkdir docs specs
  printf '# A\n\n[定义](../specs/b.md)\n[示例](../specs/b.md#example)\n' > docs/a.md
  printf '# B\n\n## Example\n' > specs/b.md
  "$index" update --root . --state state

  mv specs/b.md specs/c.md
  "$index" scan --root .
  printf '# Example\n\377' > docs/a.md
  if "$index" update --root . --state state; then
    exit 1
  else
    test "$?" -eq 1
  fi
  "$index" recover --state state

  printf '# A\n\n[定义](../specs/c.md)\n[示例](../specs/c.md#example)\n' > docs/a.md
  "$index" update --root . --state state
  "$index" query --state state --root . --backlinks specs/c.md

  mkdir interrupted
  cp state/index.bin.bak interrupted/
  "$index" recover --state interrupted
  "$index" query --state interrupted --root . --backlinks specs/b.md
)
```

**第一次失败。** 改名后 `scan` 发现一对路径断开。接着脚本写入一个无效字节，更新以 1 退出。标准错误指向排序后第一篇文档的第 11 个字节。随后 `recover` 仍能读到第 1 代。

```json
{"outcome":"error","code":"invalid_markdown_utf8","stage":"read_document","action":"fix_encoding","offset":10,"document_index":0}
```

**修正后。** 更新得到第 2 代。查询 `specs/c.md` 的来源是 `docs/a.md`，`drift.clean` 为 `true`，断链数为 0。

**只留备份。** 最后两次命令各自成功，并分别在标准错误报告同一条告警。

```json
{"outcome":"warning","code":"primary_missing","stage":"recover","action":"verify_backup","file":"primary","generation":1}
```

备份中也有两篇文档、一条有效链接、零条断链。它却仍然指向旧的 B。最后一次查询会列出消失的 `specs/b.md`、新增的 `specs/c.md` 和内容有变的 `docs/a.md`。这就是恢复时还要比较原文的原因。

[命令与输出](cli.md) · [状态文件怎样替换](design.md#snapshot) · [恢复测试](../tests/evidence.rs)
