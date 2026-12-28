# 替换组件后，怎样确认调用到了它？

[笔记示例](README.md)直接操作 `Store`。如果你换了查询引擎，却仍然从 `Store` 读笔记，即使结果正确，也没有测试到新引擎。要验证替换效果，先从 `MerosCore::builder()` 选定组件，调用 `build()`，再经返回的 `core` 执行操作。

## 先选调用入口

| 要换什么 | 不指定时使用 | 从哪里调用 |
| --- | --- | --- |
| 存储 `store` | `Store` | 从 `core.store()` 读取，在 `core.transaction(...)` 中写入。事务由所选存储提供 |
| 查询 `query` | `IndexedQuery` | 调用 `core.relations_of(...)` 或 `core.objects_of_type(...)`。直接用 `core.store()` 构造查询会绕过所选引擎 |
| 推导 `derivation` | `TransitiveDeriver` | 调用 `core.derive()`。显式指定引擎时，写入前会检查计划是否给出完整闭包 |
| 快照编解码 `codec` | `CsrCodec` | 用 `core.into_parts()` 取出存储与编解码器，交给 `ModularBoundStore::bind_with_codec(id, store, codec)`。改用 `DefaultBoundStore` 会选回默认组合 |

Rust 编译器检查组件是否实现所需的接口。`build()` 再检查标准名、版本字符串 `"1.0"` 和声明的能力，声明不符返回 `BuildError`。组装通过后，还要用[一致性测试](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros-conformance/README.md)验证行为。[兼容矩阵](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/architecture/compatibility.md)列出必需和可选能力。

## 用一次失败对照两种存储

在 [Meros v0.5.0 完整源码](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0)的根目录运行，那里应有 `crates/meros/examples/modular_architecture.rs`。练习项目和单独的 `meros-core` 包都不含这个示例。

```sh
cargo +stable run --locked -q -p meros --example modular_architecture
```

```text
default: revision=6 objects=2 scope_members=1 relation=4
custom-store: revision=6 objects=2 scope_members=1 relation=4
```

[示例代码](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros/examples/modular_architecture.rs)在事务里插入第三条笔记，加入集合，建立链接，最后主动返回错误。默认存储撤销了修改，替换存储恢复了保存的副本。两边都只剩两条笔记、一个集合成员和原有的一条链接。`4` 是链接编号。代码还核对了回滚前后的修订号。

再用[笔记示例](README.md)检查写入本身失败的情形。删除仍被项目文件夹引用的笔记会中止事务。即使闭包后来返回别的错误，调用方仍收到第一次写入错误。结束该事务，重新读取后再决定下一步。回滚还原记录和修订号，已发出的编号不会再分配。

## 从 meros-core 0.5 升级时核对这些类型

`meros-core 0.6` 重新导出 [`libmeros::composition`](https://docs.rs/libmeros/0.2.0/libmeros/composition/) 的接口，已有的导入名可以保留。若要逐个迁到 `libmeros 0.2`，先按[示例](README.md)确认 Cargo 只解析到一份底层库。

| 保留原导入名 | 直接使用底层库 |
| --- | --- |
| `meros_core::Store` | `libmeros::Store` |
| `meros_core::DefaultMerosCore` | `libmeros::composition::DefaultMerosCore` |
| `meros_core::DefaultBoundStore` | `libmeros::BoundStore` |
| `meros_core::GenericBoundStore<S, C>` | `libmeros::composition::ModularBoundStore<S, C>` |

处理失败时，匹配错误变体和字段，再按读者权限选择可展示的内容。原始诊断、模式键和编号可能涉及其他用户的数据。

| 操作 | 检查哪些证据 |
| --- | --- |
| 给角色绑定对象 | `TypeMismatch` 带有期望的 `RoleTarget` 和观察到的 `ActualType`。`MultiplicityViolation` 给出模式、角色、所需的 `Multiplicity` 与实际数量 |
| 声明规则 | 从 `IncompatibleAnnotation` 的 `AnnotationReason` 区分原因。被拒绝的声明不会覆盖原规则 |
| 推导关系 | `InvalidDerivationPlan` 指明阶段、原因和可选的产物下标，从 0 开始。`MissingEdge` 给出缺边的模式和端点。`SchemaOrder` 定位到挡住预期模式的第一项，并给出实际模式 |
| 恢复快照 | `CodecError::Semantic` 通过 `core::error::Error::source` 暴露原 `MerosError`。恢复失败时不会返回部分恢复的 `Store`。CSR 格式未变，仍应保留原始字节并在副本上验证 |

只想应用部分推导结果时，先确认事务读到的状态与生成计划时一致，再调用 `apply_derivation_plan`。自定义存储要实现 `TransactionWrite::insert_derived_relation_at`，记录首个写入错误时同时保留传入的产物下标。直接调用 `insert_derived_relation` 时没有批次下标，传入的是 `None`。详见 [libmeros 0.2 的迁移说明](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/docs/migration.md)。

## 验证单独解包的库

从[发行附件](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0)下载并解压 `meros-core-0.6.0.crate`，进入含 `Cargo.toml` 和 `examples/tour.rs` 的目录。已有完整源码时也可以留在仓库根目录。首次编译需要下载依赖。

```sh
cargo +stable test --locked -p meros-core --doc
cargo +stable test --locked -p meros-core --test codec_file_recovery
cargo +stable run --locked -p meros-core --example tour
```

恢复测试启动子进程，用 `libmeros` 打开快照，核对回滚前已发出的编号不会再次使用。校园示例第 7 步把两项任务放进同一条指派，违反角色的数量约束，整批导入回滚。最后一行应为 `tour: all stages consistent`。

要验证 `no_std` 默认组合，先用 Rustup 安装 `riscv64gc-unknown-none-elf` 目标，再在同一目录运行下列命令。

```sh
cargo +stable build --locked --lib -p meros-core --target riscv64gc-unknown-none-elf
```

这一步只编译库。默认组件依赖 `alloc` 和指针宽度的原子操作。裸机应用还要提供分配器、panic 处理和启动代码。替换组件后要重新核对目标平台要求。
