# Changelog — meros-dag

## 0.1.2

- Maintain adjacent order comparisons locally on leaf edits. For an ascending order, locate the insertion point by binary search and reindex shifted nodes in a single map traversal. In other orders a new maximum can go straight to the end.
- Reuse the graph's state token on leaf edits when no plan holds it. Effective edits still invalidate all outstanding plans, including empty plans.
- Preserve the public API, minimum-ready-key order, errors and dependency-free `no_std` build. No caller changes are required.

## 0.1.1

- Build with `no_std` and `alloc`, preserving ordering, edit validation and stale-plan checks.

## 0.1.0

- Introduce a canonical minimum-ready-key order, incremental dependency edits, cycle rejection and leaf operations.
