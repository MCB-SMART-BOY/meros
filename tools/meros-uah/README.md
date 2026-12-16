# meros-uah

Meros Universal Agent Harness validation tool: validates the declarative `.agents/` Harness and
protocol JSON documents against local schemas. It is an independent Cargo workspace under
`tools/meros-uah` with its own `Cargo.lock` and is not part of the root product workspace.

> **Status**: Current — Agent Harness 校验工具；当前范围与路线见 [Meros Roadmap](../../docs/roadmap.md)，文档总索引见 [文档门户](../../docs/README.md)。

## Commands

Run from the repository root:

```sh
cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- check
cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- validate task <json-file>
cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- validate result <json-file>
cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- validate handoff <json-file>
cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- validate evidence <json-file>
```

Use `check` to verify the Harness manifest, relative references, skills and native role permissions.
Use `validate` to check task/result/handoff/evidence records against the local schemas in
[`.agents/schemas/`](../../.agents/schemas/).
Harness content and rules live in [`.agents/README.md`](../../.agents/README.md); repository-wide
engineering instructions are in [`AGENTS.md`](../../AGENTS.md), and contributor verification
commands are in [`CONTRIBUTING.md`](../../CONTRIBUTING.md).

## Scope

- Validates declarative Harness structure, discovery paths and protocol schemas; it does not own
  project engineering tasks (those live in `cargo xtask` and `xtask/tasks.toml`).
- Tests live in `tools/meros-uah/tests/`; run them with
  `cargo test --locked --manifest-path tools/meros-uah/Cargo.toml`.
- Uses the default Rust toolchain; do not add toolchain/version pins or other-language scripts.
