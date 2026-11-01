# U26: two-Window Entity occurrence transfer

Date: 2026-11-01. Base: `281975b046cc7fe5bdf3019e06187ec27de2eb83`.
Status: bounded real-lifecycle CPU, strict M4/Metal GPU, affected acceptance and independent
source-review/custody PASS. Native multi-Window CLI/OS surfaces, recovery and U26-U29 stay open.

The App-scoped location Resource owns exactly one ordinary Movable Entity. Each Window root
owns a separate Local Entity; both roots observe the location and create their child occurrence
through normal View lowering. Each Window provisions a distinct Window-only ScopeStamp, initially
A=11 and B=22, through the existing initial-resource/static-root adapter. Movable rendering and
its actual activation handler read that scoped Resource. No raw Application or executor bridge,
new control-plane noun, cross-Window mutation API or compatibility route is introduced.

The frozen 320x240, 1x journey first opens only A, handles setup input and creates its Local plus
Movable. Only then does target-install admission register/bind B and publish its own one-root
initial family. B setup creates its Local without recreating or moving the existing child. Every
label has a declared absolute zero origin and sixteen-DIP line box so an independent fixed-font
Renderer can author reference geometry without reading actual layout.

Two eight-action cycles bump the child in A, bump Local A, move to B, click the now-empty old A
coordinate, bump the child in B, update A's scoped value, bump Local B, and move back to A.
Each logical action explicitly drives the input target first and its sibling second. Both frame
observations remain in accounting, including the intermediate cross-Window state. One-Window
publication is atomic; simultaneous visibility across Windows is not promised. No stabilization
or retry frame is accepted for a steady action.

After four startup/setup plus 32 requested UI frames, the child is back in A with count four,
Local A/B counts two each, scope values 13/22 and move revision four. B closes with acknowledgment;
closed-Window input must reject. A then handles another child click in frame37, preserving the
same Entity identity and reading scope13. A closes and consuming final exit releases each Local
and the App-owned child exactly once. Coordinate-based old-source inactivity is behavioral
evidence, not a direct stale HandlerId invocation proof. Actual callback/read snapshots are not
raw committed-membership identities. Existing owner fencing tests retain their own narrower scope.

CPU01 executes the complete 37-frame lifecycle sequence through the real publication/layout/paint
owners and injected GPU services successfully. Candidate v2 records the actual child handler's
Window Resource read as well, rather than discarding that read; CPU02 passes the added A/B/after-
close scope assertions. Hardware07 executes that journey with a separate literal reference
Renderer, exact whole-image scope/count/presence references and actual resource acknowledgments.
Hardware08 passes all thirteen font/native-manifest cases; final lint-style source v6 is separately
executed in hardware13, also thirteen PASS. No runtime result is inferred from source review.

## Reference failures and actual GPU evidence

Original hardware03 rejects frame1: 757 header-region pixels differ, including root edges. The
literal reference uses black clear while NativeLifecyclePort creates RenderFrame with the backend-
neutral default `(0.08,0.09,0.10,1)` as f32. V4 freezes those source-contract values independently,
preserving exact f32-to-f64 conversion. Hardware04 then retains 363 text-region mismatches, also
reproduced by diagnostic05/06. Capturing the existing text-dump file across the two renderers shows
the first common glyph's y=2.135254 in the reference versus 2.729004 in UI. The reference omitted
ordinary UI Text's explicit FixedFromStyle line-height policy and inherited core TextStyle's
ExpandToFit default. V5 fixes that field; every geometry/state/event/frame/RGBA assertion remains.
These are reference-specification errors; no framework painter change or tolerance increase is
used. Diagnostic file snapshots retain two complete versions but are not a full queue-history
capture or performance measurement.

Hardware07/08 pass 37 actual UI Renderer submissions/readbacks with separate readback-copy
submissions: A19 and B18. The 23 independent literal states are rendered and read back before
either UI renderer starts, with 23 separate copy submissions. The explicit totals including
references are sixty Renderer calls, sixty readbacks and sixty copies; these do not count every
internal upload/queue operation. Two actual Renderers use clones of the same Device/Queue and
independent text atlases. Every intermediate frame has its own global1..37 identity, target,
target/binding generations, scope, snapshots, actual owner work and Renderer work. Coordinates
remain exact across transfer; opening B does not author A. Six fixed regions partition the entire
320x240 image, so no edge, retired-source row or tail pixel is excluded. Numeric glyph masks
change for child/local/scope values; old-coordinate clicks leave both images unchanged.

Both Window releases observe zero live text, one release acknowledgment and one target/Renderer
drop. Local drops are [1,1], the App-owned child drops exactly once after consuming final exit,
and A's final child count five still reads scope13 after B closes. This synchronous completion
fixture does not establish in-flight resource bounds, physical scanout or a full live-set census.

## Costs and affected acceptance

The selected first child update (frame5) mounts eighteen records, assembles eighteen scene ops /
11,056 logical Arc payload bytes, misses whole encoding, encodes three quads/five texts/ten stack
ops and requests 6,320 named geometry-write payload bytes. Its unchanged B presentation (frame6)
mounts fifteen records and hits encoding with zero ops encoded, but still requests 4,656 geometry
bytes. During A-only scope update (frame15/16), B's unchanged eighteen-record frame similarly hits
encoding and requests 6,320 geometry bytes. The first transfer pair (frame9/10) reports no full-root
fallback but still assembles fourteen/eighteen ops and writes 4,656/6,320 bytes. These are bounded
test-profile observations, not a physical-reuse, zero-work, release-timing or complete-memory claim.

V5 complete heap and unprofiled facade/probe configurations09/10 pass 122 tests each with seventeen
manual skips each. Lint11 rejects six ordinary style diagnostics: three unequal hex groups and
three index loops. V6 changes only equal-valued literal spelling and enumerate loops in two test
files. Final hardware13 passes thirteen, consumers14/15 pass 122 each with seventeen manual skips
each, strict lint16 and format17 pass. The source supplement finds no new confirmed P0-P2.
No runtime/UI/host/renderer production source, dependency, toolchain, font, scanner or policy rule
is changed. Earlier complete owner tests remain historical at their exact source/configuration;
this slice does not rerun or relabel them. Native 8-root opt-level=0 stack failure and inherited
fourteen-category workstream surface debt remain open.

This source is currently a shared test fixture and actual-GPU integration journey. It does not
add a native CLI scenario or reclassify the existing CLI schemas/workload versions. The resulting
native multi-Window path still needs connection and OS execution before U26 admission. Full memory,
in-flight retirement, release costs and U26-U29 disposition remain open.

## Recovery intake boundary

Independent bounded source inspection identifies that the existing Rebind disposition recreates
a surface binding while retaining the same WgpuBackend, Device/Queue, Renderer and service
namespace. This matches RenderBackend's surface-release contract; a new binding generation is not
proof of a new Device. The default bootstrap additionally retains prebound coordinates after
consuming its first surface; source inspection predicts rejection of the next binding generation.
Neither finding has been executed or repaired in this transfer slice.

Real wgpu `Device::destroy()` plus an observed `DeviceLostReason::Destroyed` can witness intentional
device invalidation, not an uncontrolled physical driver reset. It must notify the current host
owner and preserve exact resource/target custody through the declared outcome. ADR 0338 explicitly
allows rebind, host-target recreation, or quarantine/restart; absence of an in-process whole-family
rebuild API is therefore not a requirement to invent one. A same-owner replacement claim would
require a fresh Device/Queue/Renderer family and completed frame with new resources; a restart
claim must prove the existing recovery/supervisor handoff and replacement-process behavior.
Constructing an unrelated backend or injecting RebindRequired proves neither. The next recovery
slice must select and execute the contract's outcome without weakening resource identities or
introducing a parallel lifecycle owner. Deferred in-process live-code work remains out of scope.

## Review and evidence custody

Independent frozen v2 review finds no confirmed P0-P2 in the four original fixture/test deltas.
V3 GPU review independently identifies the black-clear P2. V4 resolves that finding; v5 inspects
and confirms the ordinary fixed-line-height policy correction. The v6 equal-valued literals and
three iterator conversions retain the same side/order/acceptance values, with no new confirmed
P0-P2. Original reports retain their original identities and make no runtime PASS claim. Parent
custody18 verifies all 845 named current inputs, six final Rust deltas, 32 version snapshots and
74 recorded source-review reads, distinguishing metadata, ranges, full reviewed new files and
hash-only checks. The independent recovery intake's 41 repository, nine pinned local registry
sources and three cached archives match their exact base/checksums; registry source bytes also
match the locked archives. This is finite source/read custody, not complete shader/external/binary
provenance or proof that a source-derived recovery inference was executed. All agents are closed.

Layering19, topology20, own-base21 and retained-debt23 pass. The inherited workstream surface22
remains FAIL in fourteen categories; no rule or scanner change hides that debt. Cargo is serial,
one job, Rust 1.92, locked/offline, incremental disabled and the main target reused. Only fret-ui
test/dev debug symbols are omitted; every run retains default optimization. Console preflight at
2026-11-01T06:10:17Z remains locked. No native OS-surface execution or CLI transfer integration is
claimed. The [raw receipt](evidence/u26-window-transfer-2026-11-01/README.md) retains all failures,
reference amendments, actual frame/copy work and source-review records.

| Parent-executed check | Outcome |
| --- | --- |
| Injected lifecycle01 / handler-scope02 | One PASS each, complete 37-frame journey |
| Hardware03, original black-clear reference | FAIL at initial header; retained |
| Hardware04 and diagnostics05/06, explicit native clear | FAIL at initial text policy; retained |
| Hardware07, explicit FixedFromStyle reference | One PASS, all 37 UI frames/23 references |
| Complete required hardware08 and final13 | Thirteen PASS each, forty unselected |
| Both consumers09/10 and final14/15 | 122 PASS/seventeen manual skips each |
| Strict lint11 | FAIL on six style diagnostics; retained |
| Strict final lint16 and format12/17 | PASS |
| Input/review/recovery-source custody18 | PASS in the finite scope above |
| Layering19, topology20, own-base21, retained-debt23 | PASS |
| Inherited workstream surface22 | Unchanged fourteen-category FAIL |

The test-only journey advances the lifecycle evidence, but the native dynamic-Window API/CLI,
actual OS surfaces/input, device-loss/rebind/restart and full memory/release campaign remain
required. U26-U29 status is active; this slice does not narrow their completion conditions.
