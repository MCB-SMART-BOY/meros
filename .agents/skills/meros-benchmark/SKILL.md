---
name: meros-benchmark
description: Choose, run or review a Rust benchmark of Meros queries, write costs, derivation, Runtime or document updates. Use for performance claims, new workloads and comparisons with a previous checkout.
---

# 测量一个可被推翻的假设

1. 写出本轮要做的决定和撤销条件。列出输入、要保留的身份和输出、失败语义、计时起止位置及排除项。辨明旧版、完整重算和已优化路径。
2. 在[验证指南](../../../docs/engineering/verification.md)找最小行为用例。先跑 `cargo xtask smoke <case>`，检查至少一项可观察断言。结果不同先定位语义差异。未执行的检查不能写成通过。
3. 用 `cargo xtask bench --list` 找现有负载。把 `<case>` 替换成清单里的实际 ID，先用 `--dry-run` 检查，再执行。对比当前商定的构建配置，记录运行环境、版本、未提交修改、方法顺序、重复次数、异常、输出规模和峰值内存等有关成本。跨进程量延迟时包括等待与回复。
4. 比较固定变化量下不同规模、固定规模下不同变化量和无变化。区分目标列表与精确变化两种上游输入。发现变化、维护外部索引、Store 内部写入和业务持久化各自计量。不要拿局部结果推断整条用户路径的收益。
5. 结果留一段结论、可复现命令和原始证据位置。常规 CI 只断言行为与确定性工作量。将额外样本置于项目外或忽略的 `.agents/state/`。问题失效时移除任务和入口，保留有用的历史结论。

例子见[关系更新](../../../docs/engineering/performance-matrix.md#relation-updates)，工作流见[计算变更](../../workflows/computation-change.md)。
