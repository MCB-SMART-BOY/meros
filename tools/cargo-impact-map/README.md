# cargo-impact-map 0.3.0

`cargo-impact-map` 把 Cargo 解析出的依赖图保存成快照。你可以比较两次解析，找出哪些包换了依赖，或把快照交给没有原工程和 Cargo 的同事离线复查。

**包数和依赖条数都没变，谁换了版本？** `cargo-deny` 从 0.22.2 升到 0.22.3，前后都是 188 个包、372 条依赖。两个版本的 `windows-sys` 始终共存。`errno`、`rustix`、`tempfile` 和 `winapi-util` 都从依赖 0.61.2 改为依赖 0.52.0。

| 从哪个包反向查 | 升级前 | 升级后 |
| --- | ---: | ---: |
| `windows-sys@0.61.2` | 21 个包 | 10 个包 |
| `windows-sys@0.52.0` | 6 个包 | 18 个包 |

范围包含起点和所有直接、间接依赖它的包，可据此选择复查对象。只想看当前工程的依赖树，用 `cargo tree` 即可。要确认哪些包实际参与了构建或需要重新编译，请查构建日志。

[复现这次升级](#复现这次升级) · [检查自己的工程](#检查自己的工程) · [命令参考](#命令参考) · [排查失败](#排查失败) · [比较规则](#比较规则)

## 复现这次升级

在空目录放好 [Meros v0.5.0](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0) 的[校验清单](https://github.com/MCB-SMART-BOY/meros/releases/download/v0.5.0/meros-0.5.0-SHA256SUMS)和 [cargo-impact-map 0.3.0 源码包](https://github.com/MCB-SMART-BOY/meros/releases/download/v0.5.0/cargo-impact-map-0.3.0.tar.gz)。源码包包含样本和对照报告，无需编译 `cargo-deny`。

- Linux AArch64 GNU 用户可再下载[预编译程序](https://github.com/MCB-SMART-BOY/meros/releases/download/v0.5.0/cargo-impact-map-0.3.0-aarch64-unknown-linux-gnu.tar.gz)，放在同一目录。这样复现下面的样本无需 Rust。
- 其他环境请准备最新 stable Rust 和 Cargo。首次构建可能要从 crates.io 下载依赖。

以下命令用 Bash、GNU `sha256sum`、`tar`、`cmp` 和 `jq`。校验清单还列有其他工具，`--ignore-missing` 只检查已下载的文件。请在同一个终端依次执行，`PATH` 只对当前会话生效。

```bash
set -eo pipefail
src=cargo-impact-map-0.3.0
bin=$src-aarch64-unknown-linux-gnu
sha256sum --check --strict --ignore-missing meros-0.5.0-SHA256SUMS
tar -xzf "$src.tar.gz"
if [[ -f "$bin.tar.gz" ]]; then
    tar -xzf "$bin.tar.gz"
    export PATH="$PWD/$bin:$PATH"
else
    (cd "$src" && cargo build --release --locked --target-dir target)
    export PATH="$PWD/$src/target/release:$PATH"
fi
cd "$src"
cargo-impact-map --version
```

最后一行应为 `cargo-impact-map 0.3.0`。已有同版命令时，直接从源码包根目录或 Meros 仓库的 `tools/cargo-impact-map` 目录继续。

### 哪四个包换了依赖

把随包的两份 Cargo 解析结果各导出一次。按先旧后新的顺序把两个完整 JSON 对象交给 `diff`，不用包成数组。`cmp` 将报告与随包答案逐字比较，相同就不输出。

```bash
set -eo pipefail
work="$(mktemp -d)"
for v in 0.22.2 0.22.3; do
    cargo-impact-map export < "examples/cargo-deny-$v.metadata.json" > "$work/$v.json"
    cargo-impact-map list < "$work/$v.json" | wc -l
    cargo-impact-map edges < "$work/$v.json" | wc -l
done
cat "$work/0.22.2.json" "$work/0.22.3.json" > "$work/pair.jsons"
cargo-impact-map diff < "$work/pair.jsons" > "$work/report.json"
cmp "$work/report.json" evidence/cargo-deny-0.22.2-to-0.22.3.diff.json
jq -r '.edges | .removed[], .added[] | [.from, .to] | @tsv' "$work/report.json"
```

两次计数都是 188 个包、372 条依赖。接着 `jq` 输出移除的四条依赖和新增的四条依赖。看每一行的左列就知道是谁换了版本。

```text
errno@0.3.15	windows-sys@0.61.2
rustix@1.1.6	windows-sys@0.61.2
tempfile@3.27.0	windows-sys@0.61.2
winapi-util@0.1.11	windows-sys@0.61.2
errno@0.3.15	windows-sys@0.52.0
rustix@1.1.6	windows-sys@0.52.0
tempfile@3.27.0	windows-sys@0.52.0
winapi-util@0.1.11	windows-sys@0.52.0
```

### 每个版本还有谁在用

只写包名会匹配两个版本。下面这条查询应退出 1，标准输出为空。`|| test` 让脚本能在这一步之后继续。

```bash
cargo-impact-map --diagnostic-format=json diff windows-sys < "$work/pair.jsons" || test "$?" -eq 1
```

标准错误给出的建议是指定版本。

```json
{"code":"impact.ambiguous_package","stage":"select","action":"specify_version"}
```

用相同的快照，补上版本重试。每行依次是包标签、旧范围大小、新范围大小和两侧共有的包对数。

```bash
for label in windows-sys@0.61.2 windows-sys@0.52.0; do
    cargo-impact-map diff "$label" < "$work/pair.jsons" |
        jq -r '[.focus.old, (.impact.old, .impact.new, .impact.retained | length)] | @tsv'
done
```

```text
windows-sys@0.61.2	21	10	10
windows-sys@0.52.0	6	18	6
```

0.61.2 的新范围里有 10 个包，包括它自己。把上面的 `jq` 命令换成 `jq -r '.impact.new[]'` 即可列出名字和版本。

## 检查自己的工程

这一步需要 Cargo。只有预编译包时，先在解压目录执行 `export PATH="$PWD:$PATH"`。进入含 `Cargo.toml` 和 `Cargo.lock` 的工程，或留在上面的源码包目录练习。需要完整的解析结果，请勿传入 `--no-deps`。

```bash
set -eo pipefail
project="$(mktemp -d)"
cargo metadata --format-version 1 --locked | cargo-impact-map export > "$project/snapshot.json"
cargo-impact-map list < "$project/snapshot.json"
```

从列表中选一个包。示例用本工具依赖的 `meros-graph`，换到其他工程时请替换 `package`。先看它依赖谁，再看谁依赖它。

```bash
package=meros-graph
cargo-impact-map deps "$package" < "$project/snapshot.json" | cargo-impact-map edges
cargo-impact-map impact "$package" < "$project/snapshot.json" | cargo-impact-map list
```

复查升级时，在两份工程中分别导出并分开保存，按[上面的顺序](#哪四个包换了依赖)比较。记录各自的提交、锁文件、包来源、特性和目标平台。若只比较版本，两边使用相同特性和相同的 `--filter-platform` 设置。程序保留 Cargo 返回的 `dep_kinds` 和条件表达式。

**分享前检查快照。** 导出会省略 Cargo 源编号、文件路径和作者字段，包名、依赖别名与平台条件仍可能包含内部信息。

## 命令参考

`cargo-impact-map [--diagnostic-format=json] 命令 [PACKAGE]` 从标准输入读取数据，向标准输出写结果。`--help` 或 `-h` 查看用法，`--version` 或 `-V` 查看版本。也可用 `cargo impact-map` 调用，先运行 `cargo impact-map --version` 核对 Cargo 找到的副本。

| 命令 | 输入 | 输出 |
| --- | --- | --- |
| `export` | 完整的 Cargo metadata，格式版本 1 | 快照 JSON |
| `deps PACKAGE` | 完整快照 | 指定包及其直接和间接依赖的子图 JSON |
| `impact PACKAGE` | 完整快照 | 指定包及其直接和间接使用者的子图 JSON |
| `list` | 快照或子图 | 局部编号、包名与版本 |
| `edges` | 快照或子图 | 关系编号、来源编号、来源包、目标编号、目标包、种类、别名、平台条件 |
| `diff` | 两个完整快照，先旧后新 | 全部差异及变化涉及的反向范围 |
| `diff PACKAGE` | 同上 | 全部差异及指定包的反向范围 |

`PACKAGE` 可用唯一的包名或 `名字@版本`。带版本时仅允许一个半角 `@`，两侧都要有内容。单快照查询还可用 `list` 输出的局部编号，如 `'#p136'`。在 Shell 中要加引号。编号只在这份快照里有效。

`list` 和 `edges` 输出无表头的制表符分隔文本。`normal`、`dev`、`build` 都参与遍历。平台条件 `*` 对应 Cargo 的 `target: null`。

每个输入对象与输出各限 64 MiB，`diff` 总输入上限为 128 MiB。完整快照最多 100,000 条记录，子图可额外带一条起点记录。快照和子图使用 `meros-trial/1`，契约分别为 `cargo-impact-map/snapshot/1`、`cargo-impact-map/deps/1` 和 `cargo-impact-map/impact/1`。子图的 `selection` 记录用 `root` 标记起点。差异报告使用 `cargo-impact-map/diff/1`。

## 排查失败

程序成功时退出 0，失败时退出 1。默认诊断写入标准错误。脚本把 `--diagnostic-format=json` 放在子命令前，按单行 JSON 的 `code`、`stage` 和 `action` 判断。成功时结果字节保持不变。

| 诊断 | 下一步 |
| --- | --- |
| `impact.invalid_argument` | 比较整图直接用 `diff`。`diff ""`、`diff '#p1'` 或带 `pkg@`、`@1`、`pkg@1@2` 的查询会在读取输入前失败 |
| `impact.package_not_found` 或 `impact.ambiguous_package` | 先对每份快照运行 `list`。单份快照重名时用局部编号，跨快照按[示例](#每个版本还有谁在用)指定版本 |
| `impact.duplicate_package_label` | 同一快照里有重复的 `名字@版本`，无法唯一配对。核对来源，分别检查两侧 |
| `impact.invalid_shape`、`impact.invalid_json` 或 `impact.incomplete_json` | 检查字段和输入完整性。导出时需有 `resolve`，比较时需有两个对象 |
| `impact.snapshot_required` | 将 `deps` 或 `impact` 子图换成原始完整快照 |
| `impact.unknown_contract` | 核对输入的 `contract`。差异报告不能当快照继续查询 |
| `impact.missing_role`、`impact.missing_target` 或 `impact.wrong_target_kind` | 分别检查缺失的角色、没有对应记录的编号、目标记录的种类。可从原始元数据重新导出 |
| `impact.write_failed` | 检查下游进程和输出介质，丢弃不完整的结果 |

两份快照的解码和校验错误用 `side` 标出 `old` 或 `new`。`line`、`column` 定位当前输入片段。若能定位记录，`record_index` 是原始 `records` 中从零开始的位置，`record` 是合法的局部编号，`role` 和 `expected` 表示角色和期望的目标种类。未知角色只给出按键排序后的零基 `role_index`。重复角色键可能在解码时就被拒绝，缺少记录定位。

参数、输入或校验失败时标准输出为空。检查整条管道的状态。若写入子进程时遇到 `BrokenPipe`，仍需读取诊断并等待退出，避免遗漏它拒绝输入的原因。只有输入发送完整且程序成功时才采用结果。

## 比较规则

回到源码包根目录，查 `cargo-deny 0.22.3` 快照里谁依赖 `tame-index`。同一对包之间可以有多条依赖。

```bash
cargo-impact-map impact tame-index < examples/cargo-deny.map.json | cargo-impact-map edges
```

```text
#e140	#p16	cargo-deny@0.22.3	#p136	tame-index@0.28.1	dev	tame_index	*
#e141	#p16	cargo-deny@0.22.3	#p136	tame-index@0.28.1	normal	tame_index	*
```

`#e140` 是开发依赖，`#e141` 是普通依赖。合并这两行就无法判断下一次删除的是哪一种。`diff` 分四步比较。

1. **对齐包。** `packages` 先匹配相同的 `名字@版本`。某名字在两侧各剩一个版本时，配成 `versions`。两侧均有余项却无法唯一配对时，名字进入 `ambiguous`，余项按 `removed` 和 `added` 列出。配对不能证明版本兼容。
2. **比较依赖。** `edges` 在对齐的端点间按种类、别名和平台条件逐条抵消，保留重复次数。端点换版而属性不变仍计入 `unchanged`。同一对端点仅各余一条时列为 `changed`，其余记作删除和新增。
3. **确定起点。** 不指定包时 `focus` 为 `null`。两侧都从换版包和依赖属性有变化的来源包出发。旧侧另加删除的包及被删依赖的来源包，新侧另加新增的包及新增依赖的来源包。指定包时只从 `focus` 中对应的标签出发，缺失侧为 `null`，范围为空。`packages` 和 `edges` 仍报告全部差异。
4. **向上找使用者。** `impact.old` 和 `impact.new` 在各自快照中独立遍历，`retained` 列出两个范围内能对应的包对，包括换版的包对。

**核对来源是比较的前提。** 快照不保留源码身份。即便名字和版本相同，Git 修订、注册表或路径也可能已经改变。请用原始解析记录核实来源。引用检查也无法证实发送方交付了全部依赖。

## 复验和贡献

在应用源码根目录运行 `cargo xtask check` 检查格式、Clippy 和发行配置测试。`cargo xtask verify` 还会构建程序，用独立模型核对 13 份快照、4,446 次正反向查询、28 份完整报告与 1,810 份指定包报告。缓存齐备时可用 `CARGO_NET_OFFLINE=true cargo xtask verify`。参见[样本来源与复现方法](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/tools/cargo-impact-map/examples/SOURCES.md)。

独立源码包使用 crates.io 的 `meros-graph 0.2.0`。在完整 Meros 仓库开发时，应用使用同仓图包。从仓库根目录运行 `cargo xtask run impact-dev` 验证本地修改，在正式标签 `v0.5.0` 的干净检出中，`cargo xtask impact-app` 先比对注册表图包和本地源码（含 README），再检查归档重建、两种命令入口和宿主调用。提交前阅读[贡献指南](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/CONTRIBUTING.md)，使用 `git commit -s` 签署 DCO。

程序和复验工具按 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 许可使用。
