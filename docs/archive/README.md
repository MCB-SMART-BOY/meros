# Meros 历史与归档索引

**查过去某个选择为何成立时，从这里找当时的输入和证据。** 目录保留历史设计、Stage A 裁决、验收记录与原型快照。示例依赖、文件位置与命令属于当时的检出。复现时先确认文中提交、工具链与样本。缺少原输入时请标记无法复验。

要采用一项做法，先在[路线图](../roadmap.md)查现状，在[标准索引](../../specs/README.md)查保证，再按[验证指南](../engineering/verification.md)测试当前代码。只想接入应用可返回[文档门户](../README.md)。

## 目录

| 目录 | 内容 | 说明 |
| --- | --- | --- |
| [decisions/](decisions/stage-a-codec-and-identity.md) | Stage A 裁决记录（`stage-a-*.md`） | 记录问题、候选方案、裁决与 Stage B 过程；当前语义以 [`specs/`](../../specs/README.md) 为准 |
| [evidence/](evidence/v0.1-release-gate.md) | v0.1 Release Gate、M-009 验证与共性机制审查、功能等价成本对照、历史消费者记录 | 时点证据与测量记录；当前性能结论见 [性能矩阵](../engineering/performance-matrix.md) 与 [API Friction](../engineering/api-friction.md) |
| [history/](history/bootstrap.md) | 原始 Bootstrap 规范、可选 L2/L3 演进架构历史提案 | 保留设计动机与历史路线；不是 `v0.1` 冻结前提或当前架构 |
| [engineering/](engineering/architecture.md) | MEAS-001、构建系统设计、Stage E5 验证记录 | 历史工程体系（Stage E0–E5）；当前工程入口见 [工程架构](../engineering/architecture.md) |
| [pocs/](pocs/poc_knowledge.rs) | M-009 归档 PoC 与 plain baseline 源码 | 只读归档，不再扩展；可运行精简示例见 `crates/meros-core/examples/` |

## 使用提醒

- 历史文档中的提交哈希、路径、文件数量、测试计数与当时结论均按记录时点保留；需要当前事实时以代码、测试、[`specs/`](../../specs/README.md)、[生成验证证据](../engineering/verification.generated.md) 与 [Meros Roadmap](../roadmap.md) 为准。
- `docs/architecture/` 中保留三个 `stage-a-*.md` 最小重定向页，仅用于兼容冻结 `specs/` 的既有相对链接；完整内容在 [decisions/](decisions/stage-a-codec-and-identity.md)。
- 新增历史材料时放入对应子目录，并在文首写 `**Status**: Historical` 或 `**Status**: Archive` 与回链；不要向已归档文档追加“最新状态”叙述。
