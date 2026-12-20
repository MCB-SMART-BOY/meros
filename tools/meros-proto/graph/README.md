# meros-proto-graph

在内存里构造、检查和筛选局部记录图。默认 `no_std + alloc`，禁止 `unsafe`，不依赖 Store 或第三方包。源码预览与 [`meros-proto`](../README.md) 共用独立工作区和锁文件，两包均为 `publish = false`。

## 先检查整张图

应用从可信配置选定 `Profile`，指定约定名、种类、每个角色的唯一目标种类和记录总数上限。调用者负责保证这份配置自身一致。以下片段可以在使用 `alloc` 的程序中执行。

```rust
extern crate alloc;
use alloc::vec;
use meros_proto_graph::{Delivery, Kind, Profile, Record};

let profile = Profile {
    contract: "local/paths/1",
    kinds: &[("path", Kind::Named)],
    max_records: 16,
};
let data = Delivery::new(&profile, vec![Record::Named {
    id: "p".into(),
    kind: "path".into(),
    name: "README.md".into(),
}]);
let view = data.check(&profile).unwrap();
assert_eq!(view.get("p").unwrap().kind(), "path");
let copy = view.select(|row| row.id() == "p");
assert_eq!(copy.records, data.records);
```

`check` 先检查格式、约定和总数，再检查编号是否有效且唯一，最后核对种类、名字和每条引用。失败返回 [`GraphError`](src/lib.rs)，诊断中的编号和角色名借用输入。成功后 `View` 保持对原图的不可变借用。`select` 沿角色引用取闭包，保留原编号和环，不会把相同端点的多个实例合并。两次交付之间的身份、范围、版本和采信条件由应用判断。

总数上限只约束记录条数。构造、索引和复制记录都可能分配内存。最终程序须提供分配器，`GraphError` 不涵盖分配失败。

## 可选功能和检查

- `serde` 为 `Delivery` 和 `Record` 提供序列化与反序列化实现，可单独用于 `no_std + alloc`。外部 JSON 输入使用[主机读写入口](../src/json.rs)检查总字节数、重复键、数值及完整输入。
- `std` 增加 `Delivery::validate`，把 `check` 的错误转换为 `std::io::ErrorKind::InvalidData` 并保留诊断文字。使用 `meros-proto` 时会同时启用两个功能。

从仓库根目录分别验证默认图包、带 `serde` 的图包，以及通过主机库读写的组合。交叉编译要求已安装 `riscv64gc-unknown-none-elf` 目标。这些检查不包含最终固件链接和实板执行。

```sh
cargo test --locked --manifest-path tools/meros-proto/graph/Cargo.toml
cargo check --locked --manifest-path tools/meros-proto/graph/Cargo.toml --target riscv64gc-unknown-none-elf
cargo check --locked --manifest-path tools/meros-proto/graph/Cargo.toml --target riscv64gc-unknown-none-elf --features serde
cargo test --locked --manifest-path tools/meros-proto/Cargo.toml --workspace --all-targets
```
