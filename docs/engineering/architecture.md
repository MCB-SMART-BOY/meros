# Meros Engineering Architecture (Current)

> **Status**: Current — concise current engineering guide after the MMAS-001 modular re-architecture (2026-12-15); current scope and direction are governed by [Meros Roadmap](../roadmap.md). Historical Stage E0–E5 records are archived under [`docs/archive/engineering/`](../archive/engineering/architecture.md). Current engineering commands and contributor workflow live in [`CONTRIBUTING.md`](../../CONTRIBUTING.md).

## Principles

1. **Separation of concerns**: semantics/standards live in `specs/` and contract crates; default implementations are replaceable; `meros-core` only composes; `xtask` orchestrates.
2. **Single source of truth**: module contracts are defined once in contract crates; `xtask/tasks.toml` is the sole task catalog; CI calls Xtask profiles.
3. **Explicit effects**: tasks declare `read-only`, `artifact`, `repository-write`, or `external`; validation profiles never run writes or external actions; `--dry-run` is side-effect free.
4. **Minimal orchestration & reproducibility**: Cargo owns build graph/cache; Xtask uses explicit argv only (no shell), validates before side effects, fails fast, and works from repository root with `--locked`.
5. **Correctness by construction**: dependency graph checks, conformance suites, two independent Store implementations, package checks and documentation checks run in `cargo xtask verify` / CI.

## Layers and commands

- **Standards**: language-neutral module standards in `specs/<module>/standard.md` plus eight preserved frozen specs at `specs/*.md`; mapping in [`specs/README.md`](../../specs/README.md).
- **User entry and v0.1 boundary**: the official user-facing entry is the [`meros` facade crate](../../crates/meros/README.md) (`meros::prelude::*` + default composition); users do not need to learn all 18 crates, and [`meros-core`](../../crates/meros-core/README.md) remains the official default composition/compatibility facade beneath it. Facade helpers now cover the read-only `Query` facade (`query.rs`), batch reads (`get_many` / `get_many_each`), type/schema registration helpers (`registry.rs`: `SchemaBuilder`, `SchemaRole`, `Registry`, `register_type`, `register_schema`), contextual errors (`error.rs`: `ContextualError`, `ResultContext`), and transactional relation replacement (`relations.rs`: `replace_relations_involving`); they are convenience layers over public Core contracts and add no Core semantics. v0.1 verified scope is local, single `Store` in-memory default, single-writer transactions, `!Sync` store, and CSR v1 deterministic state snapshots (not WAL or a crash-durable backend); no Runtime/Workflow/Agent/distributed semantics. Operationally read [操作边界指南](../guides/operating-boundaries.md) and [关系建模教程](../guides/relation-modeling.md); long-term vision and conditional directions stay in [Meros Roadmap](../roadmap.md).
- **Reference implementation**: modular crates under `crates/` (foundation, semantics, mechanisms, implementations, plus integration/facade crates `meros-core`, `meros-conformance` and `meros`) — see [MMAS-001](../architecture/mmas-001-modular-architecture.md) and [compatibility matrix](../architecture/compatibility.md).
- **API friction**: real-consumer friction and landed facade/L2 helper status are tracked in [API Friction](api-friction.md); no Core abstraction is added now (gate: two independent consumers + L2 composition cannot solve cheaper).
- **Content organization**: [Meros Roadmap](../roadmap.md) is the sole authority for Current/Next/Conditional/Archive; [docs/README.md](../README.md) is the documentation portal and placement guide. Active user guides live in `docs/guides/`; engineering/verification/performance/friction/dependency records live in `docs/engineering/`; current architecture lives in `docs/architecture/`; pending proposals live in `docs/proposals/`; releases and legal policies live in `docs/releases/` and `docs/legal/`; historical decisions, evidence, designs and PoCs live in `docs/archive/`; frozen semantics remain in `specs/`.

## Verification

当前 workspace 测试结果：**224 passed / 0 failed / 3 ignored**。完整计数与 Crate 版本见 [verification.generated.md](verification.generated.md)，逐项检查矩阵与证据链接见 [verification.md](verification.md)；`cargo xtask evidence --check` 在 CI 中运行。
