# U27: NodeStore ownership and total-cost experiment

Status: Do not adopt the current prototype. Production keeps the existing node storage and full
node inventories. The isolated prototype and all measured results remain available as evidence.
U26/U27/U28/U18a/U24a/U29 remain open.

Date: 2026-10-31 (Asia/Shanghai).
Common comparison base: `eb7e37ad258f370dc69b7982626cb7743732936e`.

## Hypothesis and ownership boundary

The prototype attempts to replace the ordinary phase's node-value scan with maintained private
storage classification. A private NodeStore owns both the actual SlotMap and one Rc census owner;
mutable callers receive closed metadata projections or a restricted mutable kernel view. Owned
leases block inventories through exact restore, installation or successful destruction. Panic,
forgotten custody, wrong owner/generation and ambiguous cleanup remain incomplete. Shared scroll
handles stay Unknown and use the original actual-value oracle without promotion after success.

Only a quiescent all-Stable store may omit its node-value loop. Unknown uses the original scan;
borrowed/poisoned/closed/inconsistent custody rejects without scanning around the blocker. Other
tree fields, deferred kernels and default/destructive full oracles remain. Frame sealing supplies
no node authority. Two actual-path counters distinguish reached summaries from full node oracles.

The first design with only slot counts is rejected because equal counts do not establish actual
map membership. Independent review of the storage prototype finds a second concrete escape:
`&mut NodeKernel` permits `mem::replace` to retain an original kernel outside its counted lease.
The restricted view closes that mutable capability; three replacement probes fail with E0596,
and a private-field probe fails with E0616. Original source, reports and exact restoration receipts
remain. These expected compiler failures are negative evidence, not broken shipping tests.

Intentional deferral still has a narrower contract. Its receiver must be the already audited
deferred/retired owner and keep the actual value through fault, cleanup and retirement. The raw
Vec parameter does not authenticate arbitrary receiving owners: a local Vec/pop/forget
counterexample evades both full and ordinary scans. The reviewed production callers select real
deferred/retired products; no current reachable bad receiver was found. The review accepts that
bounded caller contract, not universal API encapsulation or a new generic transfer framework.

## Executed safety and footprint observations

The initial private storage/M1 version passes strict all-target UI Clippy, 65 focused
custody/physical/transfer tests and one explicit layout/work test. The four compiler-negative
probes reject the intended attacks and restore the exact original file. The later ordinary-query
version has independent source review without a must-fix and passes strict UI/probe Clippy.
Its new dependency unit-test suite and complete default/diagnostics/lifecycle matrix have not run.
The actual workload executes that ordinary path during the cost trials; this is not a substitute
for those unrun safety gates, and no source-only review is labeled runtime acceptance.

Build-specific sizes from the earlier private-owner test are Node 400 bytes versus the previous
384, metadata 368, kernel slot 32, store 40, census owner 112 and lease 40. One Rc owner is created
per store, with no per-node Rc. Sixteen controlled borrow/restore operations produce sixteen takes,
sixteen installs and seventeen total classifications including insertion. These are concrete
source-event counters and inline sizes, not allocator requests or a complete live set. The later
ordinary-query representation does not change those storage fields, but no new ABI measurement
or complete heap campaign is inferred from that source fact.

## Matched workload and observation controls

Both variants use the same checked seven-action CPU workload: startup, create panel, local edit,
all-dirty twice, unchanged, and pointer-only. Both keep real authoring, native lifecycle,
publication, layout, paint, complete Window manifest assembly, semantic background capture,
Window close and explicit final exit. Rendering uses NullRenderServices and an injected backend;
there is no OS surface or actual GPU in these timing trials.

The probe adds one ignored no-heap timing test. Each process runs one explicit warmup cycle and
one measured complete cycle. Frame time starts before input enqueue and ends at successful
`drive_window` return. Complete-cycle time also includes construction/initial publication,
assertions, retirement, close, final exit and cycle-local handle destruction; scalar evidence
remains alive. JSON/stdout is outside the measured cycle. Total time therefore charges mutation,
classification, Rc maintenance and retirement rather than only the removed scan counter.

Three separately recorded campaigns each predetermine five alternating AB/BA pairs at 100,
1,000 and 10,000 rows: 30 executions per campaign, 90 total, with zero censored samples. All
90 recorded executions pass the existing behavior/close/final-exit assertions. Development and
first release campaigns enable owner measurement; their per-node counts may change optimized
loop execution. They describe the instrumented workload and cannot establish an uninstrumented
production benefit. The later release control disables NativeLifecycleFrameDriver/UI owner
timings and work samples in both variants. Every one of its 210 exported frames has `ui_work`
null; semantic assertions and backend background capture remain active. Candidate-private
CensusWork mutation diagnostics also remain part of that candidate's actual cost. This is not
a claim that every observer is disabled.

The earlier selected custody covers 1,145/1,146 local input paths and the preserved binaries.
Independent review identifies four built local packages missing from that selection: fret-assets,
fret-i18n, fret-perf and fret-text-nav. Their present equality does not repair historical custody.
The later control expands the selection to every tracked/nonignored WIP file in the actual local
compiler-artifact package roots plus prior fonts/config/lock inputs: 1,292/1,293 files. Before/after
hashes and exact executable copies match. Both use the pinned 1.92 compiler, same lock/config,
workload and profile/features. This is local scoped custody, not external dependency/cache/build
attestation; no historical record is overwritten.

## Recorded total costs and non-adoption

Values below divide candidate medians by baseline medians over five processes per variant.
They are descriptive ratios, not median pair ratios, p95 results or significance estimates.
Every raw pair, including slower candidates and slower baselines, remains retained.

| Campaign | Rows | Complete cycle | Local edit | All-dirty | Unchanged | Pointer-only |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Development, owner measurements on | 100 | 1.0349 | 0.9134 | 1.1536 | 1.0387 | 0.9768 |
| Development, owner measurements on | 1,000 | 1.0132 | 0.9374 | 1.0309 | 0.9731 | 1.0165 |
| Development, owner measurements on | 10,000 | 0.9823 | 0.9745 | 0.9441 | 0.9011 | 0.8426 |
| Release, owner measurements on | 100 | 1.0748 | 1.2173 | 1.0062 | 1.0283 | 1.0073 |
| Release, owner measurements on | 1,000 | 1.0134 | 0.9776 | 1.0041 | 0.9215 | 0.9483 |
| Release, owner measurements on | 10,000 | 1.1001 | 1.0305 | 1.1157 | 0.8728 | 0.8245 |
| Release, UI owner measurements off | 100 | 1.0178 | 1.0049 | 0.9792 | 0.9712 | 0.9843 |
| Release, UI owner measurements off | 1,000 | 0.9956 | 0.8994 | 1.0057 | 0.9313 | 0.9500 |
| Release, UI owner measurements off | 10,000 | 0.9958 | 1.0044 | 0.9903 | 0.8626 | 0.8667 |

The observed local query reaches four summaries and zero node visits, but the complete cost
does not show stable sparse-edit or total-cycle gains across scales. In the final control,
four of five 10,000-row local-edit pairs are slower. Unchanged/pointer paths improve in several
larger samples, while candidate storage, mutation accounting and complexity increase. The two
release campaigns have different harness representations and execution histories; subtracting
their times cannot isolate clock overhead or explain the earlier all-dirty regression causally.

Do not integrate this NodeStore/query representation. Preserve its source and failure/cost
history and continue the independent public-native/package dependency. No thresholds are
changed, no slower sample is removed, and no claim is made that every possible maintained-proof
design is ineffective. The shipping node scan stays until a separate bounded design has better
net evidence. Full heap/copy/live-set and all unrun candidate safety gates stay unverified; an
unadopted prototype does not need to be represented as a production feature awaiting cleanup.

Independent review of the final control confirms all 1,292/1,293 selected source hashes, matched
harness, artifact configuration, executable copies and before/after custody. It verifies all 30
executions, all 210 explicit null owner samples and the complete eight-interval/five-pair arithmetic.
The medians of paired candidate/baseline ratios for local edit are 0.977677 / 0.928378 / 1.009681;
complete-cycle paired medians are 0.994616 / 0.994036 / 1.000485 at the three scales. Those are
distinct from the ratio-of-variant-medians table above; neither statistic establishes an all-scale
win. The independent disposition supports non-adoption. Its source-coverage and observer limits
remain explicit, with no complete memory or candidate safety acceptance inferred.

The final control preserves these release executables:

- Baseline: `555b9024a9209dc35f1b2bc681c970f75ce65a5c0ff6cff65e7ceddd988a33f7`.
- Candidate: `49c2c779416f74d712ae52e4b178f71025555aff00ad8088e456772a8a81ee25`.

The accepted repository change is limited to the probe's timing/optional-owner-observation
test harness and these experiment records. Default and heap-feature probe suites each pass
16 tests with seven manual skips; strict all-target Clippy passes in both profiles. The new
disabled-owner regression passes directly from both release executables. A focused existing
heap-export regression also passes at 1,000 rows, retaining 19,031,102 bytes / 4,857 requests
and successful subsequent close/final exit. It verifies export behavior after making owner
costs optional; it is not a new paired heap or complete-live-set campaign. Formatting, ADR,
workstream and skills checks pass. Unrelated suites and the unadopted query's new dependency
unit tests are not represented as executed.

## Repro and retained evidence

`u27_injected_backend_unprofiled_total_cycle_evidence` reuses the existing cycle and rejects
the heap feature by compilation. `FRET_U27_COST_ROWS` selects 1..=10,000 and
`FRET_U27_OWNER_MEASUREMENTS=0` disables the UI owner observations. Run it as an ignored exact
test from a preserved no-heap release executable, with `--nocapture --test-threads=1`.
The archived comparison protocols declare all sample labels/order before execution and stop
on failure without retrying or discarding a sample. They remain research evidence, not normal
CI performance thresholds or an expansion of the release validator.

`evidence/u27-node-store-experiment-2026-10-31/raw-validation.zip` retains original and repaired
prototype source snapshots/reviews, exact harness histories, build receipts, selected manifests,
all three timing campaigns and their failures/observer limits, calculations and final validation.
Executable copies stay outside the repository archive; their recorded hashes and compiler
artifacts remain. Every archive entry is checked against original size, digest and bytes, with
the archive hash in `archive-integrity.json`. No isolated prototype file is deleted or reverted.

This bounded non-adoption is not the U29 Continue/Simplify/Narrow product decision. U26 actual-host
release tuple, 120-frame warmup/600-frame steady cases, five complete pairs, full memory costs,
U18a presentation/lifetime and U24a packaged cold authors remain required for the long-term goal.
