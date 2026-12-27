# evidence-index · 检查 Markdown 链接

给一份规范改名时，先找出哪些页面引用它。改名后，再查哪些页面还指向旧路径。`evidence-index` 读取项目根目录下的 `docs/` 和 `specs/`，只在指定的状态目录保存索引，不修改原文。

| 现在想知道什么 | 用哪个命令 | 看哪个结果 |
| --- | --- | --- |
| 当前文件里哪里有断链 | `scan` | `broken_links` 的 `source` 和 `target` |
| 谁直接引用了这篇文档 | `update` 后 `query --backlinks` | `backlinks` 按来源路径排序 |
| 现有索引是否落后 | `query --root` | `drift.clean`，以及 `missing`、`changed`、`added` |
| 更新中断后还能读到哪一代 | `recover` | `generation` 及标准错误上的回退告警 |
| 交出一份索引让别人自行反查 | `export` 后 `read` | `source_check`、`indexed`、`backlinks` 和 `broken_from` |

[用两篇临时文档演练改名和恢复](docs/recovery.md) · [离线反查](#handoff) · [排查失败](#diagnostics-and-error-locations) · [给 Rust 调用方的说明](#architecture)

## 从扫描到反查

下载 [Meros v0.5.0](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0) 的完整源码，解压并进入含 `tools/` 和 `crates/` 的根目录。这个工具随源码交付，依赖同一份源码里的库。请保留整个目录。按[贡献指南](../../CONTRIBUTING.md)准备最新 stable Rust，首次构建可能需要下载依赖。

**先扫描一次。** 用 Cargo 直接执行，无需创建状态目录。把 `--root .` 中的点换成另一个项目的根目录，就能检查那个项目。

```sh
cargo +stable run --quiet --locked --manifest-path tools/evidence-index/Cargo.toml -- scan --root .
```

扫描成功会在标准输出写一份 JSON。检查 `broken_link_count` 是否为 0。若大于 0，打开 `broken_links` 中的来源页，修正目标路径并重新扫描。命令成功只表示扫描完成，有断链时仍以 0 退出。

在 Arch Linux 上，已安装 [meros-evidence-index](https://aur.archlinux.org/packages/meros-evidence-index) 的读者也可直接运行 `evidence-index scan --root .`。用 `evidence-index --help` 核对本机命令。下文用 Cargo 执行所下载的版本。

**改名前先查来源。** 以下 Bash 示例在新的临时目录里建索引，重新打开后查询 `docs/README.md` 的引用。记下首行打印的目录就能复用这份索引。

```sh
(
  set -eu
  state=$(mktemp -d)
  printf '索引目录 %s\n' "$state"
  evidence_cli() {
    cargo +stable run --quiet --locked --manifest-path tools/evidence-index/Cargo.toml -- "$@"
  }
  evidence_cli update --root . --state "$state"
  evidence_cli recover --state "$state"
  evidence_cli query --state "$state" --root . --backlinks docs/README.md
)
```

- 首次 `update` 的 `mode` 为 `fresh`。以后在同一目录更新，有变化时为 `incremental`。工具会重读全部文档，只修改有差异的记录。`added`、`updated`、`removed` 列出文档变化，`relations_added` 和 `relations_removed` 统计实际增删的链接。没有变化时为 `noop`，不重写文件。
- `recover` 只读。对照上次成功更新的 `generation`（代次）、`documents`（文档数）和 `relations`（有效链接数）。若提示使用了备份，先[检查原件和备份的差异](docs/recovery.md#遇到真实中断时)。
- `query` 返回已保存的索引。`--backlinks` 使用从根目录起算的路径，省略 `./` 和章节名。加 `--root` 会比较当前文件，**不会刷新名单**。当 `drift.clean` 为 `false`，检查消失、变更和新增的文件，确认原件齐全后再更新并重查。省略 `--root` 时 `drift` 为 `null`。

**改名后再扫描。** 更新索引会把改名视为删除旧路径、添加新路径。旧目标不再收录，反查它会得到空名单。即使如此，原文仍可能有旧链接。用 `scan` 找出这些断链。

长期使用时，给每个项目分配一个独立、持久的状态目录，同一时间只允许一个写入方。原始 Markdown 是重建依据。更新前确认扫描根目录正确，尤其当某个目录暂时不可见时。缺少 `docs/` 或 `specs/` 是允许的，原先收录的页面会被视为删除。

<a id="handoff"></a>

## 先导出，稍后任选一页反查

若已知道目标页，只需把 `query` 的结果[交给 jq](../../docs/guides/compose.md)。想让接收方稍后任选目标，就用 `export` 导出路径和链接。下例在源码根目录用 Bash 运行。只在导出命令成功后交出 `links.json`。接收方用 `read` 即可查询，无需原文或状态目录。

```sh
(
  set -eu
  tmp=$(mktemp -d)
  printf '导出目录 %s\n' "$tmp"
  index_cli() {
    cargo +stable run --quiet --locked --manifest-path tools/evidence-index/Cargo.toml -- "$@"
  }
  index_cli update --state "$tmp/state" --root . > "$tmp/update.json"
  index_cli export --state "$tmp/state" --root . > "$tmp/links.json"
  index_cli read --backlinks docs/README.md < "$tmp/links.json"
)
```

`indexed` 告诉读者目标是否在这份索引中。`backlinks` 是指向已收录文档的来源。若目标已不存在，`backlinks` 为空，`broken_from` 列出仍指向该路径的来源。未收录且没有断链指向时，两份名单都为空。

`source_check` 只描述导出时的检查。不传 `--root` 得到 `unchecked`。提供原根目录时，比较结果为 `matched` 或 `drifted`。后者仍导出原索引，直到再次执行 `update`。把文件带到另一台机器上，昨天的 `matched` 不能证明今天的原件没有变化。`generation` 和 `revision` 也不能跨根目录或重建后的历史比较。

### 独立程序需要知道什么

[导出与离线读取实现](src/handoff.rs)在 [`meros-proto`](../meros-proto/README.md) 的局部记录图外保留索引代次、库修订号、来源检查和三项数量。`graph.wire` 使用实验格式 `meros-trial/1`，`graph.contract` 为 `urn:example:meros:evidence-links:1`。只消费完整的一份 JSON。文件上限为 16 MiB，图最多 100,000 条记录。

| `graph.records` 中的种类 | 内容 |
| --- | --- |
| `document` | `name` 是已收录的根相对 Markdown 路径。包括无人引用的文档 |
| `missing` | `name` 是未收录且被引用的路径。两类路径合计无重复 |
| `link` | `roles.source` 和 `roles.target` 分别引用两篇文档的局部 `id` |
| `broken` | 来源指向文档，目标指向 `missing`。每个缺失路径至少有一个来源 |

按局部编号先关联两端，同一有序路径对只计一次。核对 `documents`、`relations` 和 `broken_links` 分别等于 `document`、`link` 和 `broken` 的数量。这些检查能发现部分损坏，无法认证来源。文件不含绝对根目录、内部对象编号、正文或删除历史。它只保留索引已识别的路径对，同一篇原文内的多次引用无法还原。交付前确认接收者有权看到这些路径。

[验证义务工具](../meros-audit/README.md)也会读取这份导出。`meros-materials` 采集 `matched` 的索引并另记正文摘要。`meros-audit` 从 `link` 和 `broken` 找出修改规范前后直接引用该路径的 `docs/` 页面。只改规范正文时，链接图可以完全不变。哪些测试仍可支持原有义务，要另查[受影响的输入版本](../../docs/engineering/obligation-audit.md#versions)。

## 哪些链接会被报告

扫描递归读取两个目录中扩展名为 `.md` 的普通文件，跳过以点开头的子项。根目录、文档路径和内容须为 UTF-8，Unix 文件名不能含反斜杠。同名普通文件占用 `docs` 或 `specs` 时扫描失败。仓库首页、包内 README 等不在范围内，检查整个仓库见[验证指南](../../docs/engineering/verification.md)。

工具识别 Markdown 行内链接，按来源文件所在目录解析相对路径，`..` 代表上一级目录，开头的 `/` 从仓库根目录算起。只看 `docs/`、`specs/` 里的 `.md` 目标，忽略外部地址、纯章节链接、图片、反斜杠路径和越界目标。它去掉目标后的章节名和查询参数，不检查标题是否存在。工具按文本提取链接，代码示例中形如链接的文字也可能被计入。

每篇文档保存去重排序后的全部目标路径，包括尚不存在的目标。只有两端都存在时，才单独记录一条「来源页链接到目标页」的关系（`evidence.links_to`）。同一页三次链接到同一目标，也只记一条。

<a id="architecture"></a>
## 一次编辑会改动什么

假设 A 同时引用 B 和 C。把指向 C 的链接改成指向 D 后，索引保留 A → B 这条记录的编号，删除 A → C；若 D 存在则新增 A → D。只改正文会保留全部链接编号。稍后新建 D 时，即便 A 没有再次编辑，索引也会补上关系。

如果你想把这种查询用在自己的 Rust 程序里，可以从[数据模型](src/model.rs)和[更新与查询](src/state.rs)看起。每份文档在内存存储（Store）中是一个有编号的对象。每条链接也是独立的对象，`source` 和 `target` 是它的两个角色，分别表示来源和目标。索引用 [`Links::register_roles`](../../crates/meros/src/links.rs) 声明关系规则，要求每个角色恰好指向一份文档。

1. **扫描。** 每次完整读取和解析文档，按路径排序。即使大小和修改时间都没变，也会比较文档记录和内容指纹。`fnv1a64` 用于检测变化，不能证明数据来源可信。
2. **核对。** `apply_scan` 要求完整扫描结果，缺失的路径会被当成删除。按路径排序后与已有目录逐项对照，验证变更的记录。文档增删、路径解析和断链修复由索引负责。关系总数从恢复校验得出，常驻时按增删维护。
3. **提交。** 文档和链接要一起成功或一起撤销，因此放在同一笔事务中。先移除消失文档的关联链接，后续操作能看到前面的删除。已有来源的链接列表变化时，`BinaryRelation::diff` 比较仍存在的目标。新增文档时检查所有文档对它的引用。写入标记为 `Observed`，表示从文件观察到的记录。事务成功后才更新目录、计数和删除记录；`apply_scan` 只修改内存，命令行 `update` 还会保存到文件。
4. **反查。** `backlinks(path)` 从路径找到目标编号，用 `Links::sources` 取得指向它的关系和来源编号，再查出来源路径并排序。`links()` 会收集全部关系对。命令行 `query` 还要恢复已保存的索引、统计状态和断链，加 `--root` 还会重读文件。测单次内存反查时请单独计时。

`EvidenceDocument` 的注册名为 `evidence.document/v1`。它保存路径、标题、状态、字节数、行数、指纹和引用目标。标题取首个以 `#` 标记的 Markdown 标题，缺失时用不带扩展名的文件名。状态从 `Status:` 或 `状态：` 行提取，缺失时为 `unspecified`。

### 在进程内跟踪反向引用

如果甲和乙都引用丙，甲撤回后丙仍有一个来源。甲撤回的同时丁接手，丙的来源数量保持不变，但来源列表必须更新。这里的支持只表示直接引用，重复提到同一路径只算一个来源，引用不能证明文档内容为真。

| 读取目标 | 成功提交后看 `UpdateReport` 的哪些内容 |
| --- | --- |
| 具体增删了哪些关系 | `links.added` 和 `links.removed` 保留关系、来源和目标各自的编号（ID）。删除端点后也能识别它。Rust 的 `relations_added()` 和 `relations_removed()` 从这里计算，命令行只报告数量 |
| 每个目标还有几个来源 | `backlink_deltas()` 按目标返回非零净变化。将 `after(before)` 应用于同一基线的计数。结果为 `Some(0)` 时最后一个来源已消失，得到 `None` 时须重建。只查询当前列表可直接使用 `backlinks(path)` |
| 一个读者是否漏掉变化 | 常驻调用方可用 `meros::ChangeWindow` 按 `base_generation` 和 `generation` 发布回执。失败和 `noop` 跳过，正文修改即使无边变化也推进版本。窗口过期或恢复快照后从当前索引重建，并为恢复后的发布流分配新标识 |

参见[多来源、批内抵消、失败回滚和重启的可执行示例](tests/evidence.rs)。窗口由调用方选择容量，索引文件不写入历史回执。

<a id="deployment-model"></a>
## 文件发布和中断恢复

**同一时间，一个状态目录只交给一个写入方。** 工具没有跨进程锁。索引使用规范化的仓库根路径生成存储标识 `StoreId`，移动仓库后请在新目录重建索引。默认 `BoundStore` 不能直接让多个线程共享引用（`!Sync`），进程内也要依次访问。

[状态文件](src/state.rs) `index.bin` 以 `EVINDEX2` 开头，包含索引版本、规范化根路径、删除记录、完整的 Meros 存储快照（CSR v1）和校验和。恢复时从文档记录重建目录，并核对路径唯一性、目标、关系对和删除记录范围。

- 有修改时，先写入并同步临时文件，把有效的旧主文件提升为 `index.bin.bak`，再替换主文件并同步目录。目录同步报错时新文件可能已经可见，应先恢复核对。
- 主文件缺失或无效时尝试备份，覆盖两次重命名之间的中断窗口。其他读取错误会停止操作。回退后若没有变化，`noop` 也不会重写主文件。下一次有变化时保留有效备份。
- 此流程依赖文件系统支持重命名替换和目录同步。索引只保存快照，没有逐笔事务日志。原始 Markdown 是重建依据。

<a id="rebuilding-after-the-state-format-change"></a>
## 从旧状态格式重建

旧版 `metadata.txt` 和 `store.csr` 及其备份不能作为 v2 状态加载。只有旧文件时会返回 `legacy_state`，原文件保留。请保留旧目录，在前述命令中为 `update` 换一个空的状态目录，从源文档重新导入。

新导入会重置索引版本和库内修订历史，重新分配对象编号，并丢弃旧删除记录。先用 `recover` 确认能加载，再用[前面的反查命令](#从扫描到反查)核对新索引与源文件，抽查反向引用后再切换。回退到早期快照后，快照之后分配过的编号也可能重新出现。两种情况下都要按路径重新查找编号。

<a id="diagnostics-and-error-locations"></a>
## 排查失败

**先看退出码，再决定能否使用标准输出。** 工具退出码为 0 表示成功，1 表示运行失败，2 表示参数错误。发生错误或回退时，工具在标准错误写一行 JSON 诊断。程序接入时直接调用构建出的 `evidence-index`，避免混入 Cargo 的构建消息。失败时 `outcome` 为 `error`，校验失败时标准输出为空。写出失败可能留下部分数据，丢弃这次输出。旧版读取标准输出错误或解析 `message` 的程序应改读标准错误的 `code`、`stage`、`action`。

`query` 和 `read` 在读取状态或标准输入前检查 `--backlinks`。目标必须是 `docs/` 或 `specs/` 下的根相对 Markdown 路径。路径越界时退出码为 2，诊断是 `invalid_query_path`。合法路径即使尚未收录也能查询。

例如下列诊断指向按路径排序后的第一篇文档中第 11 个字节。修正文件编码后再更新。

```json
{"outcome":"error","code":"invalid_markdown_utf8","stage":"read_document","action":"fix_encoding","offset":10,"document_index":0}
```

| 情况 | 处置 |
| --- | --- |
| `source_io`、`invalid_source_path`、`invalid_markdown_utf8` | 按 `stage` 检查根目录、目录项或文件。`document_index` 从 0 开始，按扫描到的根相对路径排序，`offset` 为从 0 开始的字节偏移 |
| `state_missing`、`root_mismatch`、`legacy_state` | 分别检查状态目录、使用原仓库根目录、保留旧文件另建索引 |
| `truncated`、`checksum_mismatch`、`invalid_csr`、`inconsistent_state` | `file` 为 `primary` 或 `backup`。保留两份文件。校验和偏移指向校验字段，CSR 偏移指向嵌入区起点。两份都失败时 `secondary` 记录备份错误码 |
| `state_io`、`meros_error` | 根据阶段检查读取、事务、临时文件、轮换或发布。临时文件删除失败另记 `secondary=cleanup_failed` |
| `invalid_json`、`invalid_snapshot`、`missing_target`、`wrong_target_kind` | 检查整份交付。图错误可带原记录的 0 基 `record_index` 与预定义 `role`，无须从文字猜测 |
| `action=recover_and_compare` | 先 `recover` 并用 `query --root` 核对代次和差异。禁止根据失败退出码自动重发更新 |

使用备份成功时，标准输出仍是业务结果，标准错误另报 `outcome=warning`、`action=verify_backup` 和备份的 `generation`。若本次还发布了增量，业务结果会给出新的代次。回退后输出失败时，唯一一条错误诊断中的 `backup_warning` 保留这份告警。`backup_warning.generation` 是恢复时选中的备份代次。若执行的是 `update`，外层 `generation` 是本次更新的结果代次。目录同步失败时 `publication=visible_sync_failed` 表示换名已成功，掉电后的持久性未知。更新成功后写标准输出失败时，`publication=published` 或 `unchanged` 与 `generation` 分别说明已发布或无需写入。

Rust 调用方直接匹配 [Error](src/error.rs)，通过 `std::error::Error::source` 取得原始 I/O、Meros、关系、编解码或图错误。`EvidenceIndex::backup_warning()`、`UpdateReport::backup` 和 `QueryReport::backup` 标明回退。只有获准访问输入的本机调用方才应读取路径与底层详情。[命令行诊断](src/diagnostic.rs)不回显路径、标题、正文、参数、内部编号或宿主错误文本。成功结果包含业务所需的路径与状态，交付前仍需确认读取权限。

<a id="dependency-boundary"></a>
## 开发依赖

工具有独立的 [Cargo 工作区](Cargo.toml)和[锁文件](Cargo.lock)，采用 Rust 2024，禁止不安全代码。`publish = false` 表示工具不单独发布到 crates.io。[meros](../../crates/meros/README.md) 负责索引与存储，[meros-proto](../meros-proto/README.md) 负责有界读写与局部图检查，`serde` 派生应用自己的外层字段。旧版依赖成本见[迁移记录](docs/validation.md#facade-migration-record)，初次接入的对照见[首批验收](../../docs/engineering/reference-handoff.md)。

<a id="commands"></a>
## 运行测试与测量

```sh
cargo +stable xtask run fmt-consumer lint-consumer evidence-index evidence-reference
cargo +stable run --locked --release --quiet --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --stages --root . --cycles 3
cargo +stable run --locked --release --quiet --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --synthetic 500 --cycles 3
```

第一行运行格式、Clippy、测试和独立 Rust 模型对照。模型在副本上演练增删改，再比较重启前后的索引。后两行分别测仓库副本和合成文档。

`incremental_avg_ms` 包含完整更新。`apply_scan_avg_ms` 只测内存核对，排除扫描、恢复和写盘。`backlinks_avg_us` 单独测一个目标的反查。

`--stages` 将正文修改、无变化和单条链接变化分开，每种重复 `--cycles` 次。`avg_ms.*.wall` 含索引释放，扫描的三类 `*_work` 相加得到 `scan`。该实验使用源文件的临时副本，要求至少一个文档可新增自链接。若要保留副本并选择文件系统，使用 `--work-dir` 指向已存在父目录下尚未创建的新目录。

<a id="validation-record"></a>
## 验证记录

参考[完整更新各阶段](docs/validation.md#full-update-stages)、[关系查询与增量更新](docs/validation.md#relation-queries-and-incremental-updates)以及[真实仓库、长期运行与等价对照记录](docs/validation.md)。
