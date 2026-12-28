# meros-core

`meros-core` 让 Rust 项目保留已有的 `meros_core::Store` 导入，把同一份存储直接借给使用 [`libmeros::Store`](https://docs.rs/libmeros/0.2.0/libmeros/) 的新模块。两个包共用对象编号和错误类型，前提是 Cargo 只解析到一份 `libmeros`，来源和版本都相同。

新项目可以直接用 `libmeros` 操作对象、关系和事务。需要业务键、链接或提交回执时，先看 [`meros` 的应用接口](https://docs.rs/meros/0.5.0/meros/)。

## 清理收件箱时，谁还在用这条笔记？

收件箱和项目文件夹都收录了《评审草稿》。程序先试着连笔记一起删，再试着只把它移出收件箱。

```text
删除受阻，收件箱里仍有《评审草稿》。
移出收件箱后，项目文件夹里仍有《评审草稿》。
```

用最新稳定版 Rust 和 Cargo，在工作区外找一个空目录运行以下命令。这段程序同时用到两个包，所以都要添加。首次下载需要联网。

```sh
cargo +stable new --bin shared-notes --vcs none
cd shared-notes
cargo +stable add meros-core@=0.6.0 libmeros@=0.2.0
cargo +stable tree -i libmeros
```

依赖树顶端应只有一份 `libmeros`，下面能同时看到 `meros-core` 和 `shared-notes`。将这段程序保存为 `shared-notes` 项目里的 `src/main.rs`。

```rust
use meros_core::{MerosError, Provenance::Declared, Store};

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    store.register_type::<String>("note")?;
    let note = store.insert(String::from("评审草稿"), Declared)?;
    let inbox = store.create_scope([note], Declared)?.object_id();
    let project = store.create_scope([note], Declared)?.object_id();

    // 新模块直接借用已有的存储和编号。
    let db: &mut libmeros::Store = &mut store;
    let before = db.revision();
    let result = db.transaction(|tx| {
        tx.remove_member(inbox, note)?;
        tx.remove(note)
    });
    assert_eq!(
        result,
        Err(MerosError::Referenced {
            object: note,
            blockers: vec![project],
        })
    );
    assert_eq!(db.revision(), before);
    assert!(db.contains_member(inbox, note)?);
    println!("删除受阻，收件箱里仍有《{}》。", db.get::<String>(note)?);

    // 只整理收件箱，保留项目文件夹里的笔记。
    db.remove_member(inbox, note)?;
    assert!(!db.contains_member(inbox, note)?);
    assert!(db.contains_member(project, note)?);
    println!(
        "移出收件箱后，项目文件夹里仍有《{}》。",
        db.get::<String>(note)?
    );
    Ok(())
}
```

留在 `shared-notes` 目录，运行下面的命令。程序只操作内存里的示例数据，应打印开头的两行。

```sh
cargo +stable run -q
```

**为什么只有项目文件夹阻止了删除？** 每个文件夹都是保存对象编号的集合（`Scope`）。事务先把笔记移出收件箱，再删除笔记。此时只有项目文件夹还引用它，所以错误里的 `blockers` 只包含项目文件夹的编号。删除失败，移出操作也随之回滚，修订号保持不变。

事务结束后，程序只取消收件箱的收录。项目文件夹仍指向原来的编号，笔记也还能读。这里两段代码操作的是同一个 `Store`。独立创建的存储各自分配编号，跨库传递时还要核对存储身份。

## 两边都叫 Store，却借用不了

若借用处报类型不匹配，或 `cargo +stable tree -i libmeros` 提示包名有歧义，在项目目录执行 `cargo +stable tree -d`。如果同名同版本的包出现两次，其中一份带本地路径，另一份来自 crates.io，Rust 会把它们的 `Store` 视为不同类型。

若练习项目误用了本地路径，可在 `shared-notes` 中恢复注册表依赖。重新运行后应看到与第一次相同的两行。

```sh
cargo +stable remove libmeros
cargo +stable add libmeros@=0.2.0
cargo +stable tree -i libmeros
cargo +stable run -q
```

现有应用还要保留所需的特性和工作区配置。按[升级清单](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/releases/v0.5.md)统一依赖，在副本上验证保存和恢复。

## 接下来

- **要换存储或查询引擎**，看[组件替换与验证](components.md)。用 [`meros-conformance`](https://docs.rs/meros-conformance/0.5.0/meros_conformance/) 检查新实现的行为。
- **要查类型或错误**，看 [0.6.0 API](https://docs.rs/meros-core/0.6.0/meros_core/) 和[版本变化](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros-core/CHANGELOG.md)。[Meros Composition Contract 1.0](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/specs/README.md) 的默认组合对应 `composition.default`。
- **想理解为什么保留对象身份**，读[设计取舍](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/philosophy.md)。要修改实现或参与测试，见[贡献指南](https://github.com/MCB-SMART-BOY/meros/blob/master/CONTRIBUTING.md)。代码按 MIT 或 Apache-2.0 许可。
