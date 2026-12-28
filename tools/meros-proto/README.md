# meros-proto

**给 Rust 主机程序读写有大小限制的 JSON，交付前后检查记录和引用。** 两次引用的端点都是 A 和 B，评语只指向第二次。下面把筛选和读取放进两个进程，观察第二个进程能否还原那一次引用。

这是[独立源码工作区](Cargo.toml)，需要 `std`，不发布到 crates.io。它不依赖 Store。只在内存中检查或选择记录，用已经发布的 [meros-graph](graph/README.md)。先在自己的 Store 里生成记录，可接着做[从首页到独立接收](../../docs/guides/citation-review.md)。两处都用局部编号，下面的样本多了评审人、报告和第二条评审，不能混用两份约定。

[试一次筛选](#试一次筛选) · [选择依赖](#选择依赖) · [错误与限制](#检查边界) · [依赖图](#impact) · [更多应用](#consumers)

## 试一次筛选

在 [Meros 源码根目录](../../README.md#在仓库里运行完整示例)使用 Bash、mktemp 与稳定版 Rust。每一步成功后再交给下一步。最后的查询列出两条评审，它们都指向 `r2`。

```sh
(
  set -eu
  tmp=$(mktemp -d)
  citation() {
    cargo +stable run --locked -q --manifest-path tools/meros-proto/Cargo.toml --example citation -- "$@"
  }
  citation filter < docs/proposals/examples/citation-review.json > "$tmp/selected.json"
  citation read < "$tmp/selected.json"
)
```

```json
[["v1","r2","A","B","P","E"],["v2","r2","A","B","P","E"]]
```

[题面](../../docs/proposals/proto-trial.md#task)规定这六列和四种记录的含义。筛选器从全部评审出发沿角色引用查找。原始 `r1` 与 `r2` 起点终点相同，只有 `r2` 被保留。先检查全量输入，悬空的 `r1` 也会使筛选失败。输入最多 65,536 字节、128 条记录。

**观察一次拒绝。** 在同一仓库根目录运行。`sed` 只改动送入管道的样本，故意让没有评语的第一条引用指向不存在的 C。

```sh
sed '/"id":"r1"/s/"target":"B"/"target":"C"/' docs/proposals/examples/citation-review.json |
  cargo +stable run --locked -q --manifest-path tools/meros-proto/Cargo.toml --example citation -- filter
```

筛选器应以状态 1 退出，标准输出为空。标准错误会显示 `record 2 (r1): role target: missing target of kind document`。核对 `r1` 的 `target`，还原原输入并重新执行上面的成功示例。只挑两条评审读，不代表可以接受整份材料中其他损坏的记录。

## 选择依赖

第八批预览的 `meros-proto-graph` 在第九批改名为 [`meros-graph`](graph/README.md)，独立版本从 `0.1.0` 开始。主机包保留 `publish = false`，以路径与版本同时声明图包依赖。源码工作区使用本地版本，独立图包可直接通过 Cargo 使用。`meros-trial/1` 仍是实验格式。

开发主机包与同仓的 `meros-graph 0.2.0` 配对。从原始字节直接解码到图类型时，重复角色名会被拒绝。先转成 `serde_json::Value` 或映射再解码会丢失重复键，无法补做这项检查。

只使用图包的程序将 crate 名改为 `meros_graph`。只通过本库读写的程序仍使用 `meros_proto::Delivery` 等导出。若同一程序还要直接使用图包，请确保两条依赖来自相同来源和版本。混用 Git 或路径依赖与 crates.io 上同名同版本的包，会形成两份不同的 Rust 类型。可运行 `cargo tree -d` 检查。

| 程序要做什么 | 直接依赖 | 输入与失败 |
| --- | --- | --- |
| 在内存中构造、检查和筛选局部图 | `meros-graph` | 默认只用 `core` 和 `alloc`。`Delivery::check` 返回借用视图或 `GraphError` |
| 从文件、管道等读取或交付 JSON | `meros-proto` | 本库启用图包的 `serde` 和 `std` 功能，重新导出同一组图类型。`Delivery::validate` 继续返回 `io::Result<View>`，图错误映射为 `InvalidData` |

`Delivery::validate` 只执行一次检查。用 `err.get_ref().and_then(|e| e.downcast_ref::<GraphError>())` 取得原错。若为 `GraphError::Record`，`record_index` 是原始记录的零起点下标，`reason` 区分缺角色、目标不存在和目标类型不符。检查名、可公开的字段和提示语言由宿主选择。

JSON 输入超限、文法或值受限、与目标类型不符分别保留在 `JsonError::InputLimit`、`Parse`、`Decode`。可对 `io::Error::get_ref()` 使用同样的类型转换。编码与输出预算在暂存区检查，`Write` 表示可能已送出前缀，`Flush` 表示字节已交给 writer 但刷新失败。两者保留原 I/O 类别，不自动重写。标准错误链可供本地排障，可能含输入内容，请勿直接传给外部用户。

文档索引与测试采集器都需先查完整张图，再按各自的约定解释记录，即使读者只关心其中一部分。两者继续通过本库读写，沿用同一份局部编号和角色检查实现。覆盖记录能否跨输入、批次或版本合并，仍由应用根据执行材料判断。

## 在另一个程序中使用

Cargo 依赖指向本目录的 [Cargo.toml](Cargo.toml)。以下片段演示调用次序。应用在调用之前选定 `Profile`，不根据不受信任的输入下载约定。完整实现见[示例](examples/citation.rs)。

```rust
use meros_proto::{Delivery, Profile, read_json, write_json};
use std::io::{self, Read, Write};

fn filter(input: impl Read, out: impl Write, profile: &Profile) -> io::Result<()> {
    let delivery: Delivery = read_json(input, 65_536)?;
    let view = delivery.validate(profile)?;
    let selected = view.select(|record| record.kind() == "review");
    selected.validate(profile)?;
    write_json(out, &selected, 65_536)
}
```

- [读写](src/json.rs) 接受标准 `Read` 和 `Write`。`read_json` 按调用方的字节预算读到 EOF，超限至多多读一个字节。只接受一个 UTF-8 JSON 值，逐层拒绝解码后的重名键、尾随值和非法字符串。数字只接受 `i64` 或 `u64` 范围的整数字面量，拒绝 `-0`、小数与指数。`read_object` 还要求顶层为对象，避免 Rust 结构体从位置数组解码。二者返回调用方选择的类型，领域校验另行执行。
- [记录图](graph/src/lib.rs) 使用实验封装 `meros-trial/1` 和应用指定的 `contract`。`Delivery::validate` 先建局部编号表，再核对种类、非空名字、角色数及指向的种类。所有角色恰好一个目标。编号限 1 至 32 个 ASCII 字母、数字、下划线或连字符。允许前向引用、相同端点的不同实例以及约定允许的环。
- `View` 在不可变借用期间有效。`records` 按局部编号排序，`get` 查找一条记录，`select` 以应用指定的记录为起点沿全部角色取闭包。筛选结果保留局部名字，不自动保留原始集合的完整覆盖。若应用另有计数、范围或版本声明，重新核对后再交付。
- `write_json` 先在预算内编码并复核整份字节，再写入和刷新。预算包括空白，不限制程序的全部堆内存。使用整数类型。`serde_json` 会将非有限浮点值编码为 `null`，编码后的检查无法还原原始 Rust 值。写入中途失败可能已写出前缀，调用者须检查所有上游退出状态并负责最终发布。

## 检查边界

```sh
cargo xtask run fmt-proto lint-proto proto-tests evidence-index evidence-tests verify-evidence audit-tests
```

[单值和预算测试](tests/json.rs) · [记录图与选择测试](tests/graph.rs) · [四轮回放结果](../../docs/engineering/reference-handoff.md) · [设计提案](../../docs/proposals/meros-proto.md)

这份实现只支持上述本地交付场景。它不认证来源，不为业务对象发跨系统编号，也不决定何时采纳旧结果。公共协议、跨机写入与发布兼容性仍需分别评议。

<a id="impact"></a>

## 验证独立的 Cargo 依赖工具

在主线根目录运行 `cargo +stable xtask run impact-dev` 检查[同仓应用](../cargo-impact-map/README.md)。回验正式 0.3.0 附件，请在[干净的 v0.5.0 检出](../../docs/engineering/verification.md#如何解读发布证据)运行 `cargo +stable xtask impact-app`。它先逐字核对已发图包的清单、README 和源码，再打包、解包、构建，复验依赖图与双快照差异。加 `--out DIR` 保存当前平台的二进制附件和跨平台源码归档。

下文的手动步骤是历史记录，分别配套使用第十批、第十一批源码和附件。使用现行的工具请按[双快照示例](../cargo-impact-map/README.md#复现这次升级)准备。若已有程序，可设置 `CARGO_IMPACT_MAP_BIN` 为其绝对路径，优先于 `PATH`。两项验证都应使用与程序版本相配的样本。

[第十批的独立应用](https://github.com/MCB-SMART-BOY/meros/releases/download/meros-preview-wave10/cargo-impact-map-0.1.0.zip)只从注册表取得 `meros-graph 0.1.0`。它读取 Cargo 的解析结果，把包、依赖实例、别名和平台条件交给离线进程。仓库内的[核对程序](examples/impact.rs)用主机库检查独立应用返回的局部编号、具名角色、起点与子图类型，并用 Cargo 原始编号在本地重复计算两个方向的可达包。

将下载的应用源码压缩包解到仓库外。在 Meros 根目录用 Bash 执行，先将 `app` 设为解压后含 Cargo.toml 的目录。

```bash
set -eo pipefail
tools="$(mktemp -d)"
cargo build --release --locked --manifest-path "$app/Cargo.toml" --target-dir "$tools"
export PATH="$tools/release:$PATH"
cargo xtask smoke graph-impact
cargo metadata --locked --format-version 1 --manifest-path tools/meros-audit/Cargo.toml \
  | cargo-impact-map export > "$tools/deps.json"
cargo-impact-map impact meros-graph < "$tools/deps.json" | cargo-impact-map list
```

这份锁文件的反向结果含 `meros-graph`、`meros-proto` 和 `meros-audit`。正向结果含起点共 8 个包，主机启用了图包的序列化特性。默认图包依然没有外部依赖。查询范围只涉及本次 Cargo 解析。平台过滤、开发依赖和构建依赖的处理见[外部应用验收](../../docs/engineering/rollback-evolution.md#consumer)。

<a id="diff"></a>

## 比较两个 Cargo 快照

下载[独立源码包 0.2.0](https://github.com/MCB-SMART-BOY/meros/releases/download/meros-preview-wave11/cargo-impact-map-0.2.0.zip)，解压到仓库外。令 `app` 为其根目录，在 Meros 仓库执行以下 Bash 命令。第十批应用仍支持上面的单快照查询。

```bash
set -eo pipefail
export CARGO_IMPACT_MAP_DIR="$app"
tools="$(mktemp -d)"
cargo build --release --locked --manifest-path "$app/Cargo.toml" --target-dir "$tools"
export PATH="$tools/release:$PATH"
cargo xtask smoke graph-impact
cargo xtask smoke graph-diff
for version in 0.22.2 0.22.3; do
  cargo-impact-map export < "$app/examples/cargo-deny-$version.metadata.json"
done | cargo-impact-map diff windows-sys@0.61.2 > "$tools/windows.json"
```

`diff` 接收先旧后新两份完整快照，输出一次整体比较。指定包时还会按这个包在两个版本中各自的反向可达范围比较留存。重名有多个版本时请明确指定版本。快照中的局部编号不用于跨版配对。旧格式没有来源标识，比较前应确认仓库、依赖来源、特性与平台范围。

[验收程序](examples/impact/diff.rs)调用外部工具重建四份报告，再从两版 Cargo 原始包编号独立复算两个 Windows 依赖的反向范围。对照数据和额外的 SQLite 检查随应用交付。详见[跨版本实验](../../docs/engineering/unknown-runtime.md#diff)。


<a id="consumers"></a>

## 哪些判断由读者负责

[文档索引](../evidence-index/README.md#handoff)导出可离线反查的路径图，[测试证据工具](../meros-evidence/README.md)按包、目标、路径和用例名交付运行结果。下面保留各批次引入的约定和验收依据。

[`meros-audit`](../meros-audit/README.md) 同时读取这两种记录图。它分别校验各图的 `contract`、种类和角色，在图内解析局部编号，再按应用维护的清单关联规范路径与测试身份。两份图里恰好同名的局部编号不能直接匹配。见[第三批组合验收](../../docs/engineering/obligation-audit.md#live)。

[第四批局部补跑](../../docs/engineering/store-refresh.md#plans)保留相同的记录图。可继承的版本、需要的测试编号以及哪次补跑可以替换旧观察，都由消费这些图的应用指定。

[第五批](../../docs/engineering/facade-store.md#consumer)接入第三种记录图 `urn:example:meros:store-incoming:1`。[独立消费者](../../benchmarks/meros-equivalent-control/examples/store_evidence.rs)用 `query` 关系把每个目标、预期列表和实际列表相连。[读者](../meros-audit/src/store.rs)根据树形独立重算预期，按关系编号检查差异。树形、编号分配和联合验收规则留在应用中。

[第六批](../../docs/engineering/budgets-routes.md#routes)继续用同一份入边约定。树和链各自交付一幅图，外层回执绑定调用方、声明的引擎和路径、实际入口计数。目标形状与重跑规则在[应用读者](../meros-audit/src/routes.rs)中检查。通用图仍只负责记录、角色和局部引用，不能从相同的答案推出调用了哪个实现。

[第七批](../../docs/engineering/admission-coverage.md#discovery)由应用定义 `urn:example:meros:case-coverage:1`。图通过 `case` 与 `component` 两个角色，明确记录 `hit` 或 `miss`。缺少某一对角色的观察就拒收，避免把缺证据解释成没有调用。运行绑定、测试身份复核和扩大补跑仍由[应用读者](../meros-audit/src/guard.rs)负责。
