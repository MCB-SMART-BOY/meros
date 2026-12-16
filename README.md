# Meros

> **Status**: Current — 项目前门：定位、快速开始与入口导航。当前范围、下一步与条件性方向以 [Meros Roadmap](docs/roadmap.md) 为唯一权威；完整文档地图与放置规则见 [文档门户](docs/README.md)。

**An Open, Modular Framework for Relational Computing —— 开放、模块化的关系计算体系。**

Meros 把数据、集合、具名关系放进同一个对象身份空间，让「有什么、由什么组成、谁和谁怎么关联」都能用同一套 API 表达与查询。它只提供组织、校验与查询原语，不执行工作流、不调度资源、不调用模型；领域类型完全活在你的代码里，Core 对它们一无所知。

## 当前范围

- **冻结基线**：v0.1 L1 关系语义核已冻结并发布为 `v0.1.0`，详见 [发布说明](docs/releases/v0.1.md) 与 [变更记录](docs/releases/changelog.md)。
- **当前可依赖形态**：本地、单 `Store`、默认内存实现、单写者事务；`Store` 与 `DefaultMerosCore` 为 `!Sync`。CSR v1 是确定性状态快照格式，**不是 WAL，也不是崩溃耐久存储后端**。
- **不包含**：Runtime、Workflow、Agent 编排、事件订阅/推送或分布式能力；这些不是 `v0.1` 的产品承诺。
- **官方用户入口**：[`meros` facade crate](crates/meros/README.md)（`use meros::prelude::*;` + 默认组合），无需先学习全部 18 个 crate；[`meros-core`](crates/meros-core/README.md) 是其下的官方默认组合与兼容 Facade，契约与实现模块可按需替换。产品 Crate 零第三方依赖、`#![forbid(unsafe_code)]`。
- **先看边界**：[操作边界指南](docs/guides/operating-boundaries.md) 在五分钟内说明支持范围、并发模式、恢复边界、错误语义与资源预算。设计的长期依据见 [设计哲学](docs/philosophy.md)，精确语义唯一权威见 [`specs/`](specs/README.md)。

## 30 秒看全貌

三种内容形态共享一套 `ObjectId`（Store 本地单调发放、永不复用）：

- **Data**：注册类型键 + 不透明载荷（一件任务、一份笔记）。
- **Scope**：直接成员的集合，无序、不重复；成员可以是任意种类的对象，包括其他 Scope 与 Relation。
- **Relation**：Schema 契约 + 具名角色绑定 + 来源标记（「这件任务由我负责」「这份笔记支撑那条结论」）；关系本身也是对象，可被其他关系绑定、可进入集合。

最小示例（完整可运行版本见 [`crates/meros/examples/quickstart.rs`](crates/meros/examples/quickstart.rs)）：

```rust
use meros::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Note(&'static str);

fn main() -> Result<(), MerosError> {
    let mut core = MerosCore::builder().build().expect("default composition builds");
    core.store_mut().register_type::<Note>("example.note")?;
    let id = core
        .store_mut()
        .insert(Note("hello"), Provenance::Declared)?;
    assert_eq!(core.store().get::<Note>(id)?, Note("hello"));
    Ok(())
}
```

## 快速开始

使用 rustup 默认的 stable Rust 工具链（edition 2024）；直接运行 Cargo，不固定工具链版本：

```sh
cargo build -p meros                           # 构建官方用户入口
cargo run -p meros --example quickstart        # facade 与 prelude 快速开始
cargo run -p meros --example facade_helpers    # Query/注册 helper/上下文错误/关系替换
cargo test -p meros-core                       # 全部测试
cargo run -p meros-core --example tour         # 问题驱动教程
cargo xtask ci                                 # 完整只读验证入口
```

第一次使用请读 [Getting Started](docs/guides/getting-started.md)，系统学习建模请读 [关系建模教程](docs/guides/relation-modeling.md)，真实组合模式见 [配方集](docs/guides/recipes.md)。

## 文档导航

| 你想…… | 去这里 |
| --- | --- |
| 查看全部文档地图、权威层级、状态标记与放置规则 | [文档门户 docs/README.md](docs/README.md) |
| 判断当前能力、下一步、条件性方向与已验证范围 | [Meros Roadmap](docs/roadmap.md) |
| 5 分钟了解并发、持久化恢复、错误与资源边界 | [操作边界指南](docs/guides/operating-boundaries.md) |
| 理解项目定位、设计前提与长期原则 | [设计哲学](docs/philosophy.md) · [前提与计算思想](docs/guides/concepts.md) |
| 查精确语义契约与不变量 | [`specs/README.md`](specs/README.md)（八份冻结 Core 契约 + 模块标准） |
| 参与构建、验证、替换与发布 | [CONTRIBUTING.md](CONTRIBUTING.md) · [AGENTS.md](AGENTS.md) · [文档门户](docs/README.md) |
| 查看架构、性能、API 摩擦、消费者与发布记录 | [文档门户](docs/README.md) 的工程、架构、消费者与发布章节 |

## 仓库结构

| 路径 | 用途 |
| --- | --- |
| `crates/` | 模块化 Rust 参考实现、契约、默认实现、官方 Facade 与符合性套件 |
| `specs/` | 八份冻结 Core 语义契约与 `specs/<module>/standard.md` 模块标准 |
| `docs/` | 文档门户、指南、工程/架构记录、提案、发布、法律与历史归档 |
| `tools/` | 独立 workspace：Agent Harness 工具与两个 L2 消费者（projection-prototype、evidence-index） |
| `benchmarks/` | 独立研究/基准 workspace（功能等价对照与性能矩阵） |
| `xtask/` | 工程任务编排器；`xtask/tasks.toml` 是唯一任务清单 |
| `.agents/` | 声明式 Agent Harness（可选开发环境） |

根目录只保留项目入口与标准元数据：`README.md`、`CONTRIBUTING.md`、`AGENTS.md`、Cargo 清单与许可证文件。详细文档均在 `docs/` 下，详见 [文档门户](docs/README.md)。

## 许可证与贡献

- **源代码**（`crates/`、`xtask/`、`benchmarks/`、`tools/` 与代码示例）：**MIT OR Apache-2.0**，见 [`LICENSE-MIT`](LICENSE-MIT) 与 [`LICENSE-APACHE`](LICENSE-APACHE)。
- **标准与文档**（`specs/`、`docs/`）：**CC-BY-4.0**，署名 "Meros contributors"，见 [`specs/LICENSE`](specs/LICENSE)。
- **贡献**：提交即同意按对应路径的许可证发布，并使用 `git commit -s` 签署 DCO；流程见 [CONTRIBUTING.md](CONTRIBUTING.md)。
- **名称与官方符合性标识**：不随版权许可自动授予；见 [名称与商标政策](docs/legal/trademark.md)。
