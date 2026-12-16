# meros-scope

Scope views, set algebra, membership and dynamic scope contracts.

- **Standard**: Meros Scope Standard 1.0
- **Profiles**: scope.base, scope.dynamic
- **Dependencies**: Depends on meros-types, meros-provenance and meros-object. Public contracts include `ScopeRead`, `ScopeRecord`, `ScopePredicate`, `ScopeMaterializer` and optional `DynamicScopeWrite`.
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-scope` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../../specs/) module standards and the mapped existing specifications: `specs/scope-semantics.md`.
- **Module standard**: [`specs/scope/standard.md`](../../../specs/scope/standard.md)
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See [`CHANGELOG.md`](CHANGELOG.md), [docs/README.md](../../../docs/README.md) (documentation portal), and [`CONTRIBUTING.md`](../../../CONTRIBUTING.md) for build, test, conformance and release commands.
