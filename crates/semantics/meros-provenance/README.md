# meros-provenance

“Lin is assigned to write the design” and “the design has been published” are different claims. How did each record enter the system? `Provenance` is a tag that records its origin. It does not verify that work was done.

- Use `Declared` for a plan the application states, `Observed` for a fact it reads from an outside source and `Derived` for a conclusion computed from other records.
- `Realized` is reserved for the application to record an action it carried out. Meros never sets it automatically. Keep evidence of success separately.

The [meros](https://crates.io/crates/meros) application package includes these tags in its common imports. Depend on `meros-provenance` directly for a component that only needs to handle origin tags, for example when copying records between representations. Preserve the tag when copying a record.

A caller can set `Derived` by hand. To ask **which inputs** a Meros rule first used, look up the separate history record with `LineageRead::lineage_of` in [meros-derivation](../../mechanisms/meros-derivation/README.md). A `Derived` tag alone does not guarantee that such a record exists.

The workspace version uses `core` for tag parsing and display. For `no_std` builds, use a path dependency on this crate. Its [error types](../../foundation/meros-types/README.md) depend on `alloc` and pointer-width atomics.

## Standard and conformance

[Meros Provenance Standard 1.0](../../../specs/provenance/standard.md) · `provenance.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [provenance-and-derivation](../../../specs/provenance-and-derivation.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
