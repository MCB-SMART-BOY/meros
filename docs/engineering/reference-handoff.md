# 首批重构验收 · 先交付文档图，再决定查哪一页

**两条路径已经可以分别使用。** 底层 [`meros-types`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/foundation/meros-types/src/lib.rs) 和 [`meros-dag`](../../crates/mechanisms/meros-dag/src/lib.rs) 只依赖 `core` 与 `alloc`。带 `std` 的 [`meros-proto`](../../tools/meros-proto/README.md) 负责读写和检查一份局部记录图。[文档索引](../../tools/evidence-index/src/handoff.rs)通过 `meros` 提取路径与链接，导出程序退出后，另一个进程无需访问仓库、状态文件或 Store 就能反查。

[操作示例](../../tools/evidence-index/README.md#handoff) · [底层构建](#portable) · [四轮对照](#replay) · [复查方法](#verify)

## 逐页核对真实仓库

在同一份已保存的索引上先生成一份交付，再为每个目标比较三个答案。原有 `query` 从 Store 的目标角色反查，新命令 `read` 从交付中还原路径对，独立 Python 程序把 JSON 交给 SQLite，按两个角色的局部编号分别连接路径。比较来源的完整有序列表、是否收录、断链来源、代次和修订号。逐页结果还与原目录中的 Markdown 文件集合核对。

本次从 `docs/` 和 `specs/` 建立新索引，包含 **74 篇文档、564 条有效链接、0 条断链**。带根目录核对的交付为 43,808 字节。三条路径对 74 个目标的反向链接逐项一致。这组数字记录此次源码快照，后续修改文档会改变计数。另用临时目录覆盖真实仓库里没有出现的断链和过期情况。

| 临时目录中的变化 | 导出时检查 | 在交付中查询 B |
| --- | --- | --- |
| A 两次链接 B，还指向缺失的 C | `matched` | B 已收录，来源只有 A |
| 把 B 改名为 C 并改写 A，尚未更新索引 | `drifted` | 仍能查到旧索引中 B 的来源 A |
| 更新索引再导出 | `matched` | B 未收录，断链来源 A。C 现在能查到 A |
| 省略 `--root` | `unchecked` | 名单与同代相同，未比较现有文件 |

[仓库测试](../../tools/evidence-index/tests/evidence.rs)还在删除临时原件与状态目录后重新读取早期文件，得到当时的答案。校验失败时新命令退出 1，标准输出为空。覆盖无效代次、把比较结果写成对象、重复键、错误数量、错误版本和未参与本次反查的悬空引用。若写入设备中途失败，已写出的前缀不能撤回，调用方必须以进程退出状态决定是否发布。

**使用成本。** 只查一次指定目标时，原生查询直接返回来源名单。离线任选目标需要交付每篇文档和全部路径对。当前读者每次都会解析和验证整份文件，没有测得可承诺的速度或内存优势。路径在输入端已去重，无法在输出端恢复原文中的引用次数。`source_check` 只描述导出时的比较，来源可信性仍由调用方负责。

<a id="portable"></a>

## 两包交叉编译

主机为 Linux aarch64，Rust 与 Cargo 1.100.1。同一工具链下，迁移前两包在 `riscv64gc-unknown-none-elf` 上因缺少 `std` 报 E0463。迁移后两包独立构建和目标 Clippy 通过。两个包的 11 项测试和启用 `runtime` 后的 19 项主机测试通过。没有新增普通依赖或修改冻结行为。

首批结束时，完整 `meros` 入口在 `meros-provenance` 仍需要 `std`。[第二批](evidence-verification.md#portable)已移植这个包及其余四个语义包。两批都保留了 `Arc`，目标需要指针宽度原子操作，最终程序需要分配器。没有链接或执行设备固件。

<a id="replay"></a>

## 四轮实验分别验了什么

| 原实验 | 新实现实际承担的工作 | 保留下来的对照 |
| --- | --- | --- |
| [同一个 Store 的两条路径](joint-trial.md#results) | `citation filter` 校验全图并选择所有评审的引用闭包，`citation read` 输出六列 | 当前 Store 导出器、封存的 Python 与 Rust 程序及 SQL。16 组记录、角色、名称、重复筛选与查询一致。5 类错误分别在两种模式拒绝 |
| [测试结果缺失](test-result-gaps.md#results) | 用 `read_json` 读取计划和结果批次 | 16 组场景、16 种拒绝。相同的 72 条通过记录，在计划为 73 项和 72 项时判断不同 |
| [分批及重试](batch-replay.md#evidence) | 读取调度检查点和回执，不允许重复对象键 | 24 组场景、173 次单条遗漏、64 组乱序与重复、24 种拒绝。完成仍可伴随失败 |
| [计划缺尾与换代](plan-replay.md#evidence) | 读取一份带变更和回执的输入。窗口探针链接当前 `meros` | 每套读者 419 次有效比对、26 次拒绝。没有新的时点依据时，保留历史判断，当前未知 |

另把第一轮的参考筛选器和读者接进两种独立提供者的管道。两种提供者、三种筛选器、三种读者合计 18 种组合。27 类无效输入各检查三种实现的两种模式，其中有与上表重合的反例。上游写完再失败时，发布仍由调用者拦截。

**第二到第四轮复用的是读取边界。** 在三个实验读者的副本中替换四处文件解码，原有 Rust 和 SQLite 读者继续独立对照。给每端一份补到恰好 1 MiB 的输入，新旧答案相同。再加一个空格或插入转义后同名的键，原 Rust 读者接受，新端拒绝。这些额外反例超出原题的输入假设。计划归属、重试优先级、取消和采纳逻辑均留在应用，未因此减少。

原实验回放使用封存的测试记录。另在当前源码重新运行同一份 73 项清单。两项检查分别回答能否继续解释过去的记录和当下的测试能否通过。

<a id="verify"></a>

## 怎样复查

在仓库根目录运行下列检查。第二行需要另装 `riscv64gc-unknown-none-elf` 目标。当前 `verify` 已纳入参考库的格式、Clippy、库和示例测试，独立工具各自使用锁文件。

```sh
cargo xtask verify
cargo xtask run build-no-std lint-no-std
```

[引用与评审示例](../../tools/meros-proto/README.md)和[文档导出](../../tools/evidence-index/README.md#handoff)可以直接在仓库运行。完整回放额外使用仓库外的 `meros-refactor-lab` 及先前四份实验包。进入实验包目录，将 `repo` 设为当前源码根目录，`--labs` 指向四份已解压实验的共同父目录，使用新的输出目录。

```sh
python3 -B replay.py --repo "$repo" --labs .. --out replay
python3 -B index.py --repo "$repo" --out index-check
```

四轮实验是回归材料。它们不能代替两个独立产品对同一接口的采用，也没有确定跨系统协议。下一步见[重构计划](../roadmap.md#refactor)。
