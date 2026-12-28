# meros-graph

`meros-graph` 是一个 Rust 库，用来校验记录间的引用，提取可单独读取的子图。

笔记 A《缓存设计》两次引用报告 B《压测记录》。同事留了一条评语「请核对单位」。只知道 A 引用过 B，怎么找出该改哪一处？

把两次引用记作 `r1` 和 `r2`，让评语 `v1` 指向 `r2`。接收方只拿到下面四条记录，也能沿 `subject` 找到第二次引用，再沿 `target` 找到报告。

```text
保留 A B r2 v1
v1 --subject--> r2 --target--> B
```

只关心 A 是否引用过 B，记一对编号就够了。用图包区分每次引用，代价是每次都要多存一条记录。需要在内存中持续写入、查询关系，可用 [Meros](https://docs.rs/meros/0.5.0/meros/)。

## 把评语指向的那次引用交出去

用 rustup 安装最新稳定版 Rust，在空目录里创建程序。首次需要从 [crates.io](https://crates.io/crates/meros-graph/0.2.0) 下载图包。默认配置不依赖第三方库。

```sh
cargo +stable new --bin review-copy
cd review-copy
cargo +stable add meros-graph@=0.2.0
```

用下面的完整程序替换 `src/main.rs`。收发双方用 `Profile` 约定每次引用都要有来源和目标，评语的对象必须是一次引用。这个例子只传递评语指向的具体位置，省略评语正文。

```rust
use meros_graph::{Delivery, GraphError, Kind, Profile, Record};

fn main() -> Result<(), GraphError> {
    let profile = Profile {
        contract: "example/review/1",
        kinds: &[
            ("document", Kind::Named),
            ("citation", Kind::Relation(&[("source", "document"), ("target", "document")])),
            ("review", Kind::Relation(&[("subject", "citation")])),
        ],
        max_records: 16,
    };
    let document = |id: &str, name: &str| Record::Named {
        id: id.into(), kind: "document".into(), name: name.into(),
    };
    let cite = |id: &str, target: &str| Record::Relation {
        id: id.into(), kind: "citation".into(),
        roles: [("source".into(), "A".into()), ("target".into(), target.into())].into(),
    };

    let mut args = std::env::args().skip(1);
    let root = args.next().unwrap_or_else(|| "v1".into());
    let first_target = args.next().unwrap_or_else(|| "B".into());
    let input = Delivery::new(&profile, vec![
        document("A", "缓存设计"), document("B", "压测记录"),
        cite("r1", &first_target), cite("r2", "B"),
        Record::Relation {
            id: "v1".into(), kind: "review".into(),
            roles: [("subject".into(), "r2".into())].into(),
        },
    ]);

    let copy = input.check(&profile)?.select(|row| row.id() == root);
    drop(input);

    // 接收方只有筛选结果和事先约定的规则。
    let view = copy.check(&profile)?;
    let ids: Vec<_> = view.records().map(Record::id).collect();
    println!("保留 {}", ids.join(" "));
    if root == "v1" {
        assert_eq!(ids, ["A", "B", "r2", "v1"]);
        let subject = view.get("v1").unwrap().role("subject").unwrap();
        let citation = view.get(subject).unwrap();
        let target = citation.role("target").unwrap();
        assert_eq!((subject, citation.role("source"), target), ("r2", Some("A"), "B"));
        println!("v1 --subject--> {subject} --target--> {target}");
    }
    Ok(())
}
```

在 `review-copy` 中运行，核对页首的两行输出。

```sh
cargo +stable run --locked -q
```

`check` 返回借用输入的只读 `View`。`select` 从指定记录出发，沿角色指向的方向复制记录，得到独立的 `Delivery`。程序用 `drop(input)` 释放原图后，接收方再校验副本。

第一个参数是起点，默认为 `v1`。试着换个起点，看看哪些记录会跟过来。

| 在 `review-copy` 里运行 | 输出 | 能确认什么 |
| --- | --- | --- |
| `cargo +stable run --locked -q -- r1` | `保留 A B r1` | 第一次引用的端点 |
| `cargo +stable run --locked -q -- r2` | `保留 A B r2` | 第二次引用的端点，指向它的评语不会自动加入 |
| `cargo +stable run --locked -q -- B` | `保留 B` | 报告本身，无法据此列出谁引用了它 |

编号只在这份交付内有效。从 `v1` 出发没看到 `r1`，不能据此断定原图中只有一次引用。应用负责分配编号、决定谁能看到这些记录，并按需保存编号与原始数据的对应关系。

## 为什么没选中的 r1 也会让交付失败？

第二个参数控制 `r1` 的目标。仍在 `review-copy` 中，从 `v1` 出发，让 `r1` 指向不存在的文档 `C`。

```sh
cargo +stable run --locked -q -- v1 C
```

程序在筛选前退出，退出码为 1，标准输出为空。标准错误指出第三条输入记录 `r1` 的目标缺失。

```text
Error: Record { record_index: 2, id: "r1", reason: role target: missing target of kind document }
```

先核对原文。如果引用的是 `C`，应补齐这份文档。这里 `r1` 引用的是 `B`，改回正确的目标，输出就会恢复为页首的两行。

```sh
cargo +stable run --locked -q -- v1 B
```

`check` 先核对格式、约定标识和记录上限，再为全部编号建索引，最后按输入顺序逐条校验。这样既允许引用排在后面的记录，也能在交付前发现原图中的断链。

处理错误时，直接匹配 [`GraphError::Record`](https://docs.rs/meros-graph/0.2.0/meros_graph/enum.GraphError.html#variant.Record) 的 `id`、`record_index` 和 [`reason`](https://docs.rs/meros-graph/0.2.0/meros_graph/enum.RecordError.html)。上例中 `id` 是发出引用的 `r1`。从 `MissingTarget` 的 `role` 可知出错的是目标角色 `target`，从它的 `target` 字段可读出编号 `C`。默认错误文本省略了这个编号。

| 原因 | 应核对的位置 |
| --- | --- |
| `MissingRole` | 关系是否少填了约定要求的角色 |
| `UnknownRole` | 角色名排序后，`role_index` 对应的键是否拼错 |
| `MissingTarget` | 目标是否漏交，或引用写错了编号 |
| `WrongTargetKind` | 目标的类型是否正确，例如评语是否直接指向了文档 |

从 0.1.1 升级时，移除 `GraphError` 的生命周期参数。错误自带定位信息，释放输入后仍能检查。`InvalidId` 只保留位置。记录和角色下标从 0 开始，`Display` 中的位置从 1 开始。见[错误匹配测试](https://github.com/MCB-SMART-BOY/meros/blob/meros-graph-v0.2.0/tools/meros-proto/graph/tests/graph.rs#L154-L176)和[变更记录](https://github.com/MCB-SMART-BOY/meros/blob/meros-graph-v0.2.0/tools/meros-proto/graph/CHANGELOG.md)。

## 两条评语怎样共用一份评审报告？

[随包示例](https://github.com/MCB-SMART-BOY/meros/blob/meros-graph-v0.2.0/tools/meros-proto/graph/examples/review_path.rs)增加了第二条评语 `v2`。这份 `Profile` 为每条评语规定三个角色。除了评审对象 `subject`，还要给出评审人 `reviewer` 和评审报告 `report`。两条评语都指向 `r2`，共用评审人 `P` 和评审报告 `E`。它使用的约定标识是 `urn:example:meros:citation-review:1`，不能和上面的 `example/review/1` 混用。

**请另开终端。** `review-copy` 没有依赖库的示例目标。解压[发行页](https://github.com/MCB-SMART-BOY/meros/releases/tag/meros-graph-v0.2.0)上的 `meros-graph-0.2.0.crate`（gzip 压缩的 tar 文件），进入含 `Cargo.toml` 的包根目录。已有完整仓库源码时，进入 `tools/meros-proto/graph` 即可。

```sh
cargo +stable run --locked -q --example review_path
cargo +stable test --locked --example review_path
```

第一条命令会打印保留的编号和从评语到压测记录的路径。

```text
retained = A B E P r2 v1 v2
v1 --subject--> r2 --target--> B
```

`select` 对每个可达编号只安排一次处理，因此共享目标只复制一次，有环也能终止。结果按编号升序排列。为解释为什么要带上 `B`，示例另用广度优先搜索记录首次抵达每个编号的那条边，再回溯出一条最短路径。

## 接入自己的程序

- **内存中的记录。** 默认使用 `no_std + alloc`，库内禁止 `unsafe` 代码。嵌入式应用需提供分配器。编号由 1 至 32 个 ASCII 字母、数字、下划线或连字符组成，整批唯一。名称不能为空。由应用提供可信的 `Profile`，类型名互不重复，同一关系类型的每个角色只声明一次。
- **读取外部数据。** `meros-trial/1` 仍是实验格式。先限制输入字节数，`max_records` 在解码后才生效，分配失败不属于 `GraphError`。启用 `serde` 时，选用保留重复键的解码器，直接解码为 `Delivery`。如果先转成会覆盖重复键的映射，后续检查无法发现同名角色。跨进程传递 JSON 可参考 [meros-proto 的有界读写](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/tools/meros-proto/README.md)。
- **报告错误。** 启用 `serde` 后，序列化的错误含 `code`，记录错误另含 `reason`。未识别的角色名、未经核实的实际类型、非法编号和显示名称会省略。仅向获准查看局部编号和约定标签的人分享诊断。
- **对接标准库。** 启用 `std` 后，`Delivery::validate` 把原始错误存入 `InvalidData`。用 `err.get_ref().and_then(|e| e.downcast_ref::<GraphError>())` 取回。记录错误还可用 `std::error::Error::source(&err)` 查看 `RecordError`。`std` 与 `serde` 可分别启用。

[API 参考与英文示例](https://docs.rs/meros-graph/0.2.0/meros_graph/) · [反向查找调用方的实例](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/tools/cargo-impact-map/README.md) · [提交问题](https://github.com/MCB-SMART-BOY/meros/issues) · [参与开发](https://github.com/MCB-SMART-BOY/meros/blob/master/CONTRIBUTING.md) · MIT OR Apache-2.0
