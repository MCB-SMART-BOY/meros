# composition-trial

只交付被评过的引用，接收方还能数出原来有几次引用吗？这个源码实验在同一个 Store 的同一个读视图上，分别导出完整数据和评审所需的记录。两份材料都能找到被评的 `r2`，只有完整的一份还保留了 `r1`。

## 比较同一次提交的两份结果

在 Meros 仓库根目录，用 Bash、mktemp、jq 和稳定版 Rust 执行。只用仓库自带的[评审样本](../../docs/proposals/examples/citation-review.json)，无需现有存储。

```sh
(
  set -eu
  out=$(mktemp -d)
  cargo +stable run --quiet --locked --manifest-path tools/composition-trial/Cargo.toml -- "$out" < docs/proposals/examples/citation-review.json
  jq -c '.counts' "$out/audit.json"
  jq -c '[.records[].id] | sort' "$out/full.json" "$out/selected.json"
)
```

```text
{"r1":0,"r2":2}
["A","B","E","P","r1","r2","v1","v2"]
["A","B","E","P","r2","v1","v2"]
```

第一行来自库内反查。两次评审 `v1`、`v2` 都指向同一次引用。最后一行仍保留人 P 和报告 E，省去了无人评审的 `r1`。`audit.json` 含库内编号，只用于对照。应用交付前还要检查范围和权限。

[加载器](src/main.rs)只接收已知的可信样本。输出目录必须存在且为空。若看到 `expected an empty output directory`，请保留旧结果，重新创建临时目录。写文件过程中失败时，丢弃这一次的结果，不能根据已有文件推断整次导出成功。

- 核对两条路径是否逐字段一致，见[独立 jq 复算](../../docs/engineering/joint-trial.md#replay)和 `cargo +stable xtask run composition-trial`。
- 在自己的 Rust 项目中从两次引用开始，见[四条记录的交付教程](../../docs/guides/citation-review.md)。那里只有一次评审，省略了评审人与正文。
- 需要在进程间先限制字节数再检查角色，见[主机参考库](../meros-proto/README.md)。这个实验本身不提供通用文件格式或持久化服务。
