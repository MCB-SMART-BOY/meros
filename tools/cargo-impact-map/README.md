# cargo-impact-map 0.3.0 开发版

两次解析结果各有 188 个包和 372 条依赖，升级后还需要复核哪些调用方？`cargo-deny` 从 0.22.2 升到 0.22.3 时，四条 Windows 依赖换了目标版本。`windows-sys@0.61.2` 的反向可达范围从 21 个包降为 10 个，`0.52.0` 则从 6 个增到 18 个。两个版本都一直存在。单看包名和总数会遗漏这次变化。

这个命令行工具从 `cargo metadata` 导出快照，之后可以离线查依赖、找调用方、比较两个版本。应用和 Rust 工程工具 [xtask](xtask/src/main.rs) 组成独立 Cargo 工作区，共用一份 `Cargo.lock`，跟随最新 stable Rust。

## 构建与升级

从 Meros 仓库的 `tools/cargo-impact-map` 目录运行 `cargo build --release --locked`。开发版依赖同一检出中 `../meros-proto/graph` 的 meros-graph 0.2.0 和它的 `serde` 特性。保留这两个工具的相对位置。运行 Meros 根工作区的宿主检查时，另在 Meros 仓库旁并排检出对应的 libmeros 0.2.0 源码。旧版注册表图包缺少新的错误类型。独立源码归档须等新版图包发布并通过发行检查。

快照格式沿用 0.1.0 的契约。0.3.0 增加可选的 JSON 诊断。单独使用二进制查询已有快照无需安装 Cargo。通过 Cargo 调用时，可用 `cargo-impact-map --version` 和 `cargo impact-map --version` 检查是否选择了同一版本。

## 先比较两个真实版本

在这个应用的根目录运行。首次构建需要稳定版 Rust 和可用的 crates.io 依赖。以下 Bash 命令把输出放在临时目录，不安装全局命令。

```bash
set -eo pipefail
export CARGO_TARGET_DIR="$(mktemp -d)"
cargo build --locked --release
export PATH="$CARGO_TARGET_DIR/release:$PATH"
cargo-impact-map --version
for version in 0.22.2 0.22.3; do
    cargo-impact-map export < "examples/cargo-deny-$version.metadata.json" > "$CARGO_TARGET_DIR/$version.json"
done
cmp "$CARGO_TARGET_DIR/0.22.3.json" examples/cargo-deny.map.json
cat "$CARGO_TARGET_DIR"/0.22.{2,3}.json | cargo-impact-map diff > "$CARGO_TARGET_DIR/diff.json"
cmp "$CARGO_TARGET_DIR/diff.json" evidence/cargo-deny-0.22.2-to-0.22.3.diff.json
cat "$CARGO_TARGET_DIR"/0.22.{2,3}.json | cargo-impact-map diff windows-sys@0.61.2
```

最后一行输出的 `impact` 中，`old`、`new`、`retained` 数组长度分别为 21、10、10。改查 `windows-sys@0.52.0` 得到 6、18、6。查询范围包含起点。只写 `windows-sys` 会因同时存在多个版本而被拒绝。

## 用自己的 Cargo 工程

先将上面的 `cargo-impact-map` 加入 PATH。在项目的旧版和新版各运行一次导出命令，结果保存到各自独立的文件。请保存实际项目版本、锁文件、来源、特性和目标平台。若只想比较版本，保持其他设置一致。

```bash
set -eo pipefail
work="$(mktemp -d)"
cargo metadata --format-version 1 --locked | cargo-impact-map export > "$work/snapshot.json"
cargo-impact-map list < "$work/snapshot.json"
```

从列表中取包名或带版本的名字。以下命令可以按实际项目替换 `serde`。也可以通过 `cargo impact-map` 调用。

```bash
cargo-impact-map deps serde < "$work/snapshot.json" | cargo-impact-map edges
cargo-impact-map impact serde < "$work/snapshot.json" | cargo-impact-map list
```

### 命令与输入

| 命令 | 从标准输入读取 | 写到标准输出 |
| --- | --- | --- |
| `export` | 完整解析的 Cargo metadata，格式版本 1 | 包、别名、平台条件、各个依赖实例组成的快照 |
| `deps PACKAGE` | 完整快照 | 从指定包出发沿依赖方向的所有可达包及其关系 |
| `impact PACKAGE` | 完整快照 | 从指定包出发反向可达的所有包及其关系 |
| `list` | 快照或子图 | 包的局部编号及名字和版本 |
| `edges` | 快照或子图 | 关系编号、来源编号和名字、目标编号和名字、种类、别名、平台条件 |
| `diff` | 两个完整快照，先旧后新 | 两侧的包、依赖实例差异与变化涉及的反向范围 |
| `diff PACKAGE` | 同上 | 相同的包与依赖差异，改为只核对指定包两侧的反向范围 |

- `diff` 直接读取两个 JSON 对象，可以用换行分隔。只读一个快照时 `PACKAGE` 还接受 `'#p53'` 这样的局部编号。单快照查询允许同名同版本的不同记录，但此时需要用编号选择。跨版查询只接受唯一的包名或 `名字@版本`。带版本的查询和快照包标签都要求恰好一个半角 `@`，名字和版本均非空。`diff`、`deps` 和 `impact` 会在读入前拒绝 `pkg@`、`@1` 和 `pkg@1@2`。
- 两种方向的可达范围均包含起点。普通、开发、构建依赖全部参与。列表和依赖表使用制表符分隔，无表头。平台列 `*` 表示原始 `target` 为 `null`。程序只处理 Cargo 给出的解析范围。在 Linux 过滤样本中，某些保留的端点仍有针对 Android 的 `dep_kinds`。此处按原样记录，不推断编译、链接、运行时调用或重编译范围。
- 每个输入对象及输出上限均为 64 MiB。一个快照最多 100,000 条记录，子图允许额外一条标识起点的记录。非法引用、重复编号或角色、歧义焦点、对比时传入局部子图等都会在输出结果前失败。管道使用方须检查退出状态。
- 默认不传递绝对路径、源码库地址、作者或其他包元数据。项目名、依赖别名和目标条件仍会出现在交付中，分享前请检查。

### 在脚本中处理失败

`cargo-impact-map --diagnostic-format=json diff` 和 `cargo impact-map --diagnostic-format=json diff` 都在子命令前接收全局选项。成功时 stdout 与普通模式逐字节相同，stderr 为空。失败时退出 1，stderr 只写一行 JSON。默认模式显示面向使用者的说明。两种模式都省略路径、原始输入、查询值和底层错误原文。

例如，新快照第 4 条记录的 `to` 没有指向任何已交付记录时，诊断可以是

```json
{"code":"impact.missing_target","stage":"validate","action":"resolve_target","side":"new","record_index":3,"record":"e1","role":"to","expected":"package"}
```

脚本按 `code`、`stage` 和 `action` 判断。旧档和新档的解码、校验失败分别带 `side=old` 和 `side=new`。有证据时附上原始 `records` 的零基 `record_index`、格式合法的局部编号 `record`、已声明的 `role` 和期望的目标种类 `expected`。未知角色只给出按角色键排序后的零基 `role_index`。解码的行列由解析器在当前输入片段内给出。重复角色键可能只得到 `impact.invalid_shape`，此时没有可靠的图记录定位。

| code | 处置 |
| --- | --- |
| `impact.invalid_argument` | `diff ""` 和 `diff '#p1'` 在读取 stdin 前失败。可省略焦点或使用包名、`名字@版本`。局部编号只用于单快照查询 |
| `impact.unknown_contract` | 检查交付的契约标识 |
| `impact.snapshot_required` | 将合法的 `deps` 或 `impact` 子图换为原始完整快照 |
| `impact.missing_role` | 补上缺失的角色 |
| `impact.missing_target` | 核对引用的局部编号及目标记录是否存在 |
| `impact.wrong_target_kind` | 改为指向期望种类的记录 |
| `impact.ambiguous_package` | 根据 `action` 选择单快照局部编号或跨版本的名字和版本 |

输入与业务校验失败时 stdout 为空。输出管道自身出错后已发送的字节无法撤回，调用方应丢弃不完整结果。向子进程写入时遇到 `BrokenPipe` 仍要等待子进程并读取其诊断。子进程失败是主错误，写端问题另记。只有子进程成功且输入发送完整才能采用结果。

## 跨版本的对应规则

`diff` 输出应用自己的 JSON 契约 `cargo-impact-map/diff/1`。先检查两份完整交付，再对照记录。**局部编号只在各自快照中有效。** 声明相同包名和版本来自同一来源是本次比较的前提。若可能发生路径替换、同名包从另一个注册表取得、Git 修订替换等情况，应先检查原始来源。仅凭当前快照发现不了同名同版本背后的源码替换。

1. `packages` 先按完全相同的 `名字@版本` 配对并计入 `unchanged`。同一份快照中若有同名同版本多条记录则拒绝对比。某个包名在两边各剩一个版本时，列入 `versions`。两边都有余项又无法唯一配对时，名字记入 `ambiguous`，余项分别记作 `removed` 和 `added`。版本对代表可比候选，不假定升级顺序、依赖兼容性或上游迁移意图。
2. `edges` 在已对齐的端点之间逐个抵消相同种类、别名和平台条件的实例。完全相同的重复关系保留次数。两边各余一条时用 `changed` 记录属性对，否则分别报告删除和新增。端点已经换版而属性未变的实例计入 `unchanged`。每条输出均保留对应一侧的实际版本。`changed` 只对照两条记录的差别，无法证明二者是同一个持久对象。
3. `focus` 默认为 `null`。此时 `impact.old` 的起点是删掉的包、换版的旧包、被移除或属性变化的旧依赖的来源包。新侧按对称规则从新增和变化记录出发。两侧独立求反向可达范围。仅旧侧存在的删除不自动给新侧补一个起点。`retained` 给出两侧范围中能对应的包对，包含换版后的对应包。
4. 传入 `PACKAGE` 后，`focus` 给出所选标签及其对应版本。若它只出现在一侧，另一侧为 `null`，可达范围为空。此时 `impact` 只计算这个焦点的反向范围，`packages` 和 `edges` 仍完整保留。这适合检查一次升级后旧调用方是否仍能到达指定依赖。

## 实际测量

[来源和采集方法](examples/SOURCES.md)涵盖六个连续发布件的两个平台范围，并保留旧版的 cargo-binutils 查询样本。下表仅列未过滤的相邻转换。计数均按上面的对应规则，包含根包。

| cargo-deny 版本 | 包新增 / 移除 / 换版 | 依赖新增 / 移除 / 属性变化 | 旧范围 / 新范围 / 留存 |
| --- | ---: | ---: | ---: |
| [0.20.2 → 0.21.0](evidence/cargo-deny-0.20.2-to-0.21.0.diff.json) | 7 / 29 / 112 | 39 / 115 / 2 | 159 / 136 / 129 |
| 0.21.0 → 0.22.0 | 0 / 1 / 24 | 3 / 6 / 0 | 43 / 42 / 42 |
| 0.22.0 → 0.22.1 | 0 / 0 / 3 | 0 / 0 / 0 | 3 / 3 / 3 |
| [0.22.1 → 0.22.2](evidence/cargo-deny-0.22.1-to-0.22.2.diff.json) | 0 / 0 / 21 | 0 / 0 / 0 | 28 / 28 / 28 |
| [0.22.2 → 0.22.3](evidence/cargo-deny-0.22.2-to-0.22.3.diff.json) | 0 / 0 / 3 | 4 / 4 / 0 | 14 / 14 / 14 |

- 0.20.2 → 0.21.0 中，`digest` 依赖 `crypto-common` 的别名从 `crypto_common` 改为 `common`。`cpufeatures` 对 `libc` 的 Android 条件也有变化。两边的 `syn` 和 `getrandom` 存在多版本歧义，分别列出新增和移除。没有强行指定后继版本。
- 0.22.1 → 0.22.2 共有 21 个换版对，而 [tame-index 的反向范围](evidence/tame-index.diff.json)只包含它自己及上游根包，跨版保留了这两个对应关系。
- 0.22.2 → 0.22.3 中，`errno`、`rustix`、`tempfile`、`winapi-util` 的 Windows 依赖改指另一已存在版本。[按 Linux AArch64 过滤后](evidence/cargo-deny-0.22.2-to-0.22.3.linux.diff.json)，两侧的 329 条依赖全部对应，变化涉及的反向范围各为 3 个包。

### 核对单份交付

`cargo-deny` 到 `tame-index` 有两个端点相同的依赖实例。下面最后一行会分别打印 `#e140` 开发依赖和 `#e141` 普通依赖。

```bash
set -eo pipefail
cargo-impact-map impact getrandom@0.4.3 < examples/cargo-deny.map.json > "$CARGO_TARGET_DIR/impact.json"
cmp "$CARGO_TARGET_DIR/impact.json" examples/getrandom-impact.json
cargo-impact-map list < "$CARGO_TARGET_DIR/impact.json"
cargo-impact-map edges < examples/cargo-deny.map.json | grep 'cargo-deny@.*tame-index@'
```

接收方可以运行 `cargo run --locked --example verify -- --read < examples/getrandom-impact.json`，独立检查局部引用并读取起点。未过滤的 `cargo-deny 0.22.3` 中，`getrandom@0.4.3` 的反向范围为 14 个包，按 Linux AArch64 过滤后为 4 个。旧版 `getrandom@0.2.17` 在两份快照中都是 6 个。

### 完整复核

在应用根目录运行 `cargo xtask check`，检查整个工作区的格式和 Clippy 警告，并以 release 配置测试所有目标。完整复核包含这些检查，还会构建主机程序和示例。xtask 从 Cargo 的 JSON 构建消息中找到本次生成的程序和复核器，将可执行文件路径直接传给复核器。每次查询都在空目录运行，子进程的 `PATH` 为空。复核器先向空焦点调用写入 2 MiB 输入，检查拒绝原因和退出状态。

```bash
cargo xtask verify
```

依赖已缓存时，可以运行 `CARGO_NET_OFFLINE=true cargo xtask verify` 让所有 Cargo 子进程离线执行。

- [单快照复核](examples/verify/graph.rs)直接根据 Cargo 的 `dependencies` 迭代到可达集合不再增长，逐条比对 `dep_kinds`、子图和原始记录。核对 [13 份快照的 4,446 个正反向查询](evidence/checks.json)，共计 2,223 个包次、4,409 个依赖实例、122 对有多条记录的端点。
- [跨版本复核](examples/verify/diff.rs)从两份 Cargo 输入独立对齐包，由有序列表逐次删除相同依赖，再重建影响范围。对照[历史报告摘要](evidence/comparisons.json)核对 28 份整体报告，含十个相邻转换、十个逆向、两组首尾比较、六组同版本切换平台，以及相邻转换下所有 1,810 个包级焦点。向复核器传入第二个参数可改用同名的原始元数据目录。
- [Rust 测试](tests/cli.rs)覆盖全量重编号、记录重排、同名多版本或多来源、平行关系、重复实例、别名和种类变化、循环引用、错误角色、焦点之外的损坏引用、局部子图和第三份输入等情形。

在 Meros 根目录可用本地构建的程序分别核对两项宿主检查。将 `CARGO_IMPACT_MAP_BIN` 设为该程序的绝对路径，将 `CARGO_IMPACT_MAP_DIR` 设为本目录的绝对路径，然后运行 `cargo xtask smoke graph-impact` 和 `cargo xtask smoke graph-diff`。独立发行另用 `cargo xtask impact-app` 验证源码归档、注册表依赖和主机附件。开发阶段的本地路径依赖不能通过这项发行检查。

最初的 Python 与 SQLite 对照脚本保留在 [Wave10](https://github.com/MCB-SMART-BOY/meros/releases/download/meros-preview-wave10/cargo-impact-map-0.1.0.zip) 和 [Wave11](https://github.com/MCB-SMART-BOY/meros/releases/download/meros-preview-wave11/cargo-impact-map-0.2.0.zip) 源码归档。见[来源与摘要](examples/SOURCES.md)。

## 应用与图包的分工

`metadata.rs` 为同一快照的 Cargo 包分配局部编号，每个 `deps[].dep_kinds[]` 对应独立的 `normal`、`dev` 或 `build` 关系。`meros-graph` 检查局部编号和所有角色引用。应用按依赖方向遍历，再用 `View::select` 保留关系与所引用的包、别名和平台记录。`delta.rs` 对齐两份已校验交付并生成对比报告。

试验格式 `meros-trial/1` 和 `cargo-impact-map/snapshot/1`、`cargo-impact-map/deps/1`、`cargo-impact-map/impact/1` 均沿用 0.1.0 的接口。子图用 `selection` 关系的 `root` 标记起点。结构校验无法确认来源真实性，也无法发现发送方整组省略的合法依赖。

程序和复核工具按 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 许可使用。
