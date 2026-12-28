# evidence-index · 文档改名后，哪些页面还得修？

`evidence-index` 是查 Markdown 反向链接和断链的命令行工具。它读取项目里的 `docs/` 和 `specs/`，不改原文。

假设 `docs/a.md` 有两处链接指向 `specs/b.md`。把 B 改名为 `specs/c.md`，更新索引，再查旧路径。**反向链接空了，A 仍然要改。**

```json
{"generation":2,"revision":4,"source_check":"matched","backlinks_for":"specs/b.md","indexed":false,"backlinks":[],"broken_from":["docs/a.md"]}
```

旧路径已经没有对应的文档，所以 `backlinks` 为空。`broken_from` 列出仍在使用旧路径的页面。打开 A，记得修完两处。

要列出待修页面，同一页出现一次就够了。要把评语挂到**第二次**引用上，采集时就要[分别记录两次引用](../meros-proto/graph/README.md)。仓库首页、外部网址和章节名也不在[检查范围](docs/cli.md#scope)内。

## 准备命令

下载 [Meros v0.5.0 完整源码包](https://github.com/MCB-SMART-BOY/meros/releases/download/v0.5.0/meros-0.5.0-source.tar.gz)，按[发行页](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0)的校验清单核对后解压。工具随源码发行，没有单独发布到 crates.io。构建时依赖同一份源码里的库，请保留整个目录。

用 Bash 进入解压后的 `meros-0.5.0/` 根目录，在能看到 `tools/` 和 `crates/` 的这一层运行。需要 [rustup 安装的最新 stable Rust](../../CONTRIBUTING.md)，首次构建可能要下载依赖。

```sh
cargo +stable build --locked --manifest-path tools/evidence-index/Cargo.toml --target-dir target/evidence-demo
index="$PWD/target/evidence-demo/debug/evidence-index"
"$index" --help
```

已在 Arch Linux 安装 [meros-evidence-index 0.5.0-1](https://aur.archlinux.org/packages/meros-evidence-index) 的读者可跳过下载和构建，在 Bash 执行 `index=evidence-index`。两种方式下，`"$index" --help` 都会列出从 `scan` 到 `read` 的六个命令。

<a id="handoff"></a>

## 先导出，再查改名前后的引用

在刚才的终端里运行。示例只在新建的临时目录中写文件。每次先用 `update` 保存索引，再用 `export` 导出全部路径和链接。最后的 `read` 只读导出文件，接收者也可以稍后再选一篇文档反查。

```sh
(
  set -eu
  work=$(mktemp -d)
  cd "$work"
  printf '导出目录 %s\n' "$work"
  mkdir docs specs
  printf '# A\n\n[定义](../specs/b.md)\n[示例](../specs/b.md#example)\n' > docs/a.md
  printf '# B\n\n## Example\n' > specs/b.md

  show_sources() {
    "$index" update --root . --state state > update.json
    "$index" export --root . --state state > "$1"
    "$index" read --backlinks specs/b.md < "$1"
    printf '\n'
  }

  show_sources before.json
  mv specs/b.md specs/c.md
  show_sources after.json
)
```

记下首行打印的目录。里面有改名前的 `before.json` 和改名后的 `after.json`。第一条查询只有一个来源，虽然 A 中的两处链接分别指向 B 的开头和示例章节。

```json
{"generation":1,"revision":3,"source_check":"matched","backlinks_for":"specs/b.md","indexed":true,"backlinks":["docs/a.md"],"broken_from":[]}
```

第二条就是页首的结果。两次都是 `matched`，表示导出时索引与原文一致。即使存在断链，检查也能通过。交出任一份导出前，先确认命令成功退出，接收者有权看到这些路径。

## 从扫描到反查

- **只查眼下的断链**，在要检查的项目根目录运行 `"$index" scan --root .`。无需建索引。扫描成功时退出码为 0，另看 `broken_link_count` 和 `broken_links` 判断要修哪些页面。
- **准备给文档改名**，先[保存索引再反查](docs/cli.md#lookup)。`query --root` 会检查文件有没有变化，返回的名单仍来自已保存的索引。
- **要让脚本消费结果**，查[命令、退出码和 JSON 字段](docs/cli.md)，或[用 jq 从查询结果提取来源](../../docs/guides/compose.md)。

<a id="diagnostics-and-error-locations"></a>
<a id="deployment-model"></a>

## 排查失败

保留原文和状态目录。先看[标准错误中的诊断](docs/cli.md#diagnostics)，再[读回索引并核对原件](docs/recovery.md)。更新命令输出失败时，新索引可能已保存，不要自动重发。同一状态目录同时只能有一个写入方。

<a id="rebuilding-after-the-state-format-change"></a>

## 从旧状态格式重建

若旧目录里只有 `metadata.txt`、`store.csr` 或它们的备份，工具会报 `legacy_state`。保留旧目录，确认 Markdown 齐全后[另建索引并核对](docs/recovery.md#rebuild)。旧编号、修订历史和删除记录不会迁入。

<a id="architecture"></a>

## 理解与改进索引

<a id="dependency-boundary"></a>

只修好 A 中的一处链接时，能否同时查到新目标的引用和旧目标的断链？看[索引如何保存路径和关系](docs/design.md)，或直接读[数据模型](src/model.rs)。

<a id="commands"></a>
<a id="validation-record"></a>

准备贡献改动时，从源码根目录执行[测试与独立模型对照](docs/validation.md)，按[贡献指南](../../CONTRIBUTING.md)用 `git commit -s` 签署 DCO。许可任选 [MIT](../../LICENSE-MIT) 或 [Apache-2.0](../../LICENSE-APACHE)。
