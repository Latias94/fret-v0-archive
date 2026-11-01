# U28: bounded recording-buffer ownership experiment

Date: 2026-11-01. Base: `f9903c2a3a7269f4d9f646e919010be96e9cc63f`.
Status: bounded candidate B is selected at diagnostic prototype scope. The final counted control
and candidate pass frozen full-cycle cost gates, core ownership RED/GREEN, sixteen M4/Metal
oracles, complete affected suites and strict lint. No native/release campaign, complete memory
or U26-U29 verdict is accepted. The [evidence receipt](evidence/u28-scene-buffer-2026-11-01/README.md)
preserves the producing tuples, original failures and finite review boundaries.

## Prospective choice and gates

The [preceding owner intake](U26_PROGRESS_2026-11-01_OWNER_ACCOUNTING.md) identifies actual
SceneRecording Vec-to-Arc-slice destination allocations at the consuming SceneChunk boundary.
Rust 1.92's implementation performs a len-sized raw element transfer and frees original capacity.
This is source-implied transfer plus allocation evidence, not measured machine-copy traffic.

The experiment freezes its source/build/workload and choice rules before implementation. Control A
keeps the current compact-slice construction and adds the same scalar observation/harness used by
B. Candidate B keeps one public immutable SceneChunk with two private storage admissions: a shared
owner for the two moved recorded Vecs, or the existing supplied shared slices. Shared-Arc inputs
retain their payload identity. Readers, replay, ordered duplicate text references, fingerprint and
closure validation remain common. No alternate renderer, public product, pool, custom allocator,
unsafe Arc retrofit, extra outer Arc, default/empty rewrite or per-freeze shrink is introduced.

Unbounded Vec retention is rejected before implementation because supported storage-swap/reserve
inputs can carry arbitrarily large unused capacity. B may retain the original Vecs only when ops
are nonempty and each individual buffer satisfies checked `capacity <= 2 * len`. A zero-length
buffer must have zero capacity. Failure of either bound compacts both buffers through the existing
slice conversion; this fallback remains counted. Empty recording conversion still builds its
existing closure and is not replaced by Default.

Selection requires all correctness/custody oracles, no increase in whole-cycle requested bytes at
any scale, and process-global peak no more than 1% above the newly instrumented control at each
scale. These are diagnostic prototype rules, not amendments to publication/live-set, latency or
release budgets. Preserve every failed run and all three independent whole-cycle measurements;
do not choose a favorable subset or relabel old v19 profiles as the new control.

## Observation and proof boundaries

Actual input Vec capacities are read before conversion. Logical payload, new Arc-slice payload,
Recorded/Shared output counts, retained recorded per-stream capacity/spare and actual chunk,
manifest-entry and boundary-fragment-entry sizes are separate scalars. The original
`arc_slice_payload_bytes` keeps its newly constructed Arc-slice meaning; a moved Vec does not
become a newly allocated slice. Shared-slice Vec capacity is unavailable, not zero storage.
Observation version 2 and exact-fixture schema 13 identify the changed evidence representation;
workload 11's authored content and input remain unchanged.

A/B use the same complete initial-publication/nine-frame/diagnostic/close/final-exit/Drop boundary,
with returned code-free evidence still live. Actual render-time scalar observations borrow the
original manifest and preserve same-frame sequence/owner/census association; they add no retained
chunk, Arc clone, op scan or alternate authority. Manifest capacity is measured before a mock clone,
because Vec cloning does not preserve the original capacity. Readbacks/reference submissions and
CPU injected backends retain their original distinct scopes.

These scalars describe shallow referenced storage, not exclusive current/candidate/in-flight/cache
roles, allocator overhead, nested closure/resources, group-own peak, RSS or GPU/native memory.
Recorded controls/Vec descriptors and actual enclosing entry strides remain full-cycle costs.
Numeric resource IDs and Rust clone/Drop do not acknowledge renderer retirement or GPU completion.
The complete current/candidate/in-flight/cache envelope remains a separate required gate.

## Validation ledger

Initial tuple v1-control-a has three complete isolated heap runs (02/03/04) passing on the compact
implementation, with new scalar evidence charged. It is not the final matched control: source
review finds a new host oracle comparing original manifest capacity to retained clone capacity.
Run 05 preserves the actual 17 PASS/1 FAIL result (`4` versus `1`). The corrected helper captures
the original capacity before cloning; this fixes test provenance, not a production storage defect.

Control tuple v2 adds a scalar render-boundary cross-check and prospective ownership tests for A/B.
Its three isolated full cycles (08/09/10) pass, and corrected original-capacity host run 11 passes all
18 cases. Parent command preparation accidentally directs core run 07 and hardware run 12 to the
clean primary checkout, rather than the implementation worktree. Run 07 actually returns exit 4 /
zero tests and is not ownership RED; run 12 passes the older primary-tree hardware family and is
not A's new hardware evidence. Both command/cwd/result records remain. A later ephemeral runner
asserts the exact selected implementation path; it does not change a product gate or source rule.

Before the actual ownership RED, its positive oracle is tightened to check original allocation
pointers before the backing tag, so the failed assertion itself establishes compact A's different
allocation rather than only missing metadata. Final shared test bytes will be frozen for A/B;
all resulting control/profile versions stay separate. A direct compact-conversion counter is also
added before final A freeze, including empty output and conversions preceding later feedback failure.

Correct-cwd core run 13 still returns zero tests from a stale shared-target test artifact left by
07. Its old dependency file lacks the newly added storage-tests source. After the active batch ends,
only this task's two edited core source timestamps are refreshed without changing bytes or deleting
caches; an explicit package manifest forces a fresh implementation-tree compile. Run 19 actually
executes five cases: three PASS/two FAIL. Its first positive fails on the original op-buffer address,
not just a backing tag; the swap case fails the absent Recorded-capacity metadata. Neither zero-test
attempt counts as RED. B's complete core run 21 passes 152 tests, including all five new cases.

Final control A is v3-control-a-counted: actual M4/Metal run 14 passes all sixteen, full-cycle runs
15/16/17 pass, and host 18 passes eighteen. B is frozen v4; the only changed named input among 1,156
is core scene/chunk.rs. All tests, observer fields, source data, workload and profiler boundaries
are identical. B runs 22/23/24 pass complete cycles, hardware 25 passes all sixteen and host 26 passes
eighteen. Strict pixel/reference fixtures, whole equality, resource cleanup, all-dirty work proof
and final exit remain unchanged.

The final B4 affected checks retain their actual selected/skipped scopes:

| Run | Check | Terminal result |
| --- | --- | --- |
| 21 | Complete Core | 152 PASS, zero skipped; all five new storage cases execute. |
| 25 | Required M4/Metal authored oracles | 16 PASS, 53 unrelated tests skipped. |
| 26 | Host frame lifecycle | 18 PASS, zero skipped. |
| 27 / 28 | Complete UI, default / diagnostics | 1,816 / 1,825 PASS, one skipped in each. |
| 29 | Runtime, render contract and host, all targets | 1,332 PASS, zero skipped. |
| 30 / 31 | Facade/probe, plain / heap | 134 PASS in each; 20 / 21 skipped. |
| 32 / 33 | Strict all-target affected Clippy, plain / heap+diagnostics | PASS with warnings denied. |
| 34 / 35 / 47 | Format / non-profiled binary build / actual CLI help | PASS; CLI help is not a native surface run. |
| 36-45 | Source/doc gates | Nine PASS; inherited policy retains 14 failing categories. |
| 46 | Complete WGPU unit/conformance targets | 389 PASS, two skipped. |

The chronological ledger contains 48 terminal commands, including label 13a: 43 exit zero and
five nonzero. The five are original host-oracle failure 05, invalid zero-test attempts 07/13,
actual old-control RED 19, and inherited policy FAIL 39. Wrong-cwd hardware success 12 also remains
invalid as new-control evidence. The unchanged own-base policy passes; this does not retire the
14 inherited categories or turn the entire release graph green. Review snapshots and named-file
custody preserve what was actually read, rather than claiming complete compiler provenance.

## Diagnostic full-cycle comparison

Each entry is one isolated full process and one nine-frame journey under the frozen observer-
enabled test profile. Six direct DHAT sums match every receipt; all nine render-time witnesses
match same-frame UI counts. This is not a release five-pair timing series.

| Entire complement N | Control A requested bytes | Candidate B requested bytes | Requested reduction bytes | A global peak bytes | B global peak bytes |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 16,331,840 | 15,371,976 | 959,864 | 1,964,391 | 1,964,359 |
| 1,000 | 145,624,494 | 135,957,102 | 9,667,392 | 14,880,135 | 14,880,135 |
| 10,000 | 1,729,660,717 | 1,632,918,325 | 96,742,392 | 158,473,965 | 158,473,933 |

All three requested-byte gates pass. Integer `100 * B_peak <= 101 * A_peak` passes at every scale;
the 0/32-byte peak differences are not a meaningful improvement claim. Every end observation is
33,597 tracked bytes/153 blocks with returned evidence alive. New scalar evidence changes that
end value relative to older tuples; it is not a leak or complete deep live set.

At each scale, A has eighteen direct op/index Arc-slice allocation events. B instead has nine
two-Vec Arc control allocations totaling 576 requested bytes. These selected origins account for
the entire observed requested-byte and nine-event differences; the remaining unclassified
requested-byte/event sums match. Equal aggregate remainders do not prove identical lifetimes or
stacks. The selected origins contribute zero at process-global peak and profile end, so the tiny
peak differences are not attributed to those allocations.

B's actual chunk/manifest-entry/boundary-fragment-entry strides are 352/384/384 bytes, unchanged
from A on this producing build. Retained Vec storage, rather than inline growth, is the tradeoff:

| N, first driven frame | Actual op/index capacities | Recorded capacity bytes | Logical payload bytes | Retained spare bytes |
| ---: | --- | ---: | ---: | ---: |
| 100 | 256 / 64 | 157,184 | 105,044 | 52,140 |
| 1,000 | 2,048 / 512 | 1,257,472 | 1,072,544 | 184,928 |
| 10,000 | 32,768 / 8,192 | 20,119,552 | 10,747,544 | 9,372,008 |

These are references at the first frame, not simultaneous current/candidate/in-flight/cache totals
or per-group peaks. All nine measured B frames use Recorded output and zero compact conversions,
with actual per-buffer bounds checked; oversized/empty and supplied-slice controls separately
exercise compact fallback. No fixture is changed to force every supported workload to Recorded.
The experiment does not remove full paint visits or copies/allocations in other stages. It also
adds scalar fields to always-present cost storage; both A/B include that instrumentation footprint,
while uninstrumented release comparisons against the original source remain required.

## Remaining admission

This experiment does not eliminate paint Vec growth, fingerprint/closure work, complete scene
traversal, directory/retirement costs or unrelated full inventories. The selected bounded owner
retains the affected correctness/lint gates and the prospective capacity fallback; a release
campaign must freeze a new machine/profile/font tuple. The latest read-only console preflight
at 2026-11-01T14:46:55Z remains locked, with no session intervention or native surface attempt.
Actual OS surfaces/input, complete owner/copy/live-set reporting, same-host compact
reference, diagnostics-off release five-pair campaigns, packaged cold authors and the U29 product
investment decision remain open. No Continue or full U26/U27/U28/U18a/U24a verdict follows here.
