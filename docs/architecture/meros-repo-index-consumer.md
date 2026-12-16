# meros-repo-index：首个持续使用的 Meros 消费者

> **Status**: Historical — 已移出主仓库的消费者历史记录；当前范围与方向见 [Meros Roadmap](../roadmap.md)。

> **定位**：不是第四个 PoC 或静态示例，而是仓库实际使用的离线关系索引工具：持续读取真实仓库与外部 `cargo metadata` 输出，维护持久化 Meros 状态（提交于 `.meros/repo-index.csr`），供 CI 每次 push 检查漂移并提供开发者查询/JSON 交换。工具位于 `meros-repo-index`（外部仓库），`meros-core` 仍保持零外部依赖；工具按[工程依赖纪律](../guides/dependencies.md)复用成熟 `serde_json`/`toml`。

## 1. 它如何使用 Meros

- **外部计算组合**：`update`/`check` 调用 `cargo metadata --no-deps --format-version 1`（外部 Cargo 计算）并用 `serde_json` 解析 package/target/workspace 依赖；用 `git ls-files`（失败回退 std 文件遍历，排除 `.git`/`target`/`.meros`）读取真实文件；用 `toml` 解析 `xtask/tasks.toml`；读取 `specs/*.md` 标题与测试源码真实引用。不手写通用 JSON/TOML/Markdown/Rust 解析器。
- **关系模型与更新**：owned L2 类型 `IndexEntity`/`IndexFact` 通过显式 `CodecRegistry` 注册；Schema 包括 `index.contains`、`index.validates`、`index.checked_by`、`index.depends_on`（有 `Transitive` 注记；真实 workspace 无依赖链时 derived=0，fixture 测试验证链式推导与 lineage）。`update` 在 `BoundStore::transaction` 内做实体/关系增量 diff、删除关系后删除过时实体、payload 变化用 `update_payload`，提交整笔 Revision +1（无变化则不推进）。持久化使用 `BoundStore::export`/`recover`（固定 `StoreId = meros-repo-index-v1`）原子写 CSR 文件。
- **查询与交换**：`query` 使用 Core 查询原语（`objects_of_type`、`relations_of`、`involving_role`、`bindings_of`、`provenance_of`、`lineage_of`）计算 `summary`、`coverage`（spec→test→check 关系 join）、`checks`、`entities`、`relations`；`export-json` 将持久化状态交换为确定性 JSON（外部工具可用 `python3 -m json.tool` 校验）。
- **CI 持续使用**：`.meros/repo-index.csr` 纳入版本控制；`.github/workflows/ci.yml` 每次 push/PR 运行 `meros-repo-index check --state .meros/repo-index.csr --repo .` 与 `query summary`。仓库文件发生漂移而 state 未更新时 `check` 退出非零；开发者运行 `update` 刷新状态。工程任务清单中的 `repo-index-check` 与 `repo-index-summary` 对应同一组命令，`repo-index-update` 是显式写任务。

## 2. 实测命令与持续使用证据

```sh
cargo run --locked -q -p meros-repo-index -- update --state .meros/repo-index.csr --repo .
cargo run --locked -q -p meros-repo-index -- update --state .meros/repo-index.csr --repo .
cargo run --locked -q -p meros-repo-index -- check --state .meros/repo-index.csr --repo .
cargo run --locked -q -p meros-repo-index -- query --state .meros/repo-index.csr summary
cargo run --locked -q -p meros-repo-index -- export-json --state .meros/repo-index.csr --out /tmp/opencode/repo-index.json
```

首次更新与幂等重复更新（2026-12-14 实测；E3 Workspace 重组及任务清单迁移后刷新至 revision=10）：

```text
updated state=.meros/repo-index.csr store=meros-repo-index-v1 revision=10 changed=true entities=153 facts=12 relations=93 [+9 ~4 -9 entities; +0 ~0 -0 facts; +9 -9 relations; derived=0]
updated state=.meros/repo-index.csr store=meros-repo-index-v1 revision=10 changed=false entities=153 facts=12 relations=93 [+0 ~0 -0 entities; +0 ~0 -0 facts; +0 -0 relations; derived=0]
```

`check`（CI 持续运行项）与 `query summary`：

```text
ok store=meros-repo-index-v1 revision=10 entities=153 facts=12 relations=93
store_id: meros-repo-index-v1
revision: 10
entities: 153
  agent_file: 47
  check: 28
  module: 35
  package: 4
  spec: 8
  target.bin: 3
  target.example: 6
  target.lib: 2
  target.test: 20
facts: 12
relations: 93
  index.checked_by: 12
  index.contains: 66
  index.depends_on: 2
  index.validates: 13
```

`export-json` 写出 `/tmp/opencode/repo-index.json`（确定性格式，`python3 -m json.tool` 通过）。已测试缺失 state 与截断 CSR 退出非零（`No such file or directory`、`CSR stream is truncated`）；修改临时 fixture 后 `check` 能报告 drift；失败事务使实体删除/更新/CSR 字节回滚零残留。

crate 内测试：`cargo test --locked -p meros-repo-index` **5 passed**（metadata/tasks/spec/target 扫描；update 幂等、check 通过、仅注记 schema 推导+lineage；fixture drift 检测；事务失败回滚；CSR 恢复后 query/export JSON 一致）。源码 4 个模块约 1919 行（非测试）加测试 387 行；使用成熟解析器 `serde_json`/`toml`，未引入自写通用解析器。

## 3. 边界与未宣称

- 它是真实可用工具，但不是生产级服务：无常驻 daemon、无推送订阅/事件总线、无跨语言协议；每次 `update` 做全量外部扫描 + 内存 diff，当前仓库规模下足够。
- `checked_by` 仅对任务清单 argv 中显式 `--test`/`--example`/`--lib` 参数建立关系；不带目标参数的 package 级检查只作为 check 实体存在。
- 当前 workspace 无传递依赖链，真实 `derived=0`；传递推导与 lineage 由 crate 内 fixture 测试覆盖，不伪造真实图推导。
- 该工具是 `meros-repo-index` 的实际消费者，不改变 `meros-core` 公共 API 或冻结契约；其状态 CSR 是仓库派生产物，可用 `update` 重建。
