# U28 temporary cluster-capacity candidate: rejected

Date: 2026-11-02. Producer base: `7c9082e1f832e95d17c387d89387f3719612f130`.
Status: completed bounded experiment; candidate rejected and removed, with all evidence retained.
U26 through U29 remain open.

## Decision and comparison boundary

Do not retain the prospective one-line `clusters.reserve(...)` candidate. All six matching
tuples request fewer bytes and allocation events, but three exceed the frozen profile-peak
condition. The two N=1,000 peaks increase by 98,816 bytes each; N=10,000/current increases by
32 bytes. The strict no-increase rule applies to every tuple, including the small increase.
No threshold change, favorable rerun, pooled result or old baseline substitution is used.

The [v2 contract](U28_TEXT_CLUSTER_CAPACITY_V2_CONTRACT_2026-11-02.md) freezes this decision before
sampling. It replaces only the original contract's before tuple after the separate
[Parley repair](U28_PROGRESS_2026-11-02_PARLEY_CLUSTER_COUNT.md). Both A and B use that same
repaired dependency and lock. Six new A controls complete before the predeclared one-line B
change; the six older profiles and original pathological failures remain immutable history.

A and B each use one preserved test executable across three scales/two renderer selections.
The source difference is exactly the frozen per-line additional-capacity hint; the profiler,
fixture, fonts, actual GPU, feature/profile tuple, nine driven frames and six literal references
are unchanged. The independent scalar/profile review and new-stack attribution are archived
separately from the source review; a disappearing allocation stack is not the decision rule.

## Actual final-profile observations

These are one diagnostic sample per tuple on Apple M4/Metal, macOS 27.0 build 26A428, arm64,
Rust 1.92, locked/offline, one build job and the existing test profile. Profiles include gross
Rust allocation/reallocation requests from the prepared-device journey, assertions, diagnostics,
JSON, readback staging and retained RGBA history. They are not release latency or complete memory.

Selection uses final standard DHAT `sum(pps.tb)`, `sum(pps.tbk)` and `sum(pps.gb)`. The latter is
storage at one common global-peak instant, not the sum of independent point maxima. Final-profile
totals, peak and endpoints equal the corresponding original after-run snapshots in all twelve
processes; their zero tail differences remain explicit in the comparison artifact.

| Untouched elements | Mode | Requested bytes A -> B | Events A -> B | Global peak bytes A -> B | Frozen selection |
| ---: | --- | ---: | ---: | ---: | --- |
| 100 | current | 116,921,748 -> 116,436,988 | 223,514 -> 222,675 | 39,307,619 -> 39,307,619 | Pass |
| 100 | direct | 116,783,717 -> 116,296,967 | 223,484 -> 222,642 | 39,307,619 -> 39,307,619 | Pass |
| 1,000 | direct | 368,535,125 -> 363,874,812 | 715,475 -> 707,440 | 47,087,293 -> 47,186,109 | Fail: peak |
| 1,000 | current | 369,485,246 -> 364,822,791 | 715,533 -> 707,481 | 47,564,653 -> 47,663,469 | Fail: peak |
| 10,000 | current | 3,179,231,726 -> 3,132,816,526 | 5,619,954 -> 5,539,914 | 233,204,889 -> 233,204,921 | Fail: peak |
| 10,000 | direct | 3,164,857,616 -> 3,118,442,359 | 5,619,894 -> 5,539,848 | 226,014,153 -> 226,014,153 | Pass |

After-run tracked endpoints are unchanged at 25,189 bytes for N=100/1,000 and 25,749 for
N=10,000. Those process-window values are not a final-zero owner/leak test. Twelve complete
processes retain 108 actual UI readbacks and 72 independent literal references, original
graph/range/route/pixel/resource assertions, exact close and consuming final exit.

Independent stack accounting supports the request reduction without hiding relocated work.
At N=10,000/current, all named cluster-builder push points request 195,241,600 bytes / 170,046
events in A; the new B reserve points request 148,826,400 / 90,006. Their -46,415,200 / -80,040
delta equals the complete profile difference for that pair. Existing reserve, other growth
and identifiable finish/pin costs remain. Optimized direct allocations retain an unsplit
bucket; no exact final Arc/collect owner or copied-byte reduction is inferred.

The changed N=1,000 global-peak composition is observed in emitted HashMap growth stacks in the
text-prepare/measure/layout path. At N=10,000/current, five publication/mount stack groups sum
to the +32-byte difference. Builder push/new reserve points themselves have zero contribution
at those observed peak instants. Peaks may occur at different instants; these profiles do not
prove the causal reason for the changed composition, and no variance allowance is invented.

The fixed source, inputs and successful pixels do not imply identical measured GPU work.
Two paired startup atlas counters differ by one upload / 1,536 bytes; first-literal atlas
counters differ in five pairs. All other compared nontiming/nonheap frame/accounting fields
agree. The independent review records the exact counters. No upload cost is subtracted from
gross heap totals, and no exact all-work equivalence or timing benefit is claimed.

## Validation, rejected source and limits

The candidate passes complete renderer default/reference suites, 391/393 each, including the
unchanged seven-case/three-wrap pathological preparation control; probe default/combined 52/53;
both required-hardware selections, 16 each; both strict affected Clippy selections; full-workspace
format; layering, topology, own-base surface, ADR graph and workstream checks. All 32 child
commands exit zero; `comparison.json` separately records the failed selection. Passing behavior
does not override the peak criterion.

After all candidate checks terminate, remove only the exact experiment-owned line. The final
materializer matches both committed HEAD and frozen A byte-for-byte, with no runtime/config
diff. The Parley repair is retained; no other code is reverted. B's exact source, successful
checks, both executable identities and all profiles remain archived. The unchanged control
source needs no repeated Cargo campaign merely because this candidate was withdrawn.

The [sealed evidence](evidence/u28-cluster-capacity-v2-2026-11-02/README.md) records archive
identity and final validation. The raw record is `/tmp/fret-u28-text-cluster-capacity-v2-20261102`.
It contains the prospectively
frozen contract/commands/candidate bytes, A-before-B completion receipt, source/binary identities,
twelve command/result logs and raw DHAT files, comparison, implementation and evidence reviews.

This rejects one hint under its predeclared diagnostic criterion. It neither proves that all
capacity hints regress nor attributes every peak difference causally to reserve. It does not
select current versus direct assembly, establish CPU p95/p99 or complete owner/copy/live memory,
or close native/presentation, registry-delivery, packaged cold-author or U29 gates. The passive
native preflight remains locked, without OS-surface children or session intervention.

After this bounded experiment, prioritize the actual-host cost/cold-author/package prerequisites
over another hint variant. The current U24a intake identifies the vNext-only facade source
boundary and explicit experimental delivery of the repaired dependency as concrete prerequisites;
that read-only intake is not packaging evidence or permission to publish remotely.
