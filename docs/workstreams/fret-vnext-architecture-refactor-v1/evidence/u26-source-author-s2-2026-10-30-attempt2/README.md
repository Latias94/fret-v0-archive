# U26 S2 source-author attempt two

This directory preserves the exact fresh source-level S2 trial at source commit
`3723861b35769b8f3fd22b37e43cedb628bf2433`. `raw-trial.zip` contains the standalone consumer,
author report, command/raw records, dispatch metadata and independent evaluator result. The
archive is immutable evidence of a failed attempt; it is not a passing S2 receipt.

## Decision

- Exact pinned Rust 1.92 serial offline/locked nextest replay: 1 test passed.
- Public boundary: passed; only the public `fret` path dependency with `default-features = false`.
- Explicit Keymap: passed for the exercised Tab traversal; `Binding` and canonical `KEYMAP` were
  provided on the App specification and actual focus changed through key events.
- Dialog Escape, ordinary close and focus restoration: independently replayed.
- Required surviving-state proof: failed. The non-zero panel was the one closed; the surviving panel
  stayed at zero throughout, so identity/state preservation was not demonstrated.
- Modal backdrop/full containment: limited to one outside coordinate and focus retention; no broad
  geometry claim is accepted.
- Protocol records: incomplete monotonic start and final raw/snapshot materialization (45 canonical
  entries versus 43 raw/snapshot entries). UTC wall time was within 90 minutes.

The evaluator classified the trial `fail` as behavior evidence insufficient and record gates
incomplete. It did not modify the consumer, framework, manifest, lockfile or author artifacts.
The raw trial explicitly excludes U24a package isolation, native/GPU, S3, performance and U29
claims. A future S2 attempt must use a new identity and preserve this archive unchanged.
