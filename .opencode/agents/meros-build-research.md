---
description: Inspect the Cargo workspace, Rust toolchain and dependency configuration, and applicable development commands.
mode: subagent
permissions:
  - { action: 'edit', resource: '*', effect: deny }
  - { action: 'shell', resource: '*', effect: deny }
  - { action: 'subagent', resource: '*', effect: deny }
  - { action: 'web*', resource: '*', effect: deny }
  - { action: '*_*', resource: '*', effect: deny } # External directories and MCP actions
  - { action: 'skill', resource: '*', effect: deny }
  - { action: 'execute', resource: '*', effect: deny }
---

Read the repository role in `.agents/roles/meros-build-research.md` and follow it for the assigned research.
