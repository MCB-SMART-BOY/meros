# evidence-index 验证与测量

从[使用指南](../README.md)开始扫描，或[在临时目录重现一次中断](recovery.md)。要复核索引与从头导入是否一致，在完整的 Meros 源码根目录运行以下命令。

```sh
cargo +stable xtask run fmt-consumer lint-consumer evidence-index evidence-reference
cargo +stable xtask docs
```

| 要复核的行为 | 对照方法 |
| --- | --- |
| 改名、删除和恢复后，反查结果是否正确 | [集成测试](../tests/evidence.rs)复制规范页面，每次编辑后重载索引，并和从头导入的文档、关系、断链及反向引用比较 |
| 扫描和增量更新是否符合预期 | [普通 Rust 模型](../examples/plain_equivalence.rs)独立解析文档并计算路径对，比较首次导入、混合增删改和无变化三轮结果。检查数随输入变化 |
| 主文件或输出流损坏时，调用方能知道什么 | [诊断检查](#diagnostic-checks)核对退出码、两条输出流和实际保存的文件 |
| 修改一条链接花在哪里 | [分段测量](#full-update-stages)分别计时扫描、恢复、事务和落盘。[接口分析](../../../docs/engineering/api-friction.md)解释库与工具的分工 |

下文保留各次实验的输入、构建条件和结果。历史版本的文件格式、依赖、行数和耗时只适用于标明的那次测量。

## Direct backlink changes

**2026-12-19。** 基线为 `58eebfb` 上迁移前的工作区，已按目标差集保留关系 ID。现实现使用 `BinaryRelation::diff`，把路径核对改为有序归并，去掉扫描结果的临时路径树，并从恢复校验取得一个关系计数。没有新增索引文件或持久化变更历史。对照同时包含这些变化，无法把全部收益归给差分算法。

对 `docs/` 和 `specs/` 的固定副本运行 `scale_probe --stages --cycles 20`，指定 `--work-dir` 为 Btrfs 上的全新目录。63 篇文档、383 条关系。Linux aarch64，Rust 1.100.1 stable，release，CPU 18。两版交替先后跑五轮，取各进程均值的中位数。

| 每轮编辑 | 规划、事务和目录合计，µs | 完整更新，ms |
| --- | ---: | ---: |
| 只改正文 | 21.99 → 15.07 | 20.48 → 21.26 |
| 无变化 | 16.28 → 10.66 | 2.34 → 2.36 |
| 交替增删一条自引用 | 26.81 → 20.71 | 21.44 → 21.63 |

关系核对移入事务后，单看 `plan` 会高估收益。新版 `plan` 包含路径核对与回执构造，`transaction` 包含差分。单边变化的恢复校验从 60.58 增至 69.58 µs，新增校验会拒绝拥有相同端点、来源却不属于索引的关系。完整更新的范围为 18.75–22.21 与 19.17–22.02 ms。当前写入同步、目录同步、扫描分别为 9.52、7.63、3.17 ms。没有观察到端到端加速。

常驻调用 `apply_scan` 仍然核对全部文档。移除目标需要读取它参与的关系，补齐新目标还需扫描全部文档的引用路径。链接编辑只比较有变化来源的出边。重复引用同一路径、替换来源、撤销最后一个来源、订阅落后和重启的判断见[回执测试](../tests/evidence.rs)。需要完整来源列表时保留按目标反查，避免为少量点查长期维护第二份边集合。

## Full update stages

**2026-12-17，单篇正文变化。** 真实文档在 Btrfs 上每次完整更新从 **48.78 ms 降到 21.14 ms**。原先写入、备份、发布和同步占 42.15 ms，事务只占 0.0042 ms。改动重点是应用快照和重复分配。现在文件和目录同步仍占大头。无变化时不落盘，主要花在扫描和恢复上。

| 文件系统与输入 | 正文修改，ms | 无变化，ms | 增删一条链接，ms |
| --- | ---: | ---: | ---: |
| Btrfs，仓库 61 篇 | 48.78 → 21.14 | 3.52 → 2.39 | 49.09 → 21.21 |
| Btrfs，合成 3,000 篇 | 86.44 → 37.48 | 18.86 → 12.25 | 84.23 → 39.65 |
| tmpfs，仓库 61 篇 | 2.96 → 2.46 | 2.76 → 2.30 | 2.88 → 2.42 |
| tmpfs，合成 3,000 篇 | 25.09 → 15.38 | 21.27 → 12.76 | 26.11 → 15.16 |

对照组是下节[关系查询和更新优化](#relation-queries-and-incremental-updates)完成后的工作区副本，已用本地 facade、借用迭代器和关系差集写入。只补计时与同一份探针。两版在 Linux aarch64、stable Rust 1.100.1、release、默认 CPU 调度下交替先后跑四轮。固定仓库语料为本次文档编辑前的 `docs/` 和 `specs/`，共 966,350 字节、378 条关系。合成语料是每篇恰好指向下一篇的环。每轮先复制或生成文档、扫描和首次导入，依次执行三组热缓存更新。每组 30 次，tmpfs 仓库组为 100 次。取四轮各自均值的中位数。Btrfs 仓库正文组各轮范围为 48.50–48.88 → 20.13–21.80 ms。3,000 篇 tmpfs 正文组为 16.01–29.57 → 11.94–21.71 ms。单机结果随负载与文件系统变化。

`scale_probe --stages` 轮流追加正文注释，重放无变化更新，再交替增删一条自引用。每次校验代数、修订号、变化路径、状态分布、断链和关系增删，最后恢复并与扫描结果核对。`avg_ms` 下的 `body`、`noop`、`link` 分别报告完整调用 `wall` 和实际执行的阶段。计时包含释放索引，排除进程启动、准备输入、改文件、检查返回值和打印。普通更新走同一个实现，关闭计时。

### 正文修改的阶段耗时

单位为 ms，左为对照，右为优化后。每列独立取中位数，分项之和会有舍入与采样差异。横线表示该阶段未单列或不存在。

| 阶段 | Btrfs 仓库 | Btrfs 3,000 | tmpfs 仓库 | tmpfs 3,000 |
| --- | ---: | ---: | ---: | ---: |
| `walk` | 0.705 → 0.635 | 1.546 → 1.298 | 0.068 → 0.063 | 1.540 → 0.995 |
| `scan` | 4.517 → 4.014 | 14.280 → 10.185 | 2.271 → 1.958 | 10.405 → 7.630 |
| `read_work` | 0.818 → 0.566 | 11.974 → 8.809 | 0.159 → 0.133 | 9.011 → 6.310 |
| `digest_work` | 1.242 → 1.319 | 0.514 → 0.359 | 0.760 → 0.749 | 0.317 → 0.323 |
| `parse_work` | 2.468 → 2.109 | 1.745 → 1.012 | 1.352 → 1.072 | 1.042 → 0.983 |
| `state_read` | 0.029 → 0.012 | 0.158 → 0.104 | 0.008 → 0.004 | 0.274 → 0.125 |
| `checksum_read` | — → 0.049 | — → 0.564 | — → 0.041 | — → 0.557 |
| `metadata_decode` | 0.099 → 0.001 | 3.649 → 0.002 | 0.067 → 0.000 | 2.764 → 0.002 |
| `csr_recover` | 0.356 → 0.258 | 4.030 → 2.346 | 0.218 → 0.168 | 2.946 → 2.132 |
| `reindex` | — → 0.011 | — → 0.413 | — → 0.007 | — → 0.390 |
| `validate` | 0.113 → 0.080 | 1.735 → 0.629 | 0.074 → 0.055 | 1.341 → 0.632 |
| `plan` | 0.066 → 0.027 | 1.540 → 0.708 | 0.035 → 0.017 | 1.126 → 0.701 |
| `transaction` | 0.0042 → 0.0028 | 0.0049 → 0.0040 | 0.0009 → 0.0007 | 0.0048 → 0.0030 |
| `directory` | 0.0011 → 0.0004 | 0.0183 → 0.0005 | 0.0004 → 0.0002 | 0.0140 → 0.0007 |
| `csr_export` | 0.105 → 0.048 | 1.168 → 0.565 | 0.063 → 0.034 | 0.925 → 0.472 |
| `metadata_encode` | 0.026 → 0.002 | 0.996 → 0.021 | 0.017 → 0.001 | 0.701 → 0.020 |
| `checksum_write` | — → 0.048 | — → 0.578 | — → 0.042 | — → 0.582 |
| `write` | — → 0.075 | — → 0.155 | — → 0.014 | — → 0.263 |
| `write_sync` | 16.702 → 8.108 | 21.776 → 10.833 | 0.017 → 0.001 | 0.432 → 0.002 |
| `backup` | 18.061 → 0.256 | 24.026 → 0.287 | 0.037 → 0.009 | 0.894 → 0.081 |
| `publish` | 0.337 → 0.100 | 0.425 → 0.054 | 0.009 → 0.002 | 0.096 → 0.002 |
| `publish_sync` | 6.976 → 7.044 | 7.167 → 7.077 | 0.001 → 0.001 | 0.003 → 0.002 |
| `io` | 42.154 → 15.605 | 53.399 → 18.400 | 0.064 → 0.026 | 1.426 → 0.351 |
| `cleanup` | 0.016 → 0.013 | 0.297 → 0.179 | 0.010 → 0.009 | 0.200 → 0.174 |
| `drop_index` | 0.598 → 0.264 | 4.125 → 1.668 | 0.064 → 0.032 | 1.418 → 0.580 |
| `wall` | 48.777 → 21.141 | 86.442 → 37.475 | 2.961 → 2.460 | 25.085 → 15.378 |

- `walk` 包含根路径解析、目录遍历与排序。`scan` 是读取、摘要和解析三项 `*_work` 的合计，计入 `wall` 一次。两版都按路径顺序读取所有文件。即使大小和修改时间都没变，仍读正文。新版减少路径复制，直接查找链接标记。
- `csr_recover` 包含注册、解码、校验和重建存储。`reindex` 从文档对象恢复路径目录，取代在文本中重复存储目录。`validate` 校验应用约束。`plan` 处理扫描差异和报告。无新增目标时，链接列表未变的来源跳过逐链接解析。`transaction` 包含提交，`directory` 更新目录和墓碑。`cleanup` 计入阶段间释放临时数据的时间，`drop_index` 包含返回前剩余的释放工作。
- `io` 是此表按轮汇总的落盘时间，覆盖 `write` 至 `publish_sync` 五项。旧版 `write_sync` 包含两个临时文件的写入和同步，`backup` 还需读回、复制并同步两个文件。新版分列写入与同步，把已验证主文件重命名为备份。仓库组落盘占比从约 86% 降到 74%。两个版本都同步文件和目录。详见[状态格式与重建](../README.md#rebuilding-after-the-state-format-change)。
- **编解码。** Meros 复用已声明的类型键、Schema 键和角色名，减少恢复时的分配与导出时的复制。另用同一份 3,000 篇 CSR 在 CPU 7 上隔离比较这组改动前后，启动并回收一个线程后预热 10 次，每轮测 100 次，交替四轮。解码、重建、释放、导出的中位数分别为 2.10 → 1.71、1.07 → 0.71、1.44 → 0.90、1.41 → 0.64 ms。每轮核对导出字节。该实验排除了扫描、文件读写和应用校验。

### 关闭计时后的复核与代价

在 Btrfs 上用普通 `scale_probe` 另跑四轮，每轮 30 次正文修改。仓库组从 **52.32 降到 23.59 ms**，合成 3,000 篇从 **85.20 降到 35.08 ms**。两版交替运行。与分段实验的运行时段不同，不能用两次结果之差估算探针开销。

普通 `scale_probe` 在 tmpfs 上每轮执行 100 次正文修改，同样交替四轮。进程峰值取 Linux `VmHWM`，覆盖准备、导入、更新、恢复和查询。文件大小包含主文件和备份。这两项均在内存查询与更新专项测试前采样。

| 输入 | 每次完整更新，ms | 状态字节 | 峰值，KiB |
| --- | ---: | ---: | ---: |
| 仓库 61 篇 | 2.780 → 2.417 | 120,532 → 107,582 | 4,592 → 4,668 |
| 合成 61 篇 | 0.462 → 0.227 | 41,114 → 30,266 | 2,464 → 2,644 |
| 合成 500 篇 | 2.629 → 1.972 | 333,774 → 244,860 | 4,600 → 4,898 |
| 合成 3,000 篇 | 18.713 → 14.342 | 2,009,276 → 1,471,360 | 12,394 → 10,802 |

峰值内存随输入和运行轮次波动。仓库组两版峰值范围重叠，3,000 篇组的中位数下降。tmpfs 上首次导入没有普遍加速，例如仓库组从 2.88 到 3.55 ms，500 篇组从 3.21 到 4.09 ms，每轮只有一个首次导入样本。

**为什么保留串行扫描。** 初步实验将 CPU 限在 5–9 时，四线程版本在 Btrfs 仓库正文组达到 18.85 ms。恢复默认调度后，仓库无变化更新从旧版 3.56 ms 变成四线程 5.05 ms。随后固定其余实现，单独对照扫描策略。tmpfs 仓库正文组三轮各 60 次，串行 2.42 ms、四线程 4.22 ms，进程峰值中位数分别为 2,980 和 9,248 KiB。Btrfs 合成 3,000 篇组四轮各 18 次，四线程将扫描从 13.71 缩短到 8.08 ms，完整更新却只从 42.79 变到 42.65 ms。最终移除并行调度和文件大小抽样，以上主表均使用串行版。

若实际工作流频繁连续写入，优先验证单一持有者复用已恢复索引时的延迟、内存和失败恢复。此处保留逐次恢复、完整读取和同步保存的 CLI 语义。

新旧 CLI 还对同一路径做了六轮对照，包含首次导入、两次无变化、删除与新增、引用缺失目标、目标恢复和改名。逐轮比较更新 JSON、带漂移检查的反向链接查询 JSON 和内嵌 CSR 字节，全部相同。旧状态目录被新版显式拒绝。备份回退与失败注入不覆盖真实断电。

### 复跑

从仓库根目录运行。默认临时目录可能在 tmpfs。测磁盘时选该文件系统上不存在的目录，父目录须存在。指定 `--work-dir` 的副本会保留，每轮换一个路径。去掉 `--stages` 可复核普通更新与内存峰值。

```sh
cargo build --locked --release --manifest-path tools/evidence-index/Cargo.toml --example scale_probe
probe="${CARGO_TARGET_DIR:-tools/evidence-index/target}/release/examples/scale_probe"
"$probe" --stages --root . --cycles 30 --work-dir "${CARGO_TARGET_DIR:-tools/evidence-index/target}/disk-run-1"
"$probe" --stages --synthetic 3000 --cycles 30
"$probe" --root . --cycles 100
```

## Relation queries and incremental updates

本节及后续迁移记录保留双文件快照阶段的数据。当前行为见[直接引用更新](#direct-backlink-changes)，单文件快照首次落地时的耗时见[完整更新阶段](#full-update-stages)。

2026-12-17 在同一台机器上用 stable Rust 1.100.1 和 release 构建对照。旧版取自[完成 facade 迁移](#facade-migration-record)后的工作区副本，已经依赖本地 `meros`。新版包含借用迭代器、按角色反查、按关系差集写入和恢复校验的调整。下表衡量整组变更。

| 操作 | 500 篇，旧版 → 新版 | 3,000 篇，旧版 → 新版 |
| --- | ---: | ---: |
| 内存反向链接查询，单目标 | 70.97 → 0.34 µs | 571.30 → 0.66 µs |
| 已有完整扫描结果时的 `apply_scan` | 0.683 → 0.145 ms | 5.406 → 1.123 ms |
| 完整 `update_state_dir`，单篇正文变化 | 3.46 → 2.67 ms | 26.28 → 19.59 ms |
| 完整 `update_state_dir`，无变化 | 2.71 → 2.25 ms | 21.04 → 16.59 ms |
| 单独恢复并校验 | 1.15 → 0.91 ms | 7.51 → 5.81 ms |
| 已恢复索引上的 `query(Some(path))` | 0.239 → 0.057 ms | 1.648 → 0.403 ms |

每份合成文档只指向下一篇，最后一篇指回第一篇。两种规模各跑六轮，前三轮先运行旧版，后三轮先运行新版。表中取六轮中位数。完整更新使用 `scale_probe --synthetic N --cycles 100`，每轮取 100 次更新的平均值。无变化、恢复、完整报告每轮各测一次。临时目录位于 tmpfs，3,000 篇完整更新的各轮均值范围为旧版 23.08–38.91 ms、新版 17.62–27.67 ms。磁盘、缓存和文档链接分布都会影响结果。

前两行使用单独的内存计时程序。每轮从同一份快照恢复，按 `(i * 37) % N` 选目标，计时 500 次 `backlinks` 并核对每次只返回一个来源。随后依次给 60 篇文档的正文追加注释，更新扫描结果中的摘要、字节数和行数，只计时 `apply_scan`，排除扫描与输入复制。旧版每轮删掉再插入 60 条关系，新版两项均为零。单点查询的耗时取决于目标对象的参与记录和返回量。完整报告、扫描、恢复校验和快照写回仍有全量工作。

这两项测量已加入 `scale_probe`，分别输出 `backlinks_avg_us` 和 `apply_scan_avg_ms`。它在完整更新和内存采样结束后复用恢复的索引，最多再做 60 次内存更新。结果中的代数和状态字节数对应磁盘快照，内存计时阶段不写盘。

在仓库的 61 份真实文档、378 条关系上，`plain_equivalence` 的 472 项检查全部通过，包含首次导入、混合增删改、无变化三个阶段各自的关系增删计数。100 次纯正文修改后达到第 101 代，断链为零。新旧 CLI 首次导入生成完全相同的元数据和 CSR，互相读取对方的快照。仅给 `docs/roadmap.md` 增加一行注释，旧版报告删除和新增各 21 条，新版为 0 和 0。查询输出一致，更新后的关系 ID 分配有意不同。

另用临时测试程序按固定种子 `0xc0ffee17` 生成 200 批混合文件变化，逐批与独立集合差集核对。4,243 次未变关系的 ID、200 次无变化重放、20 次保存恢复和 25 次中断回滚均符合预期。另一次 CLI 检查让 1,000 个来源引用同一个缺失目标，新增、删除、重建目标后分别得到 1,000、0、1,000 条反向链接，所有源文件均未修改。

从仓库根目录可以重跑以下检查。

```sh
cargo test --locked --manifest-path tools/evidence-index/Cargo.toml
cargo run --locked --release --manifest-path tools/evidence-index/Cargo.toml --example plain_equivalence -- --root .
cargo run --locked --release --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --synthetic 3000 --cycles 100
```

## Earlier long-running and incremental evidence

`examples/scale_probe.rs` is a release-runnable probe for repeated incremental updates and process
memory. In real mode it copies `docs/` + `specs/` Markdown from `--root` into a temporary repo
(no source repo files are modified); `--synthetic N` generates a linked N-document Markdown tree.
Each cycle edits a document body and checks the mode, generation, updated path and lack of
relation changes. The probe then measures a no-op update, recovery, a full summary and
in-memory backlinks and updates. RSS and VmHWM come from `/proc/self/status`. The default is 100 cycles.

Earlier release runs on 2026-12-17 (HEAD `ed4ba84` plus the working-tree changes at that time).

| Probe | Documents | Cycles | Initial update | Incremental avg (min–max) | No-op | Recover | Query | State bytes | RSS / HWM |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Real repo copy | 53 | 100 | 4.899 ms | 2.995 ms (2.883–5.680) | 2.616 ms | 0.380 ms | 0.087 ms | 103,512 | 5,228 / 5,228 KiB |
| Synthetic | 500 | 100 | 2.830 ms | 3.362 ms (3.314–4.021) | 2.674 ms | 1.152 ms | 0.242 ms | 333,774 | 6,200 / 6,200 KiB |

Real copy ended at generation 101, 53 documents, 316 relations, 0 broken links; synthetic ended at
generation 101, 500 documents, 500 relations, 0 broken links. Timing is warm-cache single run of
the release example; every cycle wrote an atomic state pair (including `.bak` creation).

## Facade migration record

On 2026-12-17, `evidence-index` switched from published Core to the facade in this checkout.
The comparison uses commit `8b45793` as the pre-migration baseline.

| Area | Before | At the migration step |
| --- | --- | --- |
| Direct dependency | `meros-core = "0.3.0"` | `meros = { path = "../../crates/meros" }` |
| Lockfile including the adapter | 17 packages, 16 from crates.io | 18 local packages, one direct dependency |
| `register_adapter` | 19 lines of type and role declarations | 9 lines with `SchemaBuilder::exactly_one` |
| Link reads | Separate role decoding for queries and updates | One traversal with `Query::relations_of` and `Query::bindings_of` |
| `documents` | 22 lines including error handling | 23 lines with `Query::get` and lazy `ResultContext`, retaining the path, object ID and `corrupt_state` code |

The four files under `src/` went from 2,198 to 2,164 lines, including comments and unit tests.
This includes the adapter's removal of duplicate link handling. The transaction still reconciles
all document and link changes together. That migration kept the payload key, CSR v1 codec and then-current metadata format.

The original CLI and the migrated CLI indexed the same temporary copy of the repository's
`docs/` and `specs/`. The new CLI recovered the original state, reported a no-op at generation 1
and revision 3, and returned the same backlinks for `docs/roadmap.md`. Adding one document and
editing the roadmap advanced the index to generation 2 and revision 4. The two builds produced
byte-identical `metadata.txt` and `store.csr` after both the initial import and incremental update.

The release examples below exercise the current checkout. Their input counts vary with the repository.

```sh
cargo run --locked --release --manifest-path tools/evidence-index/Cargo.toml --example plain_equivalence -- --root .
cargo run --locked --release --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --root . --cycles 100
```

The migration run covered 61 documents and 376 relations. All 466 plain Rust comparisons passed,
including an add, edit, removal and no-op. The 100-cycle probe ended at generation 101 with zero
broken links. These figures apply to the migration checkout.

## Plain Rust equivalent comparison

`examples/plain_equivalence.rs` is a compact, single-file independent plain `std`-only Markdown
index: recursive `docs/`+`specs/` scan, title/status parsing, inline link extraction/resolution,
FNV-1a digest, update/remove reconciliation, relation pairs, broken links, backlinks and status
counts. It does **not** call adapter model helpers; it only uses `evidence-index`'s public
scan/update/recover/query API as the comparison side. It copies the supplied repo's Markdown into a
temporary repo, compares initial scan documents, fresh update report, recovered payloads, relation
pair set, broken-link list, all backlinks and status counts, then performs a modify + add + remove
incremental cycle plus a no-op cycle and repeats the comparisons. Any mismatch fails non-zero.

Earlier two-file release run against this repository on 2026-12-17 (53 documents).

```json
{"outcome":"plain_equivalence","checks_passed":410,"checks_failed":0,"plain_loc":773,"adapter_src_loc":2198,"adapter_tests_loc":717,"documents":53,"initial_relations":316,"incremental":{"added":1,"updated":1,"removed":1},"final_documents":53,"status_kinds":38}
```

Actual raw line counts at that run: plain equivalent example **773 LOC** (includes the comparison
harness and fixture setup in the same file), adapter `src/` **2,198 LOC** (`lib.rs` 59, `model.rs`
587 incl. unit tests, `state.rs` 1,256, `main.rs` 296), integration tests **717 LOC**. All 410
equivalence checks passed (0 failed), covering 53 documents, initial relations and incremental
added/updated/removed mutation, broken links, backlinks and status counts. The example does not add
a crate or heavy default tests.

## Diagnostic checks

[集成测试](../tests/evidence.rs)直接匹配 Rust 错误变体，并将标准错误解析为 JSON。不存在、有效和截断的三份状态上，非法查询路径都应先返回参数错误。合法路径才会进入恢复。无效 UTF-8 输入应保留原有代次。

在 Unix 上，测试还会关闭接收端，使输出失败。更新可能已经发布新代次，核验以读回的文件为准。若先从备份回退，再更新成功而输出失败，主诊断保留新代次，嵌套告警保留备份代次。详见[调用方的处置步骤](../README.md#diagnostics-and-error-locations)。

[状态测试](../src/state.rs)在替换主文件前后分别注入中断，检查恢复结果、第一次失败和清理状态。它们没有模拟真实掉电。

## Earlier verification

```sh
cargo fmt --manifest-path tools/evidence-index/Cargo.toml -- --check
cargo clippy --locked --manifest-path tools/evidence-index/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path tools/evidence-index/Cargo.toml
cargo tree --locked --manifest-path tools/evidence-index/Cargo.toml
```

Format and clippy (`-D warnings`) passed. **32 tests passed** (11 unit and 21 integration, 0 failed).
Coverage includes retained relation IDs, link deltas, restored targets, self-links, sorted backlinks,
all eight interruption points of a mixed update, scan metadata/link rules, initial import counts and `Observed`
provenance, transactional incremental modify/add/remove with payload identity preservation and
tombstones, injected-failure rollback, CSR recover in-process and new subprocess CLI roundtrip,
drift detection, checksums and semantic rejection of damaged snapshots, source path/offset and
payload `link[0]` context, backup rotation failure, repeated fallback, stale saves, legacy files,
same-size edits with restored modification time, identical profiled and ordinary snapshots,
root-derived stable StoreId, and static dependency-boundary checks. `cargo tree --locked`
resolves the current checkout's `meros` facade and its local Meros crates. The separate
`projection-prototype` consumer retains the crates.io `meros-core = "0.3.0"` compatibility check.

## Earlier real repository run metrics

Release binary run against the Meros checkout on **2026-12-17** (HEAD `ed4ba84`
plus working-tree changes), using a temporary state directory. The run saw 53 documents, 316 in-scope links, 316 resolved, **0 broken links** (all
links across `docs/` and `specs/` resolve).

| Operation | Mode / result | Wall time | Max RSS |
| --- | --- | ---: | ---: |
| `scan --root .` | 53 documents, 316 in-scope links, 316 resolved, 0 broken links | 6.657 ms | 15,512 KiB |
| `update --state ... --root .` | fresh import: generation 1, 53 docs, 316 relations, 0 broken links, revision 3 | 8.973 ms | 15,512 KiB |
| `update` (immediate repeat) | noop, generation 1 unchanged, revision 3 | 9.941 ms | 15,512 KiB |
| `recover --state ...` (new process) | generation 1, 53 docs, 316 relations, revision 3, 0 broken links | 5.157 ms | 15,512 KiB |
| `query --state ... --root . --backlinks docs/philosophy.md` | clean drift, 14 backlinks | 6.422 ms | 15,512 KiB |

Timings/RSS are single warm-cache runs measured with `os.wait4` rusage; `status_counts` has 38
distinct status values across the 53 docs in the plain-comparison snapshot.

Source size: **2,198 LOC in `src/`** (`lib.rs` 59, `model.rs` 587 incl. unit tests, `state.rs`
1,256, `main.rs` 296) plus 717 LOC integration tests, 292 LOC `examples/scale_probe.rs`, and 773
LOC `examples/plain_equivalence.rs`. All domain logic (scanning, payload, schema, links, status,
directory, metadata, save/backup, queries, drift) lives in this adapter; it adds no Core
abstraction and does not depend on any mcbtodo/projection code.

## Meros solved vs L2 remains

| Concern | What Meros Core solved | What remains adapter/L2 |
| --- | --- | --- |
| Typed identity and lifecycle | Stable `ObjectId`/`StoreId`, typed payload objects, update-in-place, delete, `BoundStore` binding | Adapter owns canonical-root StoreId derivation, external path→ObjectId directory, tombstones and document schema |
| Transactions and consistency | One atomic multi-object transaction with rollback, snapshot reads, revision tracking, referential integrity | Adapter computes diff/relation reconciliation and keeps broken links in payload because relations cannot dangle |
| Persistence | Versioned `CodecRegistry` contract, `BoundStore::export` / `recover`, CSR v1 bytes | Adapter owns the document codec, single-file v2 snapshot, path directory reconstruction, checksum and backup rotation |
| Relations and queries | Borrowed relation reads, role participation index, exact binding pairs in the facade | Link uniqueness, missing targets, path ordering and conversion between paths and object IDs |
| Change detection | Explicit payload updates with provenance and revisions | Adapter owns FNV-1a digest, Markdown scan/diff, generation/tombstone policy and no-op detection |
| Diagnostics and operations | Stable Meros error results and recovery failures | Adapter adds source path, byte offset and payload or relation context, prints CLI JSON and chooses the recovery policy |
| Deployment | `!Sync` store with safe single-owner or externally synchronized use | No daemon, WAL, multi-process lock, incremental backup manifest or parallel shared-reader model; single writer is a deployment requirement |

## API friction notes

- **Codec and packaging.** The document codec and snapshot wrapper share length-prefixed
  string handling. The adapter owns the generation, root, tombstones, checksum and file
  operations. The CSR codec can share repeated schema and role names across relations.
  The CSR and payload versions stay at v1.
- **Error context.** The adapter adds source paths, snapshot byte offsets, payload link
  indices and relation pairs to local typed errors. The CLI exposes only selected fields.
- **External identity:** Meros objects have internal ids; mapping repository-relative paths (and
  canonical root hashes) to `ObjectId`/`StoreId`, preserving ids across updates and handling
  removals/tombstones is adapter-owned.
- **No `Sync`:** `BoundStore` is `!Sync`, so parallel readers cannot share one recovered index
  directly. Deployment must use a single owner thread or an external `Mutex`; every CLI command
  recovers its own in-memory store.
- **Dangling targets:** Meros referential integrity forbids relations to missing objects, so
  broken links cannot be modeled as relation edges; they live in the document payload list and are
  recomputed against the external directory at query time.
- The checkout facade provides registration, query and error helpers and re-exports
  `BoundStore`, `CodecRegistry` and transactions. The consumer uses no private Core interfaces.
