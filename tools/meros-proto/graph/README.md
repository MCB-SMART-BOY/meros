# meros-graph

Two citations connect the same documents. A reviewer checked only the second one. How do you send the reviewed citation and its evidence without silently substituting the first?

`meros-graph` gives each relation its own local ID. You can check an entire delivery, follow named roles to a specific relation and copy just the records reachable from selected roots. The library uses `no_std` with `alloc`, forbids unsafe Rust and has no dependencies by default.

```toml
[dependencies]
meros-graph = "0.2.0"
```

## Select the reviewed citation

The application defines a trusted `Profile`. Each entry in a relation kind specifies a required role and the kind of record it must point to. Here both `r1` and `r2` cite document `B` from `A`. The review's `subject` points to the occurrence `r2`.

```rust
use meros_graph::{Delivery, Kind, Profile, Record};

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
let citation = |id: &str| Record::Relation {
    id: id.into(), kind: "citation".into(),
    roles: [("source".into(), "A".into()), ("target".into(), "B".into())].into(),
};
let delivery = Delivery::new(&profile, vec![
    document("A", "Cache design"), document("B", "Load test"),
    citation("r1"), citation("r2"),
    Record::Relation {
        id: "v1".into(), kind: "review".into(),
        roles: [("subject".into(), "r2".into())].into(),
    },
]);

let view = delivery.check(&profile).unwrap();
let subject = view.get("v1").unwrap().role("subject").unwrap();
let copy = view.select(|record| record.id() == subject);
assert!(copy.records.iter().map(Record::id).eq(["A", "B", "r2"]));
```

Select `v1` itself to include the review. Selecting only `B` returns just the document. Selection follows outgoing roles, so it never adds the citations that point back to `B`. The borrowed `View` keeps the input immutable while you traverse it. The returned `Delivery` owns its records.

## Explain why a record was included

Run the [review_path example](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/tools/meros-proto/graph/examples/review_path.rs) from the unpacked crate directory or from `tools/meros-proto/graph` in the repository. This host example uses the default library features.

```sh
cargo +stable run --locked --example review_path
cargo +stable test --locked --example review_path
```

The example selects both reviews, their author `P`, report `E` and the reviewed citation with its two documents. It then traces why the load test `B` accompanies review `v1`.

```text
retained = A B E P r2 v1 v2
v1 --subject--> r2 --target--> B
```

`View::select` queues each reachable ID at most once and emits records in ascending ID order. This works for cycles and shared targets. For a single explanation, the example runs a breadth-first search on the same view. It remembers the first incoming role for each visited ID and walks back from the destination to recover one shortest path. This path explains reachability. The application still decides who may see the records and whether the evidence is sufficient.

## Handle a rejected delivery

A broken reference anywhere in the input blocks the view, even if you planned to exclude that record. The validator checks the wire identifier, contract and record limit, then indexes all IDs before checking individual records in input order. This permits forward references. Handle the first failure directly.

```rust
use meros_graph::{Delivery, GraphError, Kind, Profile, Record, RecordError};

let profile = Profile {
    contract: "example/links/1",
    kinds: &[("link", Kind::Relation(&[("next", "link")]))],
    max_records: 4,
};
let input = Delivery::new(&profile, vec![Record::Relation {
    id: "a".into(), kind: "link".into(),
    roles: [("next".into(), "b".into())].into(),
}]);
let error = input.check(&profile).err().unwrap();
drop(input);
assert!(matches!(error, GraphError::Record {
    record_index: 0, id,
    reason: RecordError::MissingTarget { role: "next", target: Some(target), .. },
} if &*id == "a" && &*target == "b"));
```

| Reason | What to check |
| --- | --- |
| `MissingRole` | Add the missing binding declared in the profile. |
| `UnknownRole` | Check the key at `role_index` in sorted key order. |
| `MissingTarget` | Include the referenced record or correct the local ID. |
| `WrongTargetKind` | Choose an existing record of the expected kind. |

**Upgrading from 0.1.1.** `GraphError` now owns its data. Remove the lifetime parameter and match `GraphError::Record { record_index, id, reason }` for a well-formed ID. `InvalidId` carries the position alone. Indices start at zero in the original records array. Human messages count from one. The experimental `meros-trial/1` format is unchanged.

## Choose the input boundary

- **In memory.** IDs contain 1–32 ASCII letters, digits, underscores or hyphens and are unique within one delivery. Names must be nonempty. Keep kind names unique and declare each role once per relation kind. Embedders provide an allocator. The record limit applies after decoding, so enforce a byte budget before parsing. Allocation failure is outside `GraphError`.
- **`serde`.** Decode directly to `Delivery` with a decoder that preserves every map entry. An intermediate map may already have overwritten duplicate role names. Errors serialize with a `code` tag and, for record failures, a nested `reason`. Unrecognized role names, unverified actual kinds, malformed IDs and display names are omitted. Share diagnostics only where local IDs and profile labels may be disclosed.
- **`std`.** `Delivery::validate` stores the original `GraphError` inside an `InvalidData` I/O error. Recover it with `err.get_ref().and_then(|e| e.downcast_ref::<GraphError>())`. For a record failure, `std::error::Error::source(&err)` exposes the `RecordError`. Enabling `std` and `serde` together is optional.

## 用评审记录核对引用

上面的 `review_path` 示例使用两次评审、同一份报告和两条端点相同的引用。评审 `v1` 的 `subject` 是 `r2`，沿它的 `target` 找到压测记录 `B`。单独选中 `B` 时，引用它的关系不会自动加入。即使不打算交付 `r1`，它的目标缺失也会使整份输入校验失败。局部编号只在当前交付内有意义。

要通过标准输入和输出处理同一组数据，请看 [meros-proto 的有界 JSON 读写](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/tools/meros-proto/README.md)。要按依赖的反方向找调用方，请看 [cargo-impact-map](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/tools/cargo-impact-map/README.md) 如何在校验后建立应用自己的反向索引。

[API documentation](https://docs.rs/meros-graph/0.2.0/meros_graph/) · [Changelog](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/tools/meros-proto/graph/CHANGELOG.md) · MIT OR Apache-2.0
