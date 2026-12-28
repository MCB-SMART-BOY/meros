# 为什么要保留失效的目标路径？

在[改名示例](../README.md#handoff)里，B 改名为 C，A 的正文没有动。下一次更新必须同时记住两件事。A 不再指向一篇存在的 B，但打开 A 还能读到指向 B 的链接。前者决定反查名单，后者决定谁需要修文档。

## 原文中的目标和索引中的关系

[扫描器](../src/model.rs)按来源页保存一份排序、去重的目标路径列表，连不存在的目标也保留。每篇文档是一个有编号的对象。`EvidenceDocument` 注册名为 `evidence.document/v1`，还保存路径、标题、状态、字节数、行数和内容指纹。标题取第一个有效的井号标题，缺失时用不带扩展名的文件名。没有从 `Status:` 或 `状态：` 行读到状态时记作 `unspecified`。

只有两篇文档都存在，才为这对路径建立 `evidence.links_to` 关系。[Links::register_roles](../../../crates/meros/src/links.rs) 要求 `source` 和 `target` 各指向一份文档。Meros 给关系本身分配编号。工具在采集时已将重复引用合并，这个编号只能标识路径对，无法再区分原文中第一处和第二处引用。

| 编辑 | A 保存的目标路径 | 有效关系 | 还需修正 |
| --- | --- | --- | --- |
| A 两次引用 B | B | A → B | 无 |
| B 改名为 C，A 未编辑 | B | 无 | A → B |
| 只修正第一处链接 | B、C | A → C | A → B |
| 两处都修正 | C | A → C | 无 |

只修正第一处时，新目标的反查已经能找到 A。只有再检查断链，才能发现 A 仍然写着一次旧路径。若后来有人恢复 B，索引也能在 A 未变的情况下补回 A → B。

## 一次更新怎样保留未变的链接

1. 每次都完整读取文件，按路径排序。即使大小和修改时间相同，也会比较文档记录和 `fnv1a64` 内容指纹。指纹用于发现变化，不能认证来源。
2. [`apply_scan`](../src/state.rs) 需要完整扫描结果。未出现的路径视为删除。程序逐项核对新旧路径，拟定新增、修改和删除的文档。
3. 在同一笔事务里先处理删除。对已存在且链接有变的文档，用 `BinaryRelation::diff` 比较仍存在的目标，保留未变关系的编号。若有新增目标，再检查所有来源对它的引用。这些记录标为 `Observed`，表示从文件中观察到。
4. 提交成功后才更新路径目录、计数和删除记录。`apply_scan` 修改内存，命令行的 `update` 还会保存快照。只改正文也能推进代次，关系增删数可以都是 0。

`backlinks(path)` 从路径找到目标编号，用 `Links::sources` 查入边，再把来源编号转成路径并排序。`links()` 会收集全部关系对。命令行 `query` 还要先恢复索引、统计状态和断链，加 `--root` 会额外重读文件。测量单次内存反查时要[单独计时](validation.md#full-update-stages)。

## 常驻 Rust 程序如何跟踪来源变化

A 撤回对 B 的引用，同一批里 D 开始引用 B。来源数没变，来源名单变了。按调用方需要选择提交后的数据。

| 要维护什么 | 使用哪份数据 |
| --- | --- |
| 来源名单 | 按 `UpdateReport.links.added` 和 `links.removed` 处理关系、来源和目标编号，或重查 `backlinks(path)`。Rust 的 `relations_added()`、`relations_removed()` 和 CLI 字段只给出数量 |
| 每个目标的来源数 | `backlink_deltas()` 只返回非零净变化。将 `after(before)` 用于同一基线，`Some(0)` 表示最后一个来源已消失，`None` 要求重新计算 |
| 是否漏掉更新 | 用 `meros::ChangeWindow` 按 `base_generation`、`generation` 发布回执。跳过失败和 `noop`。窗口过期或恢复快照后，从当前索引重建并为后续回执分配新的流标识 |

调用方决定窗口容量，状态文件不保存历史回执。见[多来源、净变化抵消、失败回滚和重启测试](../tests/evidence.rs)。

<a id="snapshot"></a>

## 状态文件怎样替换

同一目录一次只交给一个写入方。工具没有跨进程锁。默认 `BoundStore` 为 `!Sync`，进程内也需串行访问。索引用规范化的根路径生成 `StoreId`，项目移动后要[另建索引](recovery.md#rebuild)。

[主文件](../src/state.rs) `index.bin` 以 `EVINDEX2` 开头，包含代次、规范化根路径、删除记录、完整的 Meros 存储快照（CSR v1）和校验和。恢复时从文档对象重建路径目录，并检查路径唯一性、目标、关系对和删除记录范围。

有变化时，程序先写入并同步临时文件，把有效旧主文件改名为 `index.bin.bak`，再替换主文件并同步目录。此流程依赖文件系统支持重命名替换和目录同步。两次重命名之间如果中断，主文件可能缺失。程序在主文件缺失或内容无效时尝试备份，回退后下一次有变化的写入会保留有效备份。

[错误类型](../src/error.rs)保留本地上下文。通过 `std::error::Error::source` 可取得底层 I/O、存储、关系、编解码或图错误。`EvidenceIndex::backup_warning()`、`UpdateReport::backup` 和 `QueryReport::backup` 标明回退。只有获准查看输入的本地调用方才应读取底层详情。对外可参照 [CLI 的诊断字段](cli.md#diagnostics)。

## 交给另一个程序时保留什么

已知要反查的目标时，只需交出 `query` 的结果。接收者需要另选目标时，用 [`export` 的局部路径图](cli.md#wire)。[验证工具](../../meros-audit/README.md)中的 `meros-materials` 接受 `matched` 的索引，另记正文摘要。`meros-audit` 由 `link`、`broken` 找到修改规范前后直接引用该路径的 `docs/` 页面。只改正文时链接图可以完全不变，因此还要核对[测试所覆盖的输入版本](../../../docs/engineering/obligation-audit.md#versions)。

工具使用独立的 [Cargo 工作区](../Cargo.toml)和[锁文件](../Cargo.lock)，采用 Rust 2024，禁止不安全代码。[meros](../../../crates/meros/README.md) 负责存储和关系计算，[meros-proto](../../meros-proto/README.md) 负责有界 JSON 读写与局部图检查，`serde` 派生外层字段。参见[迁移记录](validation.md#facade-migration-record)和[交付实验](../../../docs/engineering/reference-handoff.md)。

[使用指南](../README.md) · [验证与测量](validation.md)
