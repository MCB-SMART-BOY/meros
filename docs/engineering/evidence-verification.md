# 第二批重构验收 · 七个可移植库和一份独立的测试清单

**把一个快照测试移出编译后，六个 Cargo 命令仍成功。** 新增的 [`meros-evidence`](../../tools/meros-evidence/README.md) 对照运行前已经确定的 73 项清单，列出少掉的那个名字，阻止本轮验证通过。把测试恢复为显式忽略，程序能区分这两种情况。

[真实执行](#live) · [复制工作树的反例](#roots) · [三轮回放](#replay) · [七包构建](#portable) · [注册表代价](#cost) · [怎样复查](#verify)

**后续进展。** [第三批](obligation-audit.md#live)沿用这份测试清单和回执，把执行结果与真实规范、文档索引及输入版本一起核对。73 项全部通过时，45 项登记义务中有 43 项得到支持，另 2 项的对应测试在这 73 项之外。

<a id="live"></a>

## 工程验证实际检查了什么？

[`verify-evidence` 任务](../../xtask/tasks.toml)已进入 `cargo xtask verify` 的主机检查，在整个工作区的全特性测试之前执行。它另用普通主机配置运行六个集成目标。`meros-core` 的 `contracts`、`derivation`、`derivation_reference`、`provenance` 和 `snapshot_composition` 分别计划 23、27、8、6、8 项，`xtask` 的 `release_metadata` 计划 1 项。

[固定清单](../../tools/meros-evidence/cases.json)逐项匹配第三和第四轮保存的目录。它列出包名、集成目标、源码路径和完整测试名。工具按当前 Cargo 元数据核对前三项，执行后从具名行读取第四项。采集结果用 [`meros-proto`](../../tools/meros-proto/README.md) 交付，在字节边界重新读回，按四个名字和清单核对。基线共 160 条图记录，包括 2 个包名、6 个目标、6 个路径、73 个测试名和 73 条通过关系。

| 当前源码或隔离副本 | 通过 | 其余观察 | 计划完成 | 全部通过 | `check` 退出码 |
| --- | ---: | --- | --- | --- | ---: |
| 正常执行 | 73 | 无 | 是 | 是 | 0 |
| 用 `#[cfg(any())]` 移除 `c070` | 72 | 缺少 1 项 | 否 | 否 | 2 |
| 把同一项改为 `#[ignore]` | 72 | 忽略 1 项 | 否 | 否 | 2 |
| 副本的 MIT 许可文本损坏 | 72 | `c073` 失败 | 是 | 否 | 2 |
| 恢复执行全部测试 | 73 | 无 | 是 | 是 | 0 |

`c070` 是 [`role_join_acceptance_on_snapshot_anchored_streams`](../../crates/meros-core/tests/snapshot_composition.rs#L283)。漏跑时 `cargo xtask run verify-evidence` 随子命令失败，给出完整缺失键。删除两份临时源码及其测试构建目录后，独立读者仍能从基线交付文件得到相同判断。不同运行名被拒绝。

**清单的边界。** 73 项是一份可逐项复查的选择。它不代表整个工程的测试数量或规范覆盖率。`capture` 可以交付包含失败的有效报告。离线 `check` 核对运行名和计划，无法认证数据来源、还原没有交付的日志或保证今天的源码仍相同。受信任的本地 `verify` 只使用本次采集的字节。采集失败时停止，不把截断的上游输出当作一次完整执行。

<a id="roots"></a>

## 同名用例也可能检查错了目录

[第二轮曾发现](test-result-gaps.md#roots)，共用构建目录时，发布信息检查会回到编译时的工作树。本轮先把测试构建放进每个工作树自己的 `target/meros-evidence`，随后复现了另一条路径。

1. 在完整副本 A 构建并运行。连同构建目录一起复制到 B，破坏 B 的 `LICENSE-MIT`，保留 A。
2. 原先使用编译时 `CARGO_MANIFEST_DIR` 的测试仍读 A，B 的验证误报 73 项通过。
3. [发布信息测试](../../xtask/tests/release_metadata.rs#L134-L146)改从 Cargo 执行测试时的 `xtask` 目录找到仓库根。重复上述复制后，B 返回 72 项通过、1 项失败，准确指出许可证检查。A 仍通过。

该修复覆盖这一个读取路径。使用其他共享构建产物时仍需单独验证来源。采集器同时移除了子进程继承的 `RUST_TEST_NOCAPTURE`，避免普通打印干扰逐行读取。具名行、汇总、结束时间格式或进程状态不符时拒绝交付。

<a id="replay"></a>

## 历史材料与当前执行分开验收

[首批](reference-handoff.md#replay)在实验读者的副本里改了四处文件解码。本轮把正式构建的 `meros-evidence` 可执行文件作为第三个读者加入。保留封存的 Rust、SQLite、独立预期和原有断言。按清单校验文件后只在临时副本追加调用，第四轮的 `ChangeWindow` 探针指向当前源码。

| 封存材料 | 现在实际执行的程序 | 对照结果 |
| --- | --- | --- |
| [第二轮](test-result-gaps.md#results) | [`gaps`](../../tools/meros-evidence/src/gaps.rs) | 16 组场景一致，拒绝 16 组无效输入。核对完整报告缺项与不完整报告未知 |
| [第三轮](batch-replay.md#evidence) | [`batch`](../../tools/meros-evidence/src/batch.rs) | 24 组场景、173 次单条遗漏、64 组乱序重复一致，拒绝 24 组。比较每次尝试的明细和当前选用结果 |
| [第四轮](plan-replay.md#evidence) | [`plan`](../../tools/meros-evidence/src/plan.rs) | 419 次有效比对一致，拒绝 26 次。计划缺尾或换代时保留截至本地修订的结论，当前未知 |

再用固定种子 5741 生成 600 组独立输入。批次组 244 组有效、56 组应拒绝，计划组 205 组有效、95 组应拒绝。判定与原 SQLite 读者一致。这些数值统计模拟输入，不能相加作为实际执行的测试数量。

**用新观察再做一次交付。** 实验程序从当次 73 项回执的具名角色独立还原测试身份，另行提供调度检查点和计划时点。把 73 条结果和 6 个结束事件倒序交付，仍全部通过。全部交付两遍，报告 79 条重复。只丢失 `contracts` 的一条结果，整批 23 项等待。对同一组回执，分别给出无时点、同代同修订、同代多一条未收到的修订及换代答复，依次得到 `as_of`、`confirmed`、`gap`、`reset`。仅第二次给出非空的 `current`。这里模拟了调度，工程主机验证本身没有重试或远程计划服务。

**两个工具实际共享了什么？** 文档索引与测试采集都使用有界读写、局部编号、角色目标检查和引用完整性。索引保留[路径与断链规则](../../tools/evidence-index/src/handoff.rs)，证据工具另有[测试观察图](../../tools/meros-evidence/src/receipt.rs)和三套历史输入规则。当前图没有覆盖历史格式中所有的计划语义。没有删去重试、取消或恢复规则，也没有测得整体维护成本下降。两个仓库内的工具足以检验复用，尚不足以承诺跨产品协议。

<a id="portable"></a>

## 五个语义包怎样接到首批两个包上？

按普通依赖从 [`meros-provenance`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/semantics/meros-provenance/README.md) 开始，其后是 [`meros-object`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/semantics/meros-object/README.md)。从这里分出两支。一支经过 [`meros-schema`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/semantics/meros-schema/README.md) 到 [`meros-relation`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/semantics/meros-relation/README.md)，另一支是 [`meros-scope`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/semantics/meros-scope/README.md)。连同[首批两个库](portable-computation.md#pilot)，七包已无条件使用 `no_std`，需要动态内存时使用 `alloc`。保持公开接口和 Core 规范，未引入新的普通依赖。

七包在 `riscv64gc-unknown-none-elf` 上均通过构建和 Clippy。另一个独立的 `no_std` 库组合七包完成类型注册、来源标记、作用域去重、角色检查与依赖排序，通过相同目标的构建和主机测试。第二批结束时，完整 `meros` 入口的裸机构建从 `meros-provenance` 推进到 [`meros-derivation`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/mechanisms/meros-derivation/src/lib.rs)，仍因需要 `std` 报 E0463。[第三批](obligation-audit.md#portable)已移植这一层的五个包，当前阻碍构建的是四个默认实现。使用 `Arc` 的目标须有指针宽度原子操作，最终程序需要分配器。未链接固件或在设备运行。

<a id="cost"></a>

## 类型注册表的代价

[`TypeRegistry`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/semantics/meros-object/src/types.rs) 原有两张哈希表。现在两张有序表共享类型键，按键保留进程内类型编号和静态类型名。按键反查类型无需扫描另一张表，`keys()` 直接按字典序遍历。同一组测试在新旧实现上核对了幂等、双向冲突、失败后状态和键序。

在 Linux aarch64、Rust 1.100.1 上用同一份外部探针分别构建两份 release 程序。相同逻辑 CPU 上交替运行 12 对进程。下表是 512 种类型时每键耗时的中位数，单位为纳秒。查找只测命中。

| 调用 | 迁移前 | 迁移后 |
| --- | ---: | ---: |
| `register` | 131.63 | 116.39 |
| `has_key` | 16.40 | 27.01 |
| `key_of` | 9.61 | 11.78 |
| `type_id_of_key` | 521.64 | 31.40 |
| `keys` 遍历 | 19.23 | 0.67 |

**两种普通查询在这个规模上变慢。** 内存也随规模变化。最初选的 16、128、512 都刚过旧表扩容点，另测扩容前的 14、112、448。以下是从建表到枚举一次的活跃堆申请峰值，单位为字节。

| 类型数 | 14 | 16 | 112 | 128 | 448 | 512 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 迁移前 | 2,170 | 3,720 | 17,330 | 29,297 | 69,602 | 117,281 |
| 迁移后 | 3,488 | 3,568 | 18,352 | 21,936 | 75,360 | 85,664 |

内存计数器只用于单独的实验程序。数字不含分配器元数据、碎片、栈或静态存储。此处同时改变了容器、类型名存储和反查方式。主机局部数据不能推断整个 Store 的负载或设备内存预算。[第三批](obligation-audit.md#registry)另测了 `CodecRegistry` 的建表、查找、冲突处理与整份快照往返。两种注册表的负载不同，数值不能直接相加。后续工作见[路线图](../roadmap.md#refactor)。

<a id="verify"></a>

## 怎样复查

```sh
cargo xtask verify
cargo xtask run build-no-std lint-no-std
cargo xtask docs
cargo xtask evidence --check
```

第二批验收时主机验证共 27 项任务，证据工具的 17 项单元测试和 2 项 CLI 测试在其中。第二行需要另装目标，当前会检查[十二个包](obligation-audit.md#verify)。使用[工具说明](../../tools/meros-evidence/README.md)可单独运行、保存与离线检查回执。仓库外 `meros-wave2-lab` 保留三份历史包、真实执行对照、随机输入、七包消费者、注册表测量、源码及复跑方法。常规 CI 无需这些材料。
