# meros-graph

## 0.1.1

- Reject duplicate role names during direct `serde` decoding, including repeated bindings to the same target. A decoder that has already merged duplicate keys cannot report them to the graph.
- Queue each reachable ID once in `View::select`, limiting the queue to the number of reachable records even on cyclic graphs with shared targets.
- Keep the public API, valid `meros-trial/1` encodings, ID order and feature combinations unchanged. The default build still has no dependencies.

## 0.1.0

- First standalone release of the local record graph previously previewed as `meros-proto-graph`.
- Check an entire delivery and borrow a read-only view. Select a reference closure without merging distinct relation instances.
- Support bare-metal builds with `alloc`, optional `serde`, and a host `std` adapter. The `meros-trial/1` format remains experimental.
