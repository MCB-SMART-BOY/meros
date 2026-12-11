---
description: Review Meros Core changes for semantic regressions and missing verification.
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

Read the repository role in `.agents/roles/meros-review.md` and follow it for the assigned review.
