# U26 cold-kernel heap follow-up

Candidate source: `befb818374c6c885b40a4dfa40ae0f9852782713`.
Baseline source: `c32c191ab0fabef04e46f5df0bff47ac8cafcba8`, preserved in the separate
[scoped scaling bundle](../u26-scoped-cpu-scaling-2026-10-30/README.md).

The candidate runs the unchanged workload version 2 and 100/1,000/10,000 requested-row cycles,
serially with the same pinned toolchain, lock, test configuration and optional DHAT feature. Clean
before/after source receipts, exact commands, executable hash, raw results, standard DHAT profile,
selected source files and a bounded structural/heap comparison are in `raw-validation.zip`.
`manifest.json` hashes the ZIP and every entry. Both baseline and candidate complete every Window
close and explicit final exit.

All local authoring, construction, node-work and named inventory counts match the baseline.
Allocation block counts also match. Whole-profile cumulative allocated bytes fall from
6,954,489,213 to 6,373,438,989, and the observed profile peak falls from 843,746,075 to 634,977,083
bytes. End-live bytes remain 32,077, including retained scalar evidence and framework defaults.
The matched five `NodeKernel::element` allocation-stack records contain the same 222,114 events;
their summed cumulative payload difference accounts for the 581,050,224-byte profile reduction.

These are one-pass injected-backend Rust heap observations, not frame-time percentiles, independent
per-scale peaks, complete owner budgets, native/GPU memory, actual-GPU results or U26/U27 admission.
The [progress note](../../U26_PROGRESS_2026-10-30_KERNEL_FOOTPRINT.md) records the representation,
behavior gates and exact scope.
