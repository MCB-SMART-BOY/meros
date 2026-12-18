# meros-derivation-transitive

Official default Transitive derivation implementation.

Use `TransitiveDeriver` for a full pass on any read view. For repeated edits,
`TransitiveSession::new(&mut store)` starts with a full pass on the first
`derive()`. Call `insert_relation` or `remove` on the session, then explicitly
call `derive()` again. A single eligible edit uses the role indexes. Multiple
eligible edits use the ordinary planner. `view()` borrows the store for reads.
Dropping the session discards its closure status. Inputs commit separately
from products. Use an open transaction for one atomic input-and-product write.
Deleting an input retains earlier products and their recorded lineage.

- **Standard**: Meros Derivation Standard 1.0
- **Profiles**: derivation.base, derivation.transitive
- **Dependencies**: Implements meros-derivation Deriver.
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-derivation-transitive` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../../specs/) module standards and the mapped existing specifications: `specs/provenance-and-derivation.md`.
- **Module standard**: [`specs/derivation/standard.md`](../../../specs/derivation/standard.md)
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See [`CHANGELOG.md`](CHANGELOG.md), [docs/README.md](../../../docs/README.md) (documentation portal), and [`CONTRIBUTING.md`](../../../CONTRIBUTING.md) for build, test, conformance and release commands.
