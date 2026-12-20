# meros-graph

Typed records, named roles and checked references for `no_std + alloc`. The default build has no external dependencies and forbids unsafe Rust.

- Build a `Delivery` using local IDs. A `Record` has a name or a set of named role bindings.
- Use a trusted `Profile` to check the whole delivery, including records you do not plan to select.
- Borrow a `View` to look up a record by ID or copy a selection with all its outgoing references. Cycles are allowed. Two relations with identical endpoints and different IDs remain distinct.

```toml
[dependencies]
meros-graph = "0.1"
```

## Two records can describe the same endpoints

```rust
extern crate alloc;
use alloc::vec;
use meros_graph::{Delivery, Kind, Profile, Record};

let profile = Profile {
    contract: "example/citations/1",
    kinds: &[
        ("page", Kind::Named),
        ("citation", Kind::Relation(&[("from", "page"), ("to", "page")])),
    ],
    max_records: 16,
};
let page = |id: &str| Record::Named {
    id: id.into(), kind: "page".into(), name: id.into(),
};
let citation = |id: &str| Record::Relation {
    id: id.into(), kind: "citation".into(),
    roles: [("from".into(), "a".into()), ("to".into(), "b".into())].into(),
};
let data = Delivery::new(&profile, vec![
    page("a"), page("b"), citation("first"), citation("second"),
]);
let view = data.check(&profile).unwrap();
assert_eq!(view.records().count(), 4);
let copy = view.select(|row| row.id() == "second");
let selected = copy.check(&profile).unwrap();
assert_eq!(selected.records().count(), 3);
assert!(selected.get("first").is_none());
assert_eq!(selected.get("second").unwrap().role("from"), Some("a"));
```

## Scope and limits

IDs use 1–32 ASCII letters, digits, underscores or hyphens. Their scope is one delivery. The application supplies a consistent vocabulary with unique kind names and unique roles per kind. Each required role has exactly one target of the declared kind. A relation can itself be a target. Selection follows outgoing roles, preserves IDs and emits records in ascending ID order.

The record count limit applies during validation. It does not bound input bytes, string lengths or allocation size. Embedders provide the allocator. Allocation failure is outside `GraphError`. A valid selection cannot establish whether the original domain was complete, current or trusted.

- `serde` adds serialization and deserialization with `alloc` for self-describing formats such as JSON. Check the delivery after decoding. Apply input limits and duplicate key checks at the format boundary. The `meros-trial/1` wire identifier denotes an experimental format.
- `std` adds `Delivery::validate` for callers that need `std::io::ErrorKind::InvalidData`. The Meros Proto host library enables both features and supplies bounded JSON I/O.

## 集合、关系和图

一份有效交付可以看作以局部编号为键的有限记录集合。每条关系本身也有编号，用具名角色指向其他记录。即使两次引用的起点和终点完全相同，仍能单独选中第二次引用。沿角色追踪引用形成有向图，筛选时保留所选记录及它们引用的所有记录。这里的图描述交付中的引用结构。业务上的集合成员、关系规则、事务以及跨交付身份由使用者定义。

第八批源码预览名为 `meros-proto-graph`。迁移时使用 `meros-graph` 和 `meros_graph`。通过 `meros-proto` 读取的程序仍可沿用原接口。

[API documentation](https://docs.rs/meros-graph) · [Repository](https://github.com/MCB-SMART-BOY/meros) · MIT OR Apache-2.0
