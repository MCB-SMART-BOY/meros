# Meros Engineering Architecture

本文说明 Meros 当前工程体系的原则、分层、任务与工具边界。历史 Stage E0–E5 记录见 [archive/engineering/architecture.md](../archive/engineering/architecture.md)，贡献命令与流程见 [CONTRIBUTING.md](../../CONTRIBUTING.md)，全部文档见 [文档门户](../README.md)。

## Principles

1. **Separation of concerns**: semantics/standards live in `specs/` and contract crates; default implementations are replaceable; `meros-core` only composes; `xtask` orchestrates.
2. **Single source of truth**: module contracts are defined once in contract crates; `xtask/tasks.toml` is the sole task catalog; CI calls Xtask profiles.
3. **Explicit effects**: tasks declare `read-only`, `artifact`, `repository-write`, or `external`; validation profiles never run writes or external actions; `--dry-run` is side-effect free.
4. **Minimal orchestration & reproducibility**: Cargo owns build graph/cache; Xtask uses explicit argv only (no shell), validates before side effects, fails fast, and works from repository root with `--locked`.
5. **Correctness by construction**: dependency graph checks, conformance suites, two independent Store implementations, package checks and documentation checks run in `cargo xtask verify` / CI.

## Layers and commands

- **Standards**: language-neutral module standards in `specs/<module>/standard.md` plus eight preserved frozen specs at `specs/*.md`; mapping in [`specs/README.md`](../../specs/README.md).
- **Crates and user entry**: `crates/` is split into foundation, semantics, mechanisms, implementations and integration crates (`meros-core`, `meros-conformance`, `meros`). The official user-facing entry is [`meros`](../../crates/meros/README.md); [`meros-core`](../../crates/meros-core/README.md) composes the default Store/Query/Derivation/Codec modules. Product scope and operational boundaries are documented in [Meros Roadmap](../roadmap.md) and [操作边界指南](../guides/operating-boundaries.md), not duplicated here.
- **Reference architecture**: see [MMAS-001](../architecture/mmas-001-modular-architecture.md) for standards, crate contracts, dependency DAG, replaceability and conformance, and [compatibility matrix](../architecture/compatibility.md) for versions/profiles.
- **API friction**: real-consumer friction and landed facade/L2 helper status are tracked in [API Friction](api-friction.md); no Core abstraction is added now (gate: two independent consumers + L2 composition cannot solve cheaper).
- **Content organization**: [Meros Roadmap](../roadmap.md) is the sole authority for Current/Next/Conditional/Archive; [docs/README.md](../README.md) is the documentation portal and placement guide. Active user guides live in `docs/guides/`; engineering/verification/performance/friction/dependency records live in `docs/engineering/`; current architecture lives in `docs/architecture/`; pending proposals live in `docs/proposals/`; releases and legal policies live in `docs/releases/` and `docs/legal/`; historical decisions, evidence, designs and PoCs live in `docs/archive/`; frozen semantics remain in `specs/`.

## Verification

当前 workspace 测试结果：**241 passed / 0 failed / 3 ignored**。完整计数与 Crate 版本见 [verification.generated.md](verification.generated.md)，逐项检查矩阵与证据链接见 [verification.md](verification.md)；`cargo xtask evidence --check` 在 CI 中运行。
