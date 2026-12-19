# evidence-index

查出仓库里谁引用了某份文档、哪些相对链接已失效，以及索引和工作目录是否一致。工具只读取仓库下 `docs/` 和 `specs/` 中的 Markdown。索引单独保存，原文档保持不变。

## 从扫描到反查

在 **Meros 仓库根目录**用最新 stable Rust 依次执行以下命令。状态目录由 `mktemp` 新建，避免覆盖旧数据。

```sh
manifest=tools/evidence-index/Cargo.toml
state=$(mktemp -d)
cargo run --locked --quiet --manifest-path "$manifest" -- scan --root .
cargo run --locked --quiet --manifest-path "$manifest" -- update --root . --state "$state"
cargo run --locked --quiet --manifest-path "$manifest" -- recover --state "$state"
cargo run --locked --quiet --manifest-path "$manifest" -- query --state "$state" --root . --backlinks docs/README.md
cargo run --locked --quiet --manifest-path "$manifest" -- update --root . --state "$state"
```

| 命令 | 怎样看结果 |
| --- | --- |
| `scan` | 直接读文件。先看 `broken_link_count`，再按 `broken_links` 中的 `source` 与 `target` 查原文 |
| `update` | 空目录首次返回 `fresh`。文件有变化时返回 `incremental`，列出新增、更新、删除的路径和关系变更数 |
| `recover` | 从主文件或有效备份恢复。可在新进程重新读取已保存状态 |
| `query` | `--backlinks` 接受相对于仓库根目录的路径。加 `--root` 会扫描源文件并返回漂移报告，列出缺失、改动和新增路径 |
| 再次 `update` | 源文件不变时返回 `noop`，不重写状态文件 |

在 Arch Linux 上，AUR 软件包 `meros-evidence-index` 安装的命令名是 `evidence-index`。安装后可直接执行 `evidence-index --help`。例如 `evidence-index scan --root .` 等价于第一条扫描命令。要持续更新，选定一个专用状态目录并在后续调用中复用 `--state`。

## 哪些链接会被报告

只处理范围内的 Markdown 行内相对链接。工具按词法规范化路径，忽略外部 URL、纯锚点、图片、非 Markdown 目标、反斜杠路径以及越出根目录或扫描范围的目标。它检验文档是否存在，不验证标题锚点。因而 `broken_link_count` 为零只说明范围内的目标文件都存在。

每篇文档保存去重排序后的全部目标路径，包括尚不存在的目标。只有两端都存在时，才写入 `evidence.links_to` 关系。若链接目标缺失，反查该目标会得到空列表，断链报告仍会保留这条引用。

<a id="architecture"></a>
## 一次编辑会改动什么

假设 A 同时引用 B 和 C。把 C 改成 D 后，索引保留 A → B 的关系身份，删除 A → C，若 D 存在则新增 A → D。只改正文会保留全部关系 ID。稍后新建 D 时，即便 A 没有再次编辑，索引也会补上关系。

1. **扫描。** 每次完整读取和解析文档，按路径排序。即使大小和修改时间都没变，也会比较载荷和内容指纹。`fnv1a64` 用于检测变化，不能证明数据来源可信。
2. **核对。** `apply_scan` 要求完整扫描结果。按路径排序后与目录归并，同时验证变更载荷。文档增删、路径解析和断链修复由索引负责。关系总数从恢复校验得出，常驻时按增删维护。
3. **提交。** 文档和关系在同一笔事务内更新。先删除消失文档的关联边，后续操作可见前面的删除。仅链接列表变化的已有来源用 Meros 的 `BinaryRelation::diff` 比较仍存在的目标。新增文档时检查所有文档对它的引用。提交成功后再更新目录、计数和删除记录。写入标记为 `Observed`。
4. **反查。** 库方法 `backlinks(path)` 用 `Query::involving_role` 找目标，再用 `binding_pair` 提取来源并排序。`links()` 会收集全部关系对。命令行 `query` 还要恢复快照、统计状态和断链，加 `--root` 还会重读文件。测热点反查时请单独计时。

[数据模型](src/model.rs)用 `evidence.document/v1` 注册 `EvidenceDocument`。它保存路径、标题、状态、字节数、行数、指纹和引用目标。标题取首个 ATX 标题，缺失时用文件主名。状态从 `Status:` 或 `状态：` 行提取，缺失时为 `unspecified`。`SchemaBuilder` 将 `source` 和 `target` 都限定为一个文档。

### 在进程内跟踪反向引用

如果甲和乙都引用丙，甲撤回后丙仍有一个来源。甲撤回的同时丁接手，丙的来源数量保持不变，但来源列表必须更新。这里的支持只表示直接引用，重复提到同一路径只算一个来源，引用不能证明文档内容为真。

| 读取目标 | 成功提交后看 `UpdateReport` 的哪些内容 |
| --- | --- |
| 具体增删了哪些关系 | `links.added` 和 `links.removed` 保留每个关系 ID、来源 ID 和目标 ID。删除端点后也能识别它。Rust 的 `relations_added()` 和 `relations_removed()` 从这里计算，CLI 保留原有数字字段 |
| 每个目标还有几个来源 | `backlink_deltas()` 按目标返回非零净变化。将 `after(before)` 应用于同一基线的计数。结果为 `Some(0)` 时最后一个来源已消失，得到 `None` 时须重建。只查询当前列表可直接使用 `backlinks(path)` |
| 一个读者是否漏掉变化 | 常驻调用方可用 `meros::ChangeWindow` 按 `base_generation` 和 `generation` 发布回执。失败和 `noop` 跳过，正文修改即使无边变化也推进版本。窗口过期或恢复快照后从当前索引重建，并为恢复后的发布流分配新标识 |

参见[多来源、批内抵消、失败回滚和重启的可执行示例](tests/evidence.rs)。窗口由调用方选择容量，索引文件不写入历史回执。

<a id="deployment-model"></a>
## 文件发布和中断恢复

**一个状态目录同时交给一个写入方。** 没有跨进程锁。每次更新使用规范化仓库根路径派生的 `StoreId`，移动仓库后请重新建索引。默认 `BoundStore` 为 `!Sync`，进程内也需串行化访问。

[状态文件](src/state.rs) `index.bin` 以 `EVINDEX2` 开头，包含代次、规范化根路径、删除记录、完整的 CSR v1 流和校验和。恢复时从类型化文档重建目录，并核对路径唯一性、目标、关系对和删除记录范围。

- 有修改时，先写入并同步临时文件，把有效的旧主文件提升为 `index.bin.bak`，再替换主文件并同步目录。目录同步报错时新文件可能已经可见，应先恢复核对。
- 主文件缺失或无效时尝试备份，覆盖两次重命名之间的中断窗口。其他读取错误会停止操作。回退后若没有变化，`noop` 也不会重写主文件。下一次有变化时保留有效备份。
- 此流程依赖文件系统支持重命名替换和目录同步。索引只保存快照，没有逐笔事务日志。原始 Markdown 是重建依据。

<a id="rebuilding-after-the-state-format-change"></a>
## 从旧状态格式重建

旧版 `metadata.txt` 和 `store.csr` 及其备份不能作为 v2 状态加载。只有旧文件时会返回 `corrupt_state`，原文件保留。请保留旧目录，在前述命令中为 `update` 换一个空的状态目录，从源文档重新导入。

新导入会重置代次和修订历史，重新分配对象 ID，并丢弃旧删除记录。回退到早期快照后，快照之后分配过的 ID 也可能重新出现。两种情况下都要按路径重新解析身份。

<a id="diagnostics-and-error-locations"></a>
## 排查失败

数据命令成功时输出一行 JSON。执行失败时退出码为 1，JSON 中包含 `outcome=error`、`code` 和 `message`。参数错误退出码为 2，用法写到标准错误。

| 诊断码 | 先检查 |
| --- | --- |
| `state_missing` | 路径是否正确，是否已运行 `update` |
| `root_mismatch` | 当前仓库根路径是否与创建索引时相同 |
| `corrupt_state` | 主文件、备份和旧版文件。快照错误会尽量给出字节偏移 |
| `io_error` | 诊断所指的文件、目录或读取权限 |
| `meros_error` | 文档路径、对象 ID、链接下标或关系对。`ResultContext` 保留底层错误 |
| `injected_failure` | 测试注入的失败 |

<a id="dependency-boundary"></a>
## 开发依赖

此工具有独立的 [Cargo 工作区](Cargo.toml)和锁文件，edition 2024，禁止不安全代码。唯一直接依赖为当前仓库的 [meros](../../crates/meros/README.md)。对照[迁移记录](docs/validation.md#facade-migration-record)和使用独立发布版 `meros-core` 的 [Vault 投影原型](../projection-prototype/README.md)，可以比较两种接入方式。

<a id="commands"></a>
## 运行测试与测量

```sh
cargo test --locked --manifest-path tools/evidence-index/Cargo.toml
cargo run --locked --release --quiet --manifest-path tools/evidence-index/Cargo.toml --example plain_equivalence -- --root .
cargo run --locked --release --quiet --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --stages --root . --cycles 3
cargo run --locked --release --quiet --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --synthetic 500 --cycles 3
```

`incremental_avg_ms` 包含完整更新。`apply_scan_avg_ms` 只测内存核对，排除扫描、恢复和写盘。`backlinks_avg_us` 单独测一个目标的反查。

`--stages` 将正文修改、无变化和单条链接变化分开，每种重复 `--cycles` 次。`avg_ms.*.wall` 含索引释放，扫描的三类 `*_work` 相加得到 `scan`。该实验使用源文件的临时副本，要求至少一个文档可新增自链接。若要保留副本并选择文件系统，使用 `--work-dir` 指向已存在父目录下尚未创建的新目录。

<a id="validation-record"></a>
## 验证记录

参考[完整更新各阶段](docs/validation.md#full-update-stages)、[关系查询与增量更新](docs/validation.md#relation-queries-and-incremental-updates)以及[真实仓库、长期运行与等价对照记录](docs/validation.md)。
