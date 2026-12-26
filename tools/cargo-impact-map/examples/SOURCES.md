# 样本来源与复现

这些样本来自 [cargo-deny](https://crates.io/crates/cargo-deny) 的六个连续发布件和 [cargo-binutils](https://crates.io/crates/cargo-binutils/0.4.0)。采集主机为 Linux AArch64，Rust 和 Cargo 均为 1.100.1。每个工程都使用发布件自带的锁文件、默认特性和原始清单。没有运行上游包提供的工具。每版 cargo-deny 同时保留未过滤和 `aarch64-unknown-linux-gnu` 两份解析结果。cargo-binutils 单独作为旧版导入与查询对照。

[Rust 采集器](compact.rs)要求这些样本只有一个本地根包，所有其他包的来源均为 crates.io。它保留 `packages[]` 的 `id/name/version` 与 `resolve.nodes[]` 的 `id/dependencies/deps`，替换所有 Cargo 源编号并排序。样本不含项目路径、作者或上游源码。`diff` 收到的快照本身无法重查来源，因此需要在采集时核实这一前提。

## 从发布件重新采集

在应用根目录执行。需要 Bash、curl、tar、sha256sum、Cargo 和稳定版 Rust。下列命令先核对七个发布件的 SHA-256，再解压。Cargo 可能需要从注册表下载锁定版本。采集器直接调用 Cargo，逐份比较脱敏后字节，不将原始元数据写入工程。

```bash
set -eo pipefail
work="$(mktemp -d)"
names=(cargo-deny-0.20.2 cargo-deny-0.21.0 cargo-deny-0.22.{0,1,2,3} cargo-binutils-0.4.0)
for name in "${names[@]}"; do
    crate=${name%-*}
    curl -fsSL --retry 3 "https://static.crates.io/crates/$crate/$name.crate" -o "$work/$name.crate"
done
(
    cd "$work"
    sha256sum -c - <<'SUMS'
e528dfcbe739af7ce37a77d3d6df1b29dd6887b1c701d888820c0f16b864f737  cargo-deny-0.20.2.crate
1f157ad008ab03dc465a9c255fa4caff59f3d7f86f005cb34f401142d1b269b5  cargo-deny-0.21.0.crate
8372c38eace236d1fa34511ae7eb2ce28595cc50be63430d0bea8a833ad51446  cargo-deny-0.22.0.crate
edbd1206c2bdbeba6834a4d3aad82b6be826a9d13d5640b59cfcca73e0bb8365  cargo-deny-0.22.1.crate
6ef2a6eee946dfa9dc44116568fd24130418e314c8b42b0a4cccd36425ee6121  cargo-deny-0.22.2.crate
39c10a2c29076ff15e0d74433ec96de99e81b24b8d96d1d45dd9cea2b6cfd506  cargo-deny-0.22.3.crate
1656b16634e00e0b9f55bebc83f2c6f021cead99cb08aec52a7b9395563674b8  cargo-binutils-0.4.0.crate
SUMS
    for name in "${names[@]}"; do tar -xzf "$name.crate"; done
)
cargo run --locked --example compact -- --check "$work"
```

若只需脱敏一份完整解析结果，可执行 `cargo run --locked --example compact < raw.json > sample.json`。只有在确认包名、别名和平台条件均可公开后才能分享文件。

`cargo-deny.map.json` 为 0.22.3 的未过滤交付。`getrandom-impact.json` 是从这份交付选出的反向子图。若只希望复核单次查询和跨版差异，直接使用 [README](../README.md) 中的命令即可，无需下载上游工程。

## 原始源码归档

Wave11 保留了 Wave10 的 3 份输入、完整快照和子图。本版保留 Wave11 的 13 份输入、快照、子图及 JSON 复核记录。原始程序、采集脚本和 SQLite 独立对照可以在以下源码 ZIP 中查阅。

| 源码 | SHA-256 |
| --- | --- |
| [Wave10 0.1.0](https://github.com/MCB-SMART-BOY/meros/releases/download/meros-preview-wave10/cargo-impact-map-0.1.0.zip) | `e229c64c4d7ec9a39aad4728b750e648860a54e2fd92892d2fca8e9ded15a3d8` |
| [Wave11 0.2.0](https://github.com/MCB-SMART-BOY/meros/releases/download/meros-preview-wave11/cargo-impact-map-0.2.0.zip) | `9eb194d6171157870d4b7fdfe2878b15276b5317a8cdbe7f76bdcea61a3c9f17` |
