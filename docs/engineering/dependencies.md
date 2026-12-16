# 工程依赖纪律

> **Status**: Current — 当前工程依赖约束；路线与范围见 [Meros Roadmap](../roadmap.md)。
>
> **定位**：区分 `meros-core` 的零依赖语义核与独立应用/工具的成熟库使用边界。属于当前工程约束（见[设计哲学](../philosophy.md)），不改变任何冻结语义契约；`specs/` 仍是 Core 行为唯一权威。

## 工具链与脚本语言纪律

- 直接使用 rustup 默认的 Rust 工具链与 Cargo，不固定 Rust 版本，也不添加额外工具链参数；仓库不维护工具链版本配置文件或版本元数据字段。
- 纯 Rust 项目优先使用 `xtask` 等 Rust 原生工程任务与工具；不引入其他脚本语言文件，除非先说明必要性并取得维护者明确同意。

## 三个目标分开表述

- **纯 Rust**：整个项目可以使用 Rust 实现；这不是「不依赖任何 crate」。
- **零外部运行时**：`meros-core` 不引入异步运行时、网络、数据库或脚本运行时。
- **零第三方外部依赖**：`meros-core` 的普通/开发依赖不引入第三方外部库（仅依赖 Meros 内部契约与默认实现 Crate；无外部 dev-dependencies）；独立应用、工具与 CI 辅助程序可以使用成熟 Rust crate，不反向给 Core 增加外部依赖。

## 分层依赖策略

| 层面 | 依赖策略 |
| --- | --- |
| `meros-core` | 零第三方外部依赖（依赖仅限 Meros 内部 Crate，开发依赖为空）、`#![forbid(unsafe_code)]`；Core 语义只用 `std` |
| Codec 核心语义 | Rust 原生、显式版本化 CSR；不依赖具体序列化库或存储后端 |
| 独立应用与工具 | 可以使用成熟 Rust crate（如 `serde_json`、`toml`）与标准库；通过 `meros-core` 的公开 API / Codec 交互 |
| JSON / TOML | 新工具与消费者优先复用成熟解析器；不新写通用子集解析器 |
| 程序语法分析 | 按实际需要复用成熟解析设施；不为了演示重复实现编译器/解析器 |
| 网络与数据库 | 不重复实现成熟基础设施；不在 Core 内引入；边界与后端由独立机制/上层负责 |

## 与现有代码的关系

- 外部消费者 `meros-repo-index`（已移出主仓库）使用 `serde_json` 与 `toml` 解析外部 `cargo metadata`；根 workspace 中的模块化契约/语义/默认实现 Crate 保持零第三方外部依赖，`xtask` 可使用 `serde`/`toml`，独立基准与 UAH 工具各自管理依赖。
- 三个 M-009 PoC 与 `plain_baseline.rs` 已归档到 `docs/archive/pocs/`，**不再扩展**；其中历史遗留的 std-only 子集解析代码仅作为原型历史保留，不代表新工具应重复实现 JSON/TOML/语法解析。
- 新代码评审时须区分业务数据、验收/测试代码与框架接入样板；不因原型中的解析样板扩大 Core 依赖或抽象。
