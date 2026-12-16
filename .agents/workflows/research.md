# 仓库研究

从需要证据的问题出发。单一问题可在当前会话直接调查。分派时写明具体问题、固定的提交或工作树视图、可读的路径、空写入范围、回答所需的真实前置条件和返回证据。研究角色限于读取任务资料。必要的检查交给有执行权限的会话。[协作协议](../protocols/collaboration.md)

| 研究问题 | 角色 |
| --- | --- |
| Core 的公开接口、状态或不变量 | [meros-core-research](../roles/meros-core-research.md) |
| 验收覆盖及最小检查 | [meros-test-research](../roles/meros-test-research.md) |
| Cargo 目标、依赖、工具链 | [meros-build-research](../roles/meros-build-research.md) |
| 正式规范、文档、脚本及 CI | [meros-docs-research](../roles/meros-docs-research.md) |

独立问题可基于同一版本并行调查。某个结论若必须引用另一切片尚未确认的接口或事实，先取得该证据。分派前核对有效工具权限。当前客户端无法保证所需限制时，由具备适当权限的主会话完成只读调查。[原生接入](../adapters/README.md)

**P0 示例。** 对拟议的 Scope 查询，设 A 直接包含 B，B 直接包含对象 x。调查应确认 x 是否属于 A 的直接成员以及是否从 A 递归可达。可并行安排一人读 Bootstrap 第 9、10 节确认语义，另一人从库入口和 Cargo 清单核对是否已有对应入口或测试目标。若要写验收断言，先取得语义结论，并记录当前实现和测试的实况。[Bootstrap 规范](../../docs/archive/history/bootstrap.md) · [库入口](../../crates/meros-core/src/lib.rs) · [Core 清单](../../crates/meros-core/Cargo.toml)

完成时逐项回答问题，给出版本及可定位的证据（路径与行号、规范章节或经授权提供的实际命令和结果）。区分规范要求、源码现状、推断和未验证事项。需要继续调查时，留下实际阻塞依赖及接手所需的证据。[交接与恢复](handoff.md)
