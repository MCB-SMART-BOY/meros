# 演练一次文档改名和索引恢复

一篇使用指南引用了一份规范。有人给规范改了名，更新索引时又遇到中断。怎样找出该修的页面，判断手里的索引能否继续用？

下面从 [Meros v0.5.0 完整源码](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0)根目录运行。需要最新 stable Rust、Bash 和 `mktemp`。每次调用都会启动一个新进程。整段可直接复制，所有示例文件都写入新建的临时目录。练习保留各阶段的文件，方便比对。

```sh
(
  set -eu
  work=$(mktemp -d)
  printf '练习目录 %s\n' "$work"
  root="$work/site"
  state="$work/index"
  evidence_demo() {
    cargo +stable run --quiet --locked --manifest-path tools/evidence-index/Cargo.toml -- "$@"
  }

  # 1. 第一次导入，确认改名前谁在引用旧路径。
  mkdir -p "$root/docs" "$root/specs"
  printf '# 使用指南\n\n%s%s\n' '[规范]' '(../specs/old.md)' > "$root/docs/guide.md"
  printf '# 规范\n' > "$root/specs/old.md"
  evidence_demo update --root "$root" --state "$state"
  evidence_demo query --state "$state" --root "$root" --backlinks specs/old.md

  # 2. 只改文件名。先看当前文件，再看仍保留旧路径的索引。
  mv "$root/specs/old.md" "$root/specs/new.md"
  evidence_demo scan --root "$root"
  evidence_demo query --state "$state" --root "$root" --backlinks specs/old.md

  # 3. 保存第 2 代，导出并离线查找仍然引用旧路径的页面。
  evidence_demo update --root "$root" --state "$state"
  evidence_demo export --state "$state" --root "$root" > "$work/links.json"
  evidence_demo read --backlinks specs/old.md < "$work/links.json"
  printf '\n'

  # 4. 只把备份复制到空目录，模拟主文件缺失。保留完整的第 2 代。
  mkdir "$work/interrupted"
  cp "$state/index.bin.bak" "$work/interrupted/"
  evidence_demo recover --state "$work/interrupted"
  evidence_demo query --state "$work/interrupted" --root "$root" --backlinks specs/old.md

  # 5. 修正原文。在新目录重建，重启后检查新路径。
  printf '# 使用指南\n\n%s%s\n' '[规范]' '(../specs/new.md)' > "$root/docs/guide.md"
  evidence_demo update --root "$root" --state "$work/rebuilt"
  evidence_demo recover --state "$work/rebuilt"
  evidence_demo query --state "$work/rebuilt" --root "$root" --backlinks specs/new.md
)
```

## 逐步核对结果

| 步骤 | 要检查的值 | 能据此做什么 |
| --- | --- | --- |
| 1 | 首次更新为 `fresh`，`generation` 为 1。查询的 `drift.clean` 为 `true`，`backlinks` 只有 `docs/guide.md` | 把这篇指南列入改名时要复查的页面 |
| 2 | 扫描有一处断链。查询仍返回指南，但 `drift.missing` 有旧路径，`drift.added` 有新路径 | 查询在读第 1 代。此时依据扫描报告修链接 |
| 3 | 更新为 `incremental`，`generation` 为 2，`relations` 为 0。离线结果见下方 | 索引已反映改名。用 `broken_from` 找到仍引用旧路径的页面 |
| 4 | 两次命令都成功，分别在标准错误报告一次回退。读回的代次为 1，断链数为 0，但 `drift.clean` 为 `false` | 备份可读，内容早于改名。保留两份状态，核对原件 |
| 5 | 新目录从第 1 代开始。`broken_link_count` 为 0，`drift.clean` 为 `true`，新路径的来源是 `docs/guide.md` | 确认新目录与原件一致后，再让调用方使用新目录 |

第 3 步的离线查询返回以下 JSON。`matched` 表示导出当时与原件一致。这份原件本身有断链。

```json
{"generation":2,"revision":4,"source_check":"matched","backlinks_for":"specs/old.md","indexed":false,"backlinks":[],"broken_from":["docs/guide.md"]}
```

第 4 步的回退告警如下。`primary_missing` 指向缺失的主文件，`generation` 指向实际读到的备份。

```json
{"outcome":"warning","code":"primary_missing","stage":"recover","action":"verify_backup","file":"primary","generation":1}
```

## 遇到真实中断时

1. 暂停同一目录的写入方，保留原始 Markdown 和完整状态目录。用 `recover --state` 读回可用的代次。命令只读，不会把备份提升为主文件。
2. 用 `query --state` 搭配原来的 `--root` 比较当前文件。核对上次成功更新的代次、改动路径和预期引用。新建或回退后的索引可能复用代次和内部编号，仅凭代次无法判断内容相同。
3. 两份状态都无法读取时，先确认源目录完整，再按第 5 步另建索引。重建不恢复旧编号或删除历史。若原件也缺失，先从可信副本找回原件。
4. 写入命令的标准输出损坏时，丢弃不完整的输出。检查[诊断中的发布结果](../README.md#diagnostics-and-error-locations)，先读回再决定是否需要更新。不要自动重发写入。

[返回使用指南](../README.md) · [更新与恢复测试](../tests/evidence.rs) · [测量方法](validation.md)
