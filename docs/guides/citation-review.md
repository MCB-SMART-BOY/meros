# 接收者能找出被评的那次引用吗？

[首页首例](../../README.md#快速开始)里，A 两次引用 B，只有第二次 `r2` 有评语。现在同事要核对评语指向哪里。把 A 和 B 发过去，他还是不知道你指哪一次。交付 `v1`、它指向的 `r2` 和 `r2` 两端的笔记就够了。

下面在原来的 `meros-demo` 里写两个程序。第一个从真实的 Store 读取记录，第二个在它退出后只读一个 JSON 文件。两者共享角色约定，**不共享 Store、内存地址或编号分配器**。这里只传定位信息和标题，省去评语正文。需要正文时，应先约定它的角色和可见范围。

## 双方约定哪些记录可以相连

先把首页的错误练习改回正确版本。仍在 `meros-demo` 根目录，使用 Bash 和稳定版 Rust。

```sh
cargo +stable add meros-graph@=0.2.0 --features serde
cargo +stable add serde_json@1
mkdir -p src/bin
```

新建 `src/lib.rs`。`Profile` 描述一批记录允许使用的名称、角色和数量。这里沿用[图包示例](../../tools/meros-proto/graph/README.md)的小约定。接收方事先选择它，输入不能临时放宽规则。

```rust
use meros_graph::{Kind, Profile};

pub const REVIEW: Profile = Profile {
    contract: "example/review/1",
    kinds: &[
        ("document", Kind::Named),
        ("citation", Kind::Relation(&[("source", "document"), ("target", "document")])),
        ("review", Kind::Relation(&[("subject", "citation")])),
    ],
    max_records: 16,
};
```

## 发送方从 Store 读取角色

在 `src/main.rs` 已有的 `main` 末尾、`Ok(())` **之前**插入下面的代码。应用为本次交付分配短名。两条引用有各自的短名，`subject` 的值必须从评审关系中读取。按 A、B 这对端点猜是哪一条，会把两次引用混为一谈。

```rust
    use meros_demo::REVIEW;
    use meros_graph::{Delivery, Record};
    use std::{collections::BTreeMap, fs::File, io::Write};

    let names = BTreeMap::from([
        (a, "A"), (b, "B"), (r1.object_id(), "r1"), (r2.object_id(), "r2"),
    ]);
    let mut rows = Vec::new();
    for id in [a, b] {
        rows.push(Record::Named {
            id: names[&id].into(),
            kind: "document".into(),
            name: db.get::<&str>(id)?.to_string(),
        });
    }
    for id in [r1, r2] {
        let (from, to) = cites.endpoints(&db, id)?.expect("citation");
        rows.push(Record::Relation {
            id: names[&id.object_id()].into(),
            kind: "citation".into(),
            roles: [
                ("source".into(), names[&from].into()),
                ("target".into(), names[&to].into()),
            ].into(),
        });
    }
    let (subject, _) = reviews.endpoints(&db, v1)?.expect("review");
    rows.push(Record::Relation {
        id: "v1".into(),
        kind: "review".into(),
        roles: [("subject".into(), names[&subject].into())].into(),
    });

    let all = Delivery::new(&REVIEW, rows);
    let view = all.check(&REVIEW).expect("all five records resolve");
    let copy = view.select(|row| row.id() == "v1");
    let bytes = serde_json::to_vec(&copy).expect("encode");
    File::create_new("review.json").expect("choose a fresh file")
        .write_all(&bytes).expect("write");
```

`check` 先核对全部五条记录，再从 `v1` 沿角色把依赖一并选出。选择不沿反方向寻找其他引用。即使 `r1` 不会发出去，它的目标也必须有效。

```sh
cargo +stable run --locked --quiet --bin meros-demo
```

终端仍打印首页两行，目录里多出 `review.json`。程序只新建文件。若提示 `AlreadyExists`，保留原件，把下面读写两处文件名一起改成新的名字。写入失败时不要消费残留文件。这个练习只在发送方成功退出后才启动接收方。

## 接收方沿两步找到 B

新建 `src/bin/read.rs`。这个程序不调用 `meros`。它先检查收到的记录，再查评语指向哪一次引用，最后查引用的目标。

```rust
use meros_demo::REVIEW;
use meros_graph::{Delivery, Record};

fn main() {
    let bytes = std::fs::read("review.json").expect("read the local sample");
    let copy: Delivery = serde_json::from_slice(&bytes).expect("decode");
    let view = copy.check(&REVIEW).expect("check the copy");
    let id = view.get("v1").unwrap().role("subject").unwrap();
    let target = view.get(id).unwrap().role("target").unwrap();
    let ids: Vec<_> = copy.records.iter().map(Record::id).collect();
    println!("保留 {}", ids.join(" "));
    println!("v1 --subject--> {id} --target--> {target}");
    assert_eq!(ids, ["A", "B", "r2", "v1"]);
    assert_eq!((id, target), ("r2", "B"));
}
```

```sh
cargo +stable run --locked --quiet --bin read
```

```text
保留 A B r2 v1
v1 --subject--> r2 --target--> B
```

试着只在练习文件里将 `"subject":"r2"` 改为 `"subject":"r1"`，重跑 **read**。它会在 `check` 报 `role subject: missing target of kind citation`（`RecordError::MissingTarget`），因为收到的记录里没有 `r1`。改回 `r2`，再运行就能得到上面两行。若连同目标一起伪造，图的结构仍可能有效。要证明是谁作出的决定，应用还得核实来源。

这份材料能回答「`v1` 评的是哪一次」，无法回答「A 总共引用 B 几次」。短名只在本批有效。比较不同批次前请映射[业务键和存储身份](operating-boundaries.md#handoff)。

## 改用仓库里的文件与管道

上述程序用断言和 `expect` 检查自己刚生成的小样本。外部输入需要在分配前限制字节数，检查重名键，处理解析和输出错误。`max_records` 只限制图的记录数。

**另开终端**，按[首页的源码步骤](../../README.md#在仓库里运行完整示例)检出 `v0.5.0`，在仓库根目录运行[两进程筛选](../../tools/meros-proto/README.md#试一次筛选)。那里使用更完整的约定，加入评审人 P、报告 E 和第二条评语 v2，预期两行记录都落在 r2。两个示例的文件不能互换。要在生产系统公开材料，请先决定允许交付的范围，再决定从哪些记录开始选择。
