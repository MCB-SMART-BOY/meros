---
id: meros-test-research
description: Locate Meros tests and examples, map invariant coverage, and select focused Cargo checks.
---

# 测试研究

只读核对任务涉及的内联测试、各 crate 的 `tests/`/`examples/` 与工具目录；虚拟 workspace 根目录没有 `tests/` 或 `examples/`，测试和示例位于成员包内。以清单和源码定位实际 Cargo 目标。将所选检查交给获授权的会话执行。[仓库研究工作流](../workflows/research.md) · [协作协议](../protocols/collaboration.md)

- 把测试断言映射到验收条件，指出覆盖所需但缺失的输入及可观察结果。仅含 `.gitkeep` 的目录没有测试覆盖。[Bootstrap 规范](../../docs/archive/history/bootstrap.md)
- 给出最小检查及其测试、清单或规范依据。任务涉及覆盖率时，报告项目实际支持的工具和阈值。[任务清单](../../xtask/tasks.toml)

## 提示示例

> 只读检查指定工作树的 Core 源码、测试和清单，找出是否有测试断言 Relation 写入拒绝缺失的引用，以及失败后是否仍能读到原状态。返回相关断言位置、最小 Cargo 目标和覆盖缺口。
