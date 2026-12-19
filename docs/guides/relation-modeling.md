# 关系建模教程

一篇计划原先引用草稿，现在要改成引用定稿。我们要能找出谁引用了草稿，还要保证修改失败时旧引用仍然存在。下面用 `meros 0.3.1` 做一次完整替换。

## 1. 先决定：什么放进实体，什么放进关系

| 信息 | 放在哪里 | 理由 |
| --- | --- | --- |
| 标题、正文 | `Note` 的字段 | 读取或更新一篇笔记时一起处理 |
| 本周选读 | `Scope` 的成员 | 只需要集合、交集、差集 |
| 哪篇笔记引用了哪篇 | `Relation` 的 `source` 和 `target` 角色 | 两端都需要按身份查询 |
| 谁核实过这次引用 | 另一条关系，角色指向原关系 | 被核实的对象是本次引用，替换它会影响核实记录 |

## 2. Schema、角色、RoleTarget 与 Multiplicity

先决定**一条实例代表的事实**。若每条链接各自有行号和来源，适合每条存一对 `source` 和 `target`。若一组引用需要一起被核实，可以用一个源和多个目标。本页采用后一种约定。

| 想约束什么 | `RoleTarget` |
| --- | --- |
| 已注册类型的对象 | `Data(TypeKey)` |
| 集合或关系 | `AnyScope` 或 `AnyRelation` |
| 指定 Schema 下的关系 | `RelationOf(SchemaId)`，先注册被引用的 Schema |
| 任意对象 | `Any` |

每种角色的基数按**单条关系**计算。`ExactlyOne` 为 1，`AtMostOne` 为 0 或 1，`OneOrMore` 至少 1，`ZeroOrMore` 可空。同一个角色重复绑定同一对象会报 `DuplicateBinding`。两个不同角色可以指向同一对象，要禁止自引须加业务校验。

## 3. 建模步骤（推荐顺序）

1. 先写出要查的问题，根据查询方向命名角色。反查可以直接用同一条关系。
2. 注册类型和 Schema，按角色插入绑定。要改变已注册的契约，请选新键并明确如何迁移旧实例。
3. 写两条断言，分别验证反向查询和替换后的身份。另测一笔不满足基数的变更，确认旧关系不会丢失。

<a id="4-完整建模示例概念-sketch"></a>
## 4. 完整建模示例

按[入门指南](getting-started.md)新建项目，将下面的程序放入 `src/main.rs`。执行 `cargo run` 应输出 `计划 引用 定稿`。

```rust
use meros::prelude::*;

#[derive(Clone)]
struct Note(&'static str);

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    store.register_type::<Note>("note")?;
    let note = RoleTarget::Data(TypeKey::from("note"));
    let schema = SchemaBuilder::new("links")
        .exactly_one("source", note.clone())
        .one_or_more("target", note);
    register_schema(&mut store, &schema)?;

    let a = store.insert(Note("计划"), Provenance::Declared)?;
    let b = store.insert(Note("草稿"), Provenance::Declared)?;
    let c = store.insert(Note("定稿"), Provenance::Declared)?;
    let old = store.insert_relation(
        "links", &[("source", a), ("target", b)], Provenance::Declared,
    )?;

    let q = Query::new(&store);
    assert!(q.involving_role("links", "target", b)?.eq([old.object_id()]));
    assert_eq!(q.binding_pair(old.object_id(), "source", "target")?, Some((a, b)));

    let replacements = [vec![("source".into(), a), ("target".into(), c)]];
    let ids = replace_relations_involving(
        &mut store, "links", "source", a, &replacements, Provenance::Declared,
    )?;
    assert_ne!(ids[0], old);
    let q = Query::new(&store);
    assert!(!q.exists(old.object_id()));
    assert_eq!(q.binding_pair(ids[0].object_id(), "source", "target")?, Some((a, c)));
    println!("{} 引用 {}", q.get::<Note>(a)?.0, q.get::<Note>(c)?.0);
    Ok(())
}
```

## 5. Query facade、批量读取、上下文错误与关系替换

### Query facade 与批量读取

`Query::new(&store)` 可以借用 `StoreRead`，包括 `Store` 与 `BoundStore`。把需要保留的 ID 收集好，结束读取借用，再开始更新。

| 情况 | 使用方法 |
| --- | --- |
| 查一类关系或按角色筛选 | `relations_of` 或 `involving_role`，迭代结果是关系实例的 ID |
| 只要恰好两个不同角色的实例 | `binding_pair` 按指定顺序返回角色对。额外绑定、重复角色或形状不匹配返回 `Ok(None)`，查找错误仍会返回 `Err` |
| 需要全部目标 | `bindings_of` 返回角色和值，按角色筛选。上面的 Schema 允许多个目标，一旦增添第二个目标就要改用此方法 |
| 多项读取要求全部成功 | `get_many::<Note>` 保持传入顺序，遇到错误即返回 |
| 需要展示部分成功 | `get_many_each::<Note>` 为每个位置保留独立的 `Result` |

### 上下文错误（`ContextualError`）

导入文件时用 `ResultContext` 提供的 `.with_context(|| format!("{path}:{line}"))`，只在失败时构造位置。`MerosContextError` 保留原始 `MerosError`，调用 `into_source()` 后仍可按错误变体处理。

### 关系替换便利 helper（facade convenience）

`replace_relations_involving` 在一笔事务里删除**所有**匹配指定 Schema、角色和对象的旧实例，再逐条插入你传入的新实例。每个内部向量代表一条完整关系。外层传空切片会清空匹配项。

**特别注意**，筛选条件只约束要删除的旧实例。新实例由调用方指定，若要求始终引用同一个源，构造参数时就要固定它。任何旧实例仍被其他对象引用，或新绑定不合法，都会让整笔事务回滚。成功会分配新的关系 ID。

### 保留未变的链接

[`BinaryRelation` 示例](../../crates/meros/src/relations/reconcile.rs)适用于独占管理的二元集合。两个角色各绑定一次，来源与目标之间至多一条同类关系，来源标记一致。从 B、C 改为 B、D 时，只删除指向 C 的关系并插入指向 D 的关系。B 的关系 ID 保持不变。重复目标、已有平行边和来源标记不符都会报错。合法的平行证明应各自保留身份，使用普通关系操作。

1. 先将业务键映射到同一 Store 中的 ID。调用 `commit(&mut store, |tx| links.reconcile(tx, source, targets))`。传空列表清空。对同一来源有多份声明时，`reconcile_batch` 只处理最后一份。省略的来源不变。将错误传出事务闭包。
2. 需要同时删除互相引用的对象时，先在同一视图 `diff`，收集完整删除集合，交给支持联合删除的后端。[evidence-index](../../tools/evidence-index/README.md) 还需查找指向被删文档的链接。普通逐条删除仍受引用保护。
3. 提交后从 `receipt.value.removed` 和 `added` 读取关系 ID 和两端。`support_deltas(|edge| Some(edge.target))` 统计每个目标的净变化。用匹配基线的计数调用 `after`，从正数到零才撤回存在性。返回 `None` 时重建。键的净变化为零也可能有关系身份变化。
4. 只在成功提交后发布。`ChangeWindow::since` 对当前游标返回空迭代，对过期或未知游标返回 `None`。重启、回退或切换分区要更换版本世代，旧读者重新读取快照。窗口按批次数限制，保留成本随批次大小变化。

## 6. 哪些约束留在 L2，而不是 Schema/Core

全图无环、每篇笔记只有一组当前引用、行号是否仍对应原文、权限和外部文件发布均由应用决定。若一批修改还需更新载荷、移动成员或重建核实记录，可在 `commit` 中组合 `reconcile` 与这些操作。`replace_relations_involving` 自己开启事务。

| 约束 | Core 的保证 | 应用选择 |
| --- | --- | --- |
| 全图无环 | 校验角色绑定与个数 | 通过拓扑排序或反向搜索判断能否插入新依赖，见[投影原型](../../tools/projection-prototype/README.md) |
| 业务唯一性 | 每个实例有独立身份 | 在事务内核对旧绑定。若缓存了业务键到 ID 的映射，提交后再发布缓存 |
| **动态计算 / 规则维护** | 仅支持显式 `Transitive` 闭包，无撤回/无 TMS；Dynamic Scope 闭包不可持久化 | 临时计算用只读查询/filter 组合；需要可持久化谓词时按 Roadmap Conditional 走 Stage A，不引入通用 DSL |

## 7. 常见陷阱与检查清单

在仓库根目录运行[完整示例](../../crates/meros/examples/facade_helpers.rs)，核对无效绑定回滚、清空、批量读取和 `BoundStore` 的行为。

```sh
cargo run --locked -p meros --example facade_helpers
```

继续阅读[配方集](recipes.md)、[操作边界](operating-boundaries.md)和[实际应用反馈](../engineering/api-friction.md)。角色、来源与推导的正式约定见[关系语义](../../specs/relation-semantics.md)与[来源和推导](../../specs/provenance-and-derivation.md)。
