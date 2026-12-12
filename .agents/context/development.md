# 开发与验证导航

- 根清单是虚拟 workspace，目前唯一成员为 `meros-core`。该包继承 Rust 2024 edition，普通和开发依赖列表均为空。Cargo 自动发现库目标 `meros_core`，入口文件是 `src/lib.rs`。[Workspace 清单](../../Cargo.toml) · [Core 清单](../../crates/meros-core/Cargo.toml) · [库入口](../../crates/meros-core/src/lib.rs)
- 库入口声明模块 `error`、`id`、`object`、`relation`、`schema`、`scope`、`store`、`types`，公开 `MerosError`、`ObjectId`、`RelationId`、`SchemaId`、`ScopeId`、`Provenance`、`Multiplicity`、`RoleSpec`、`RoleTarget`、`SchemaDef`、`ScopeView`、`Store`、`TypeKey`。测试分布在包内 `src/` 各模块的白盒单测与 `tests/` 集成测试（`contracts.rs` 映射验收标准，`set_laws.rs` 穷举集合定律，`state_machine.rs` 种子化状态机对拍参考模型），领域示例在包内 `examples/poc.rs`。根 `tests/`、`examples/` 位于虚拟 workspace 下，Cargo 的包级目标发现从成员包目录开始。以包清单和实际源文件核对新增目标。[Core 清单](../../crates/meros-core/Cargo.toml) · [库入口](../../crates/meros-core/src/lib.rs)
- 从仓库根使用 rustup 管理的 stable Cargo（默认工具链，不加 `+stable` 参数），按变更和受影响调用方选择最小检查。记录准确命令、结果与未覆盖的验收条件。[检查注册表](../checks/registry.toml) · [验证技能](../skills/meros-verify-change/SKILL.md)
