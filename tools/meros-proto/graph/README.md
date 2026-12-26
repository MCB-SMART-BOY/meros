# meros-graph

Typed records, named roles and checked references for `no_std + alloc`. The default build has no external dependencies and forbids unsafe Rust.

- Build a `Delivery` using local IDs. A `Record` has a name or a set of named role bindings.
- Use a trusted `Profile` to check the whole delivery, including records you do not plan to select.
- Borrow a `View` to look up a record by ID or copy a selection with all its outgoing references. Cycles are allowed. Two relations with identical endpoints and different IDs remain distinct.

```toml
[dependencies]
meros-graph = "0.1.1"
```

## Follow a review to one of two citations

Both citations link the same pages. Use the review's `subject` role to select the exact citation and its two pages.

```rust
extern crate alloc;
use alloc::vec;
use meros_graph::{Delivery, Kind, Profile, Record};

let profile = Profile {
    contract: "example/citations/1",
    kinds: &[
        ("page", Kind::Named),
        ("citation", Kind::Relation(&[("from", "page"), ("to", "page")])),
        ("review", Kind::Relation(&[("subject", "citation")])),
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
    Record::Relation {
        id: "review-1".into(), kind: "review".into(),
        roles: [("subject".into(), "second".into())].into(),
    },
]);
let view = data.check(&profile).unwrap();
let subject = view.get("review-1").unwrap().role("subject").unwrap();
let copy = view.select(|row| row.id() == subject);
let selected = copy.check(&profile).unwrap();
assert!(selected.records().map(Record::id).eq(["a", "b", "second"]));
assert_eq!(selected.get("second").unwrap().role("from"), Some("a"));
```

Selecting `review-1` itself would also include the review. A broken role on `first` would make `data.check` fail before either selection.

## Scope and limits

IDs use 1–32 ASCII letters, digits, underscores or hyphens. Their scope is one delivery. The application supplies a consistent vocabulary with unique kind names and unique roles per kind. Each required role has exactly one target of the declared kind. A relation can itself be a target. Selection follows outgoing roles, preserves IDs and emits records in ascending ID order. It queues each reachable ID once, even when several roles point to it or a path loops back to the start.

The record count limit applies during validation. It does not bound input bytes, string lengths or allocation size. Embedders provide the allocator. Allocation failure is outside `GraphError`. A valid selection cannot establish whether the original domain was complete, current or trusted.

## Optional features

- `serde` adds serialization and deserialization with `alloc` for self-describing formats such as JSON. It works without `std`. The `meros-trial/1` wire identifier denotes an experimental format.
- `std` adds `Delivery::validate` for callers that need `std::io::ErrorKind::InvalidData`. The Meros Proto host library enables both features and supplies bounded JSON I/O.

Since 0.1.1, decoding a relation rejects repeated role names when the decoder supplies every map entry. Decode directly from the input. An intermediate map such as `serde_json::Value` can already have overwritten an earlier target. Enforce byte limits and check duplicate keys at the format boundary, then call `Delivery::check` to validate the graph.

## 集合、关系和图

一份有效交付可以看作以局部编号为键的有限记录集合。每条关系本身也有编号，用具名角色指向其他记录。即使两次引用的起点和终点完全相同，仍能单独选中第二次引用。沿角色追踪引用形成有向图，筛选时保留所选记录及它们引用的所有记录。这里的图描述交付中的引用结构。业务上的集合成员、关系规则、事务以及跨交付身份由使用者定义。

从 0.1.0 升级到 0.1.1 可以沿用现有接口和有效数据。直接使用 `serde` 解码时，同一条关系中的重复角色名会被拒绝。请从原始输入解码，先转成普通映射可能丢失重复键。不同角色仍可指向同一记录。

第八批源码预览名为 `meros-proto-graph`。迁移时使用 `meros-graph` 和 `meros_graph`。通过 `meros-proto` 读取的程序仍可沿用原接口。

[API documentation](https://docs.rs/meros-graph) · [Repository](https://github.com/MCB-SMART-BOY/meros) · MIT OR Apache-2.0
