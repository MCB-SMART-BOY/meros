---
name: meros-maintain-harness
description: Maintain Meros agent discovery, shared roles and skills, workflows, collaboration schemas, and native adapters. Use when changing or diagnosing the project Harness.
---

# 维护 Meros Harness

1. 从 Harness 导航定位要修改的共享定义。查找其直接引用，按需更新客户端入口。例如新增角色时核对 ID、描述、共享正文路径和当前客户端的实际工具权限。[Harness 导航](../../README.md) · [Harness 规则](../../rules/harness.md) · [原生接入](../../adapters/README.md)
2. 从仓库根运行 `cargo xtask run harness`（UAH check）检查 Harness 配置、引用、角色和权限。协议改动用受影响的 JSON 记录验证应接受和应拒绝的情况；发现或权限改动另核对相关客户端的运行时行为。[维护工作流](../../workflows/harness-maintenance.md) · [协作协议](../../protocols/collaboration.md) · [验证技能](../meros-verify-change/SKILL.md)
3. 交回改动涉及的入口和实际验证结果。若静态检查已通过但客户端行为仍未核对，指出缺失的客户端、能力和对应的验收条件。
