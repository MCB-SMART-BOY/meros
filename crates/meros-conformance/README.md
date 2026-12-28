# meros-conformance

**笔记 A 引用 B 两次，只有第二次带评语。换掉查询引擎后，两次引用还能分别查到吗？** 只保留第一条的引擎也能答对「谁引用了 B」，却漏掉了带评语的那一次。

实现自己的存储、查询、推导或编解码器时，把 `meros-conformance` 加到开发依赖。它通过公开接口检查这些组件的行为。只想在应用里保存和查找引用，可以直接用 [meros](https://docs.rs/meros/0.5.0/meros/)。

下面把同一个查询引擎交给两种存储。测试通过了，为什么报告里还有跳过项？

```text
Store passed ["query_contract_and_error_ordering"]
Store skipped query.indexed
SnapshotStore passed ["query_contract_and_error_ordering"]
SnapshotStore skipped query.indexed
```

套件用两条端点相同的关系模拟两次引用。在两种存储上，按角色查询都返回了两个不同的关系编号。评语是否仍指向第二次引用，留给应用验证。

逐条扫描也能得到相同结果，所以这项测试无法证明引擎用了索引。报告把 `query.indexed` 列为跳过项。

## 在空项目里跑一次

用 rustup 安装最新的 Rust stable（含 Cargo），在 Meros 仓库之外的空目录运行。首次运行需要从 crates.io 下载依赖。

```sh
cargo +stable new --lib --vcs none meros-check
cd meros-check
cargo +stable add --dev libmeros@=0.2.0 meros-conformance@=0.5.0
mkdir tests
```

在 `meros-check` 下新建 `tests/query_contract.rs`，写入以下代码。先用默认的 `IndexedQuery`。内存存储 `Store` 和测试存储 `SnapshotStore` 分别运行同一套检查。

```rust
use libmeros::composition::{IndexedQuery, Store};
use meros_conformance::{SnapshotStore, run_declared_query_conformance as check};

#[test]
fn query_contract() {
    let required = ["query_contract_and_error_ordering"];
    for (backend, report) in [
        ("Store", check::<Store, IndexedQuery>()),
        ("SnapshotStore", check::<SnapshotStore, IndexedQuery>()),
    ] {
        println!("{backend} passed {:?}", report.passed);
        assert!(report.passed_all(&required), "{report:?}");
        for skip in &report.skipped {
            println!("{backend} skipped {}", skip.name);
            assert_eq!(skip.name, "query.indexed", "{skip}");
        }
    }
}
```

留在 `meros-check` 中运行。测试应通过，输出里会出现页首四行。

```sh
cargo +stable test --test query_contract -- --show-output
```

## 让测试抓住一次漏验

把第二行里的 `run_declared_query_conformance` 改成 `run_query_conformance`，保留 `as check`，重跑上面的命令。这次会看到 `Store skipped query.capability`，随后最后一条断言失败。

两个入口都检查查询结果和报错顺序，`passed_all` 仍然通过。但 `run_query_conformance` 没有检查引擎的能力声明，而示例只允许跳过索引使用情况的验证。把函数名改回 `run_declared_query_conformance` 再运行，两个后端都应通过。

## 换成你的实现

把测试中导入的 `IndexedQuery` 和两处调用里的类型换成你的查询引擎。引擎需要实现 `Default`、声明 `query.base` 的 `CapabilityProvider` 和每个目标存储上的 `QueryEngine<S>`。可对照只声明基础能力的 [ScanQuery](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/benchmarks/meros-equivalent-control/examples/route_evidence/scan.rs)。

- [选择套件、排查失败、从 0.4 迁移](VERIFY.md)涵盖存储、事务、查询、推导和编解码器，也说明如何复跑源码与解压包的测试。
- [查公开 API](https://docs.rs/meros-conformance/0.5.0/meros_conformance/)或核对 [Meros Conformance Standard 1.0](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/specs/conformance/standard.md) 的 `conformance.store` 和 `conformance.module`。
- [了解为什么保留每次引用的身份](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/philosophy.md) · [贡献指南与 DCO 签署](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/CONTRIBUTING.md#licensing-and-contributions) · [版本变化](CHANGELOG.md)
