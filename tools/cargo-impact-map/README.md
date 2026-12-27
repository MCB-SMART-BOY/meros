# cargo-impact-map 0.3.0

升级一个依赖后，哪些包还在使用旧版本？`cargo-impact-map` 读取 Cargo 已解析的依赖图，导出快照，列出直接和间接依赖，比较两次解析的结果。拿到快照的人可以离线复查，不需要原工程或 Cargo。

- [在自己的项目里找依赖](#在自己的项目里找依赖) · [用随包样本复查一次升级](#用随包样本复查一次升级)
- [命令参考](#命令参考) · [理解差异报告](#理解差异报告) · [排查失败](#排查失败) · [复验与格式](#复验与格式)

## 获取程序

从 [Meros v0.5.0 的发行附件](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0) 下载 `meros-0.5.0-SHA256SUMS` 和所需的归档。应用版本为 0.3.0。

| 使用场景 | 下载文件 | 内容 |
| --- | --- | --- |
| 运行 Linux AArch64 GNU 版 | `cargo-impact-map-0.3.0-aarch64-unknown-linux-gnu.tar.gz` | 可直接执行的命令、说明和许可 |
| 在本机编译或跟做样本 | `cargo-impact-map-0.3.0.tar.gz` | 独立 Cargo 工作区、锁文件、样本、对照报告和复验程序 |

在空目录中放好下载的文件。以下命令使用 Bash、GNU `sha256sum` 和 `tar`，默认选择源码包。使用二进制包时，将 `package` 改为 `cargo-impact-map-0.3.0-aarch64-unknown-linux-gnu`。从源码构建需要最新 stable Rust，首次构建可能从 crates.io 下载依赖。

```bash
set -eo pipefail
package=cargo-impact-map-0.3.0
awk -v file="$package.tar.gz" '$2 == file { print }' meros-0.5.0-SHA256SUMS | sha256sum --check --strict -
tar -xzf "$package.tar.gz"
cd "$package"
if [[ -f Cargo.toml ]]; then
    cargo build --locked --release --target-dir target
    export PATH="$PWD/target/release:$PATH"
else
    export PATH="$PWD:$PATH"
fi
cargo-impact-map --version
```

应看到 `cargo-impact-map 0.3.0`。上面的 `PATH` 只在当前会话生效。已安装 Cargo 时也可以用 `cargo impact-map`，先用 `cargo impact-map --version` 确认没有选中其他副本。

## 在自己的项目里找依赖

进入含 `Cargo.toml` 和 `Cargo.lock` 的项目目录。需要完整的依赖解析结果，请勿传入 `--no-deps`。下面的命令把结果写入新建的临时目录，不会覆盖旧快照。

```bash
set -eo pipefail
work="$(mktemp -d)"
cargo metadata --format-version 1 --locked | cargo-impact-map export > "$work/snapshot.json"
cargo-impact-map list < "$work/snapshot.json"
```

从列表中选一个包。下面以本工具源码工作区的 `meros-graph` 为例，请将 `package` 换成列表中的名字或版本标签。第一条查询沿着依赖向下找，第二条反向找出哪些包依赖它。查询结果都包含起点。

```bash
package=meros-graph
cargo-impact-map deps "$package" < "$work/snapshot.json" | cargo-impact-map edges
cargo-impact-map impact "$package" < "$work/snapshot.json" | cargo-impact-map list
```

若要复查升级，在旧版和新版工程中分别导出，给两份文件取不同的名字。保留各自的提交、锁文件、包来源、特性与目标平台。只比较版本时，让两侧的特性和平台设置保持一致。导出会省略 Cargo 源编号、文件路径和作者字段。**分享前仍需检查包名、依赖别名与平台条件**，其中可能有内部信息。

## 用随包样本复查一次升级

在源码包根目录或 Meros 仓库的 `tools/cargo-impact-map` 目录执行。样本来自真实发布的 `cargo-deny`，不必下载或编译它。先找到谁依赖 `tame-index`。

```bash
set -eo pipefail
work="$(mktemp -d)"
cargo-impact-map impact tame-index < examples/cargo-deny.map.json > "$work/callers.json"
cargo-impact-map list < "$work/callers.json"
cargo-impact-map edges < "$work/callers.json"
```

`list` 输出两个包。`edges` 列出两条依赖，`#e140` 是开发依赖，`#e141` 是普通依赖。同一对包可以有多个依赖实例。

```text
#p136	tame-index@0.28.1
#p16	cargo-deny@0.22.3
```

升级到 0.22.3 前后，Cargo 解析出的总数都为 188 个包、372 条依赖。用下面的命令找出哪些依赖改指了其他版本。`diff` 接受两个顺序相接的完整快照，旧的在前。`cmp` 成功时保持安静。

```bash
for version in 0.22.2 0.22.3; do
    cargo-impact-map export < "examples/cargo-deny-$version.metadata.json" > "$work/$version.json"
done
cat "$work/0.22.2.json" "$work/0.22.3.json" > "$work/pair.jsons"
cargo-impact-map diff < "$work/pair.jsons" > "$work/report.json"
cmp "$work/report.json" evidence/cargo-deny-0.22.2-to-0.22.3.diff.json
```

查看报告的 `edges.removed` 和 `edges.added`，可以看到 `errno`、`rustix`、`tempfile`、`winapi-util` 的 Windows 依赖换了目标版本。两版 `windows-sys` 始终共存，单看包名会混淆这两组使用者。下面用 `jq` 分别统计旧范围、新范围和两边都能对应的包数。

```bash
for label in windows-sys@0.61.2 windows-sys@0.52.0; do
    cargo-impact-map diff "$label" < "$work/pair.jsons" |
        jq -c '[.impact.old,.impact.new,.impact.retained] | map(length)'
done
```

```text
[21,10,10]
[6,18,6]
```

0.61.2 的反向范围缩至 10 个包，0.52.0 的扩大到 18 个。若只核对某个平台，请用相同的 `cargo metadata --filter-platform` 参数重新采集两侧快照。工具保留 Cargo 返回的 `dep_kinds` 和目标条件。可达范围适合用来选择复查对象，不能据此认定实际编译、重编译、链接或运行时调用。

## 命令参考

`cargo-impact-map [--diagnostic-format=json] 命令 [PACKAGE]` 从标准输入读取数据，把结果写到标准输出。`--help` 或 `-h` 查看用法，`--version` 或 `-V` 查看版本。

| 命令 | 输入 | 输出 |
| --- | --- | --- |
| `export` | 解析完整的 Cargo metadata，格式版本 1 | 完整快照 JSON |
| `deps PACKAGE` | 完整快照 | 指定包及其直接和间接依赖的子图 JSON |
| `impact PACKAGE` | 完整快照 | 指定包及其直接和间接使用者的子图 JSON |
| `list` | 完整快照或子图 | 局部编号、包名与版本 |
| `edges` | 完整快照或子图 | 关系编号、来源编号、来源包、目标编号、目标包、种类、别名、平台条件 |
| `diff` | 两个完整快照，先旧后新 | 全部差异和变化涉及的反向范围 |
| `diff PACKAGE` | 同上 | 全部差异和指定包的反向范围 |

- `list` 和 `edges` 输出无表头的制表符分隔文本。`normal`、`dev`、`build` 都参与遍历。平台条件 `*` 对应 Cargo 的 `target: null`。
- `PACKAGE` 可用唯一的包名或 `名字@版本`。带版本时只有一个半角 `@`，两侧都要有内容。单快照的 `deps` 和 `impact` 也接受 `list` 输出的局部编号，在 Shell 中要加引号，如 `'#p136'`。编号只在本次快照内有效。
- 每个输入对象与输出各限 64 MiB，`diff` 的总输入上限为 128 MiB。完整快照最多 100,000 条记录，子图可额外带一条起点记录。

## 理解差异报告

**先检查来源。** 快照不记录源码身份。相同名字和版本背后可能有不同的 Git 修订、注册表或路径替换，请用原始解析记录核对。单份快照里有重复的 `名字@版本` 时，`diff` 会拒绝比较。

| 字段 | 怎么读 |
| --- | --- |
| `packages` | 先抵消相同标签。某名字在两侧各余一个版本时，配成 `versions`。两侧均有余项却无法唯一配对时，名字进入 `ambiguous`，余项按 `removed` 和 `added` 列出。配对不能证明兼容性 |
| `edges` | 在已配对的端点之间按种类、别名和平台条件逐条抵消，保留重复次数。端点换版而属性不变仍计入 `unchanged`。同一对端点仅各余一条时列入 `changed`，其余列为删除和新增 |
| `focus` | 不传包时为 `null`。指定包时给出对应的旧、新标签。只在一侧存在时，另一侧为 `null`，该侧范围为空 |
| `impact` | 默认从各侧新增或删除的包、换版包和变化依赖的来源包反向遍历。传入包时只从它出发，`packages` 和 `edges` 仍完整。`old` 和 `new` 分开计算，`retained` 列出两边都在范围内的对应包对，含能配对的换版包 |

## 排查失败

默认诊断便于人阅读。脚本把 `--diagnostic-format=json` 放在子命令前，按 `code`、`stage` 和 `action` 判断。以下命令接着上面的升级样本执行，故意省略 `windows-sys` 的版本。程序退出 1，标准输出为空，标准错误只有一行 JSON。补上 `@0.61.2` 或 `@0.52.0` 就能继续。

```bash
cargo-impact-map --diagnostic-format=json diff windows-sys < "$work/pair.jsons" || test "$?" -eq 1
```

```json
{"code":"impact.ambiguous_package","stage":"select","action":"specify_version"}
```

| 看到的诊断 | 下一步 |
| --- | --- |
| `impact.invalid_argument` | 比较整图用 `diff`，省略空字符串。跨快照传包名或带版本的标签。`diff '#p1'` 或带有 `pkg@`、`@1`、`pkg@1@2` 的查询会在读取输入前失败 |
| `impact.package_not_found` 或 `impact.ambiguous_package` | 先 `list`。单份快照仍有重名时用局部编号，跨快照用带版本标签 |
| `impact.duplicate_package_label` | 同一份快照里有重复标签。核对来源，改为分别检查两侧，不能用局部编号跨版配对 |
| `impact.invalid_shape`、`impact.invalid_json` 或 `impact.incomplete_json` | 检查数据种类、字段和文件是否完整。导出时需有 `resolve`。比较时依次输入两个对象，不要包装成数组 |
| `impact.snapshot_required` 或 `impact.unknown_contract` | 将局部子图换成原始快照，检查 `contract`。差异报告不能作为快照继续查询 |
| `impact.missing_role`、`impact.missing_target` 或 `impact.wrong_target_kind` | 依次检查是否缺少角色、编号没有对应记录、引用对象的种类有误。优先从原始元数据重新导出 |
| `impact.write_failed` | 检查下游进程和输出介质，丢弃已写出的不完整结果 |

两份快照的解码和校验错误用 `side` 标出 `old` 或 `new`。有定位信息时，`line`、`column` 对应当前输入片段，`record_index` 是原始 `records` 中从零开始的位置，`record` 是格式合法的局部编号，`role` 和 `expected` 给出角色与期望的目标种类。未知角色仅给出按键排序后的零基 `role_index`。重复角色键可能在解码阶段就被拒绝，缺少记录定位。

成功时程序退出 0，诊断选项不改变结果字节。参数、输入或校验失败时没有结果。Shell 管道要检查整条管道的状态。向子进程发送数据时若遇到 `BrokenPipe`，仍需读取诊断并等待退出，避免遗漏子进程给出的拒绝原因。只有输入发送完整且程序成功时才采用输出。

## 复验与格式

在源码根目录运行 `cargo xtask check` 做格式、Clippy 和发行配置测试。`cargo xtask verify` 还会构建应用和独立复验程序，核对 13 份快照、4,446 次正反查询、28 份完整报告与 1,810 份指定包的报告。依赖已缓存时可用 `CARGO_NET_OFFLINE=true cargo xtask verify`。参见[样本来源与复现方法](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/tools/cargo-impact-map/examples/SOURCES.md)。

独立源码归档使用 crates.io 的 `meros-graph 0.2.0`，无需检出 Meros。完整仓库中的应用通过相对路径使用同仓图包，在仓库根运行 `cargo xtask run impact-dev`。`cargo xtask impact-app` 会核验发行依赖，并从归档重建程序、检查两种命令入口和宿主调用。

快照和子图沿用 `meros-trial/1`，契约分别为 `cargo-impact-map/snapshot/1`、`cargo-impact-map/deps/1` 和 `cargo-impact-map/impact/1`。子图的 `selection` 记录用 `root` 标出起点。差异报告使用 `cargo-impact-map/diff/1`。结构校验会检查引用，不能证明发送方交付了全部依赖。

程序与复验工具按 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 许可使用。
