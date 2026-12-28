# projection-prototype

**历史实验，仅用于复验投影 v1。** 同一份输入再应用一次，代次和修订号应该保持不变。先用仓库内的合成文件检验这一点，再看[状态与恢复](#状态格式与中断恢复)。

本工具将 **mcbtodo projection v1** 的只读导出转换成可查询的任务依赖图。可以复放连续导出，比较按需查询、热点缓存、完整物化和增量维护，在新进程恢复结果并核对 Vault 漂移。

原型的[独立锁文件](Cargo.lock)选择 crates.io 的 `meros-core 0.3.0`。运行 `cargo +stable xtask smoke projection-history` 可单独回归，常规检查不加载这个旧版本。新应用从 [meros 0.5.0](../../crates/meros/README.md) 或[进程内 Runtime](../../docs/engineering/runtime.md) 开始。

**适用范围**限定为投影 v1，包含 Task 和 WorkUnit。原型的漂移检查会拒绝独立的 `work-items/*.md` 命名空间。需要核对原生 WorkItem v2 或迁移 Vault 时，请使用 mcbtodo 自己的工具。原型只写入它的状态目录，权威数据仍在 Vault。

<a id="state-formats-and-commands"></a>
## 用仓库样例跑一次完整恢复

在 **Meros 仓库根目录**用最新 stable Rust 依次运行。这里已经有匹配的 Markdown 和导出快照，无需安装 mcbtodo。

```sh
manifest=tools/projection-prototype/Cargo.toml
fixtures=tools/projection-prototype/tests/fixtures
snapshot="$fixtures/complete-snapshot"
work=$(mktemp -d)
cargo run --locked --quiet --manifest-path "$manifest" -- check "$snapshot"
cargo run --locked --quiet --manifest-path "$manifest" -- import "$snapshot" "$snapshot"
cargo run --locked --quiet --manifest-path "$manifest" -- apply --state "$work/csr" --format csr "$snapshot"
cargo run --locked --quiet --manifest-path "$manifest" -- apply --state "$work/csr" --format csr "$snapshot"
cargo run --locked --quiet --manifest-path "$manifest" -- recover --state "$work/csr" --vault "$fixtures/projection-vault"
cargo run --locked --quiet --manifest-path "$manifest" -- export --from "$work/csr" --format json --to "$work/json"
cargo run --locked --quiet --manifest-path "$manifest" -- drift --state "$work/json" --vault "$fixtures/projection-vault"
```

- `check` 只校验快照。`import` 在内存中导入并复放同一份快照。
- 第一次 `apply` 建立状态，第二次复用同一目录。输入未变时，检查代次与修订号是否保持原值。也可在一次调用中按时间顺序传入多份同库导出，全部成功后才保存最终状态。
- `recover` 在新进程中读取状态和依赖图。`export` 把一个状态目录转换到另一个目录。最后的 `drift` 应返回 `"outcome":"clean"`。检测到源文件漂移时，`recover --vault` 与 `drift` 的退出码均为 1。

### 用 mcb 导出两次

若已安装提供 `projection export` 的 `mcb`，以下示例会在临时目录复制自带的 `projection-vault`，先导出一次，再修改并新增 WorkUnit，导出第二次，然后比较 JSON、CSR 两种恢复结果。最后它会改动副本中的项目文件，确认检测到漂移，再还原文件。

```sh
mcb projection export --help
MCBTODO_BIN="$(command -v mcb)" \
  cargo run --locked --quiet --manifest-path tools/projection-prototype/Cargo.toml --example l2_real_vault
```

检查最后的 `l2_real_vault_ok` 和 `drift_clean_after_restore`。这个[演练程序](examples/l2_real_vault.rs)依赖示例的项目路径和固定 UUID。`VAULT_SRC` 只适合与示例结构匹配的来源，`L2_WORKDIR` 应指向专用的空目录。要查看自己的导出，请单独使用 `mcb projection export --vault "$vault" --output "$work/snapshot"`，再把上节的 `snapshot` 变量指向该目录，并为这份 Vault 单独分配状态目录。

<a id="design-summary"></a>
## 从快照到可复用的图

### 校验导出的内容

只读取 `manifest.json` 和 `records.ndjson`。校验在更新当前状态之前完成。定位失败时，先按诊断中的文件路径和行号检查以下条件。

| 输入 | 限制 |
| --- | --- |
| 清单与源路径 | 契约版本、种类、`snapshot_id` 要匹配。源路径为规范化 POSIX 相对路径，按序且不重复 |
| 记录 | 外部 UUID 唯一，按 `(kind, id)` 字节序严格递增。重复 ID 诊断优先。引用必须存在且类型正确 |
| 时间 | 日期区间、时间块与周期提醒起点不得晚于结束点。RFC 3339 时间按实际时刻比较，允许端点相同 |
| 编码 | 紧凑规范 JSON，每行以 LF 结尾。顶层、引用与嵌套字段顺序固定。已知属性按约定顺序，未知可选属性按键排序。拒绝未知清单、记录、引用字段以及多余空白或 CRLF |

如果手工格式化后遇到 `invalid_record`，从 Vault 重新导出，避免通过改动摘要绕过校验。

### 处理身份和更新

适配器注册六类数据，使用 `project`、`parent_task`、`depends_on`、`template`、`target` 五类关系保存引用。载荷只包含领域值。外部目录将 `(vault_id, kind, business_uuid)` 映射到 Store 身份、对象 ID、代次、快照 ID 和记录摘要。

- 首次导入在临时 `BoundStore` 和目录中构造完整结果，成功才发布。全量重建会重新分配对象身份。
- `update_snapshot_dir` 通过 `record_digest` 跳过未变化记录。一笔事务更新载荷、增删实体和引用。保留的实体和关系保持身份。消失的业务键留下删除记录，重现后清除。校验或写入失败时保留原代次、修订号、目录和删除记录。
- `work_unit_graph()` 首次读取时按角色构建排序后的正反向依赖表并校验拓扑顺序，返回共享的 `Arc<WorkUnitGraph>`。已持有的视图保持可读。拓扑改变后，下次读取重建图。`transitive_dependencies()` 按需遍历。图和传递闭包行均不进入状态文件。
- `update_with_dependency_changes()` 只报告新增、删除或直接前置集合改变的工作单元 UUID。单纯改标题、更新元数据或复放同一快照会得到空的依赖变更集。

<a id="deployment-model-and-persistence-boundaries"></a>
## 状态格式与中断恢复

| 格式 | 当前文件 | 恢复方式 |
| --- | --- | --- |
| JSON | `consumer.json` | 校验清单、记录、引用、摘要与删除记录，重新构建 Store。保留业务身份，修订号重新计算 |
| CSR | `consumer.json` 和 `store.csr` | 通过注册的载荷编解码器与 `BoundStore::recover` 恢复快照并核对目录、关系、身份和预算，保留 Store 修订号 |

一个状态目录只应有一个写入方。默认 Store 为 `!Sync`。这里没有跨进程锁，也没有协调多个写入方的事务日志。

- **Concurrent read/write requirements**: truly concurrent readers/writers, or
  durable per-mutation history across processes, require a future `Sync` or
  durable backend (ChangeSet/WAL-style). They are outside this L2 prototype.

[文件发布代码](src/atomic.rs)提供 `write_atomic` 和 `write_atomic_with_backup` 等单文件操作。保存状态时先导出所有字节，再写入并同步 `.tmp` 文件，保留上一代有效文件为 `.bak`，替换当前文件并同步目录。首次保存没有备份。切换格式也按旧格式保留一组备份。多个文件的替换之间可能中断。

恢复时 `load_state_dir_with_info` 和 `recover` 会报告 `from_backup`。仅当主文件缺失或损坏且备份校验成功时回退。临时文件永远不作为活动状态。直接调用 `recover_json` 或 `recover_csr` 会严格校验传入数据。若遇到 `state_corrupted` 或 `state_io_error`，先保留出错目录，核对备份和源数据后再重建。

[故障测试](tests/l2.rs)在独立进程中用 `PROJECTION_TEST_SAVE_CRASH=after_tmp` 或 `after_backup` 主动中断保存，验证两种格式的恢复与重试。日常运行不要设置该变量。

### 漂移检查覆盖的文件

核对 `.mcbtodo-vault.json` 和以下源文件的 SHA-256 摘要。根目录别名可指向同一 Vault。身份缺失、不符、源路径内的符号链接和独立 WorkItem 命名空间会被拒绝。根目录 README 等范围外文件不算新增源文件。

```text
projects/*/project.md
projects/*/tasks/*.md
projects/*/units/*.md
calendar/*.md
reminders/*.md
inbox/*.md
```

## 复测查询和更新成本

```sh
cargo test --locked --manifest-path tools/projection-prototype/Cargo.toml
cargo xtask run dependency-strategies
cargo run --locked --release --quiet --manifest-path tools/projection-prototype/Cargo.toml --example scale_probe -- --cycles 3 1000
```

[四种策略对照](docs/dependency-strategies.md)包含真实导出与单独标注的合成压力测试。要换成自己的数据，向 [dependency_strategies](examples/dependency_strategies.rs) 按时间顺序传入至少两份同一 Vault 的完整导出。比较首次构图、重复读取、每批维护和占用空间时，请同时核对查询频率和返回行数。[完整验证记录](docs/l2-validation.md)还包含长时间内存采样、错误分层和恢复实验。

<a id="layout"></a>
## 源码入口

- [CLI](src/main.rs) → [输入契约](src/contract.rs) → [载荷与 Schema](src/model.rs) → [导入和图查询](src/consumer.rs) → [状态和漂移](src/state.rs)。
- [契约测试](tests/consumer.rs) · [依赖变更测试](tests/dependency_updates.rs) · [样例数据](tests/fixtures/)。
- [首次和重复读图](examples/l2_probe.rs) · [规模与内存探针](examples/scale_probe.rs)。工具是[独立工作区](Cargo.toml)，只在导出演练中调用外部 mcbtodo 命令。
