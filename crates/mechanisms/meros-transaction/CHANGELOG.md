# Changelog — meros-transaction

## Unreleased

- Build the transaction interfaces and derivation plan application with `no_std` and `alloc`.

## 0.3.0

- **Breaking.** Implement `TransactionWrite::check_write` to replay the first mutation error before planning or applying a batch, including empty plans. Resolve checked plan inputs in order.

## 0.2.0

- TransactionWrite extends StoreRead, adds atomic derived-product/Lineage insertion and plan application helper.
- Extend `TransactionalStore` over `StoreTransaction`; add `TransactionCoordinator` contract.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Transaction Standard 1.0; profiles: transaction.base.
- Participates in the modular workspace/replacement/conformance architecture.
