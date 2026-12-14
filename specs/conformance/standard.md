# Meros Conformance Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
CapabilityProfile, ConformanceReport, conformance suite entry points; implementation capability declarations.

## Operations
Run store/scope/relation/query/transaction/derivation/codec suites against public contracts; report passed/failed/skipped and standard version.

## Semantics
Suites test observable contract behavior and invariants, not private data structures; same suite runs official default and third-party implementations; optional profiles must be declared and not silently skipped; dual-store replacement experiment is mandatory.

## Invariants
Every profile claimed by an implementation must pass its suites; default implementations must pass all claimed profiles; standard changes require suite updates.

## State
No runtime state; reports record implementation identity, standard version, profiles and evidence.

## Failure
Suite failures report violated invariant or contract clause; skipped optional profiles require reason; conformance cannot prove arbitrary caller closure purity/immutability/termination.

## Interoperability
Any implementation depends only on contract crates plus conformance dev/tool dependency; no dependency on meros-core or default implementations.

## Conformance
This document defines the conformance standard itself; see `meros-conformance` public API and README for usage.

## Existing frozen specification mapping
[`object-model.md`](../object-model.md), [`scope-semantics.md`](../scope-semantics.md), [`relation-semantics.md`](../relation-semantics.md), [`query-and-invariants.md`](../query-and-invariants.md)
