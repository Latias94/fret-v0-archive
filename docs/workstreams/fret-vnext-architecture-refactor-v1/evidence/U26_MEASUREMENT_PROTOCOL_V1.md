# U26 measurement protocol v1

Status: Draft; campaign admission is not complete. No baseline result is declared here.

Date: 2026-10-29

Authority: the [plan's cost protocol](../../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md#cost-protocol-and-decision-budgets)
and [ADR 0345](../../../adr/0345-incremental-window-products-and-scene-execution.md).
This protocol fixes proposed engineering targets before product optimization. Admission requires
the exact instrumentation source commit, complete scenario implementations, and measurement tuple
below; a draft cannot support U26 completion or a U29 decision.

## Reference environment and admission

The initial reference machine was inspected locally: Apple M4, Mac16,10, 10 CPU cores, 16 GiB
physical memory, macOS 27.0, Metal, and an external 1920 × 1080 display at 120 Hz. Receipts record
the rendered surface's physical size, scale factor, and metrics revision separately from display
resolution. The display refresh rate is not a physical presentation timestamp.
Integration source `e7b7224e4f` is the starting point, not the final instrumentation baseline.
Historical preparation clause, superseded prospectively on 2026-11-02: use the same temporary
`caffeinate -d -u` child-process assertion on both sides. Earlier raw runs retain their original
environment and outcomes; they are not relabeled by this amendment.

Future native admission uses only a fresh passive unlocked/on-console preflight, as frozen in the
[direct reference contract](../U28_DIRECT_COMPACT_REFERENCE_CONTRACT_2026-11-02.md).
Do not wake, unlock, run caffeinate, or otherwise intervene in the session. Stop admission when
the required environment is lost and preserve the attempt. Record drawable/occlusion failures
as failures. Neither a preflight nor a display state waives actual completed-frame checks.

Before the first admitted run, record all of:

- Source commit, clean tracked state, Cargo.lock SHA-256, `rustc -Vv`, Cargo version, and target.
- Release profile and effective build configuration; no dependency or toolchain upgrade inside a pair.
- Adapter/backend, OS, display configuration, Window size/scale, fonts and resolved font sources.
- Scenario version, actual mounted element count, logical data count, input sequence, and sample bounds.
- Executable SHA-256, command line, diagnostics mode, clock boundaries, frame queue bound, and budgets.
- CPU/GPU/RSS sampling method and any known omissions. An unavailable required counter prevents admission.

The probe's optional `heap-profile` feature supplies standard process-wide Rust allocator
observations for separately identified diagnostic runs. An unprofiled timing build must omit that
feature entirely, even when the feature-enabled executable would leave its Profiler inactive.
These counters include instrumentation and reallocation accounting; they do not substitute for
owner live sets, native/GPU memory, RSS or copied bytes.

Keep all raw receipts, including failure and invalidation receipts. CI integration runs and development
debug runs remain separate from the release measurement campaign. The integration probe's `--rows`
is a row count; it cannot be relabeled as a measured physical element count.

## Workload matrix

Use one fixed workload implementation and font/content set on each side of a comparison.

| Scenario | Controlled input and scale | Evidence boundary |
| --- | --- | --- |
| Cold first frame | New process, fixed 960 × 640 physical surface | Startup, publication, render, present call, completion observation; excluded from steady percentiles |
| Unchanged present | No state mutation, fixed content | Every requested/presented frame and work counters |
| Sparse child edit | One independently owned panel changes; 100/1,000/10,000 untouched mounted elements | One logical revision to its corresponding presented/completed frame; fixed panel damage |
| Pointer only | Fixed pointer movement sequence without state mutation | Input, routing, publication decision, and presentation work |
| Typing/IME | Fixed text, selection, composition, commit, and cancellation sequence | Text/IME state, geometry, pixels, and corresponding frame |
| Scroll/virtualization | Fixed visible rows; 100/1,000/10,000 logical rows; fixed scroll sequence | Visible count, realized products, reflow, cache/queue work, and frame |
| Overlay | Open, nest, focus, dismiss using fixed controls | Focus/interaction outcomes, ordered pixels, and resource release |
| Global change | Predetermined resize and theme transitions | New metrics/theme revision's corresponding frame and invalidation work |
| Resource change | One unrelated image generation changes; fixed external render target | Resource generation, unchanged content work, pixels, upload bytes |
| Lifecycle | Open second Window, move/rebind Entity scope, close, recover device | Exact owner/target generations, release acknowledgements, live-set envelope |
| All dirty | Predetermined whole-scene mutation at each mounted scale | Full assembly reference, candidate cost, and ordered pixels |

The initial integration app implemented startup, sparse child clicks, resize, and close. Its
[schema 3 accounting slice](../U26_PROGRESS_2026-10-29_INPUT_ACCOUNTING.md) also implements explicit
unchanged-present and pointer-only requests with report/lifecycle proofs; actual-GPU export for
those scenarios was unverified at that slice. The [subsequent six actual schema 3 integrations](u26-schema3-gpu-2026-10-30/README.md)
exercise all three scenarios in both diagnostic modes, but their development/dirty/short-sample
tuple is not admitted under this protocol. The remaining rows require implementation and validation
before this matrix is admitted. Injected
backends prove lifecycle behavior separately; they cannot substitute for actual GPU rows.

The current workload version 2 also implements an `all-dirty` root-plus-child mutation with fixed
keyed topology. Its newly changed content starts a new workload tuple; historical receipts without
that version must not be reused as its comparative baseline. Scenario implementation alone does
not admit release timing, compact-reference comparisons, or the remaining workload matrix.

The later [native-manifest input cutover](../U18A_PROGRESS_2026-10-31_NATIVE_MANIFEST.md)
records workload version 3 and GPU receipt schema 4: complete Window scene assembly belongs to
the UI owner and is counted separately from paint. Historical version 2 FlatCompat costs retain
their original scope. A version 3 release campaign requires a new frozen tuple; these attribution
and input changes neither admit a campaign nor alter the predetermined sampling or decision caps.

The later [connected scroll-results slice](../U26_PROGRESS_2026-11-01_SCROLL_RESULTS.md) uses
workload version 4 / schema 5 only for that opt-in scenario. Its physically mounted keyed rows,
real wheel dispatch and independent panel-edit continuity pass injected correctness; required
Metal texture-target pixels prove glyph translation, clipping and exact scroll-back. This is
not the matrix's fixed-visible-row virtualization scale, an exact 100/1,000/10,000 mounted-element
campaign, or an OS-surface receipt. Request/frame association has source and synthetic-ledger
proof, while native receipt execution remains open. The other four scenarios retain version 3 /
schema 4 and their scripts, but the typed composition branch changes internal authoring
coordinates; earlier non-scroll receipts are not same-source performance controls. This
integration evidence changes neither the workload matrix nor its admission and budget gates.

A subsequent [bounded native scroll attempt](u26-native-scroll-surface-attempt-2026-11-01/README.md)
on clean `ebd54ba3e4` creates a real Metal surface but fails its first drawable acquisition with
`SurfaceAcquireFailed { source: Other }` under the recorded locked-console state. It presents
zero frames and admits zero scripted inputs. Bootstrap font configuration, exact source/binary
identity and normal failure exit are retained; successful native completion/presentation and
resolved first-frame fonts remain unverified. This failed integration is not a cost sample.

The later [controlled-text receiver slice](../U26_PROGRESS_2026-11-01_CONTROLLED_TEXT_RECEIVER.md)
adds an opt-in View-owned field/mirror with portable input and actual M4/Metal offscreen oracles.
It does not add a CLI text scenario or a native OS text-client receipt. Its common kernel slot
raises the observed 64-bit inline size from 992 to 1,000 bytes even when the field is absent;
text proposal staging, topology proofs, geometry and retirement also remain total-cost work.
Earlier non-text receipts are therefore not a same-source cost control for this implementation.
A text campaign still needs a prospectively frozen scenario/input/frame tuple. No sampling,
budget or admission rule changes, and no release/memory campaign passes through this slice.

The later [native input-turn](../U26_PROGRESS_2026-11-01_NATIVE_TEXT_INGRESS.md) and
[present-bound IME-feedback](../U26_PROGRESS_2026-11-01_NATIVE_IME_FEEDBACK.md) mechanisms change
the native host tuple again. Input-clock/queue continuation, current-paint focus/caret capture,
provenance comparison, feedback cloning and presentation/target storage are total frame work,
including when no new authoring occurs. The feedback owner checks are not a native typing CLI
scenario, an OS input-method receipt or a timing baseline. Freeze the resulting source and its
complete native workload before comparing costs; retain earlier receipts with their original
source scope and keep all sampling, memory and deadline requirements unchanged.

The prospective [typing/IME CLI slice](../U26_PROGRESS_2026-11-01_TYPING_IME_PROBE.md) freezes
eight portable-input requests per bounded text cycle before implementation: input, reverse
selection, preedit, commit/echo, another preedit, cancellation, ordinary post-cancel input and
clear. Its version 5 / schema 6 committed-state oracle must capture actual draft, authored
mirror and edit count at the corresponding redraw and validate that frozen frame at completion.
Each preedit request also includes ordinary text that active composition must consume without
committing; this rejects an ignored-preedit substitute while retaining the eight-request cycle.
It is not an independent marked-range/caret/pixel oracle or a native OS input-method receipt;
those obligations remain part of the matrix. Warmup/measured counts must be multiples of eight,
which preserves the original 120/600 minimums. Scenario implementation and injected correctness
alone do not admit a native run, release timing, memory campaign or the full workload matrix.

The prospective [native mouse connection](../U26_PROGRESS_2026-11-01_NATIVE_POINTER.md) adds
coordinate validation, per-Window click/button state, native event translation and ordered
portable metrics barriers during renderer rebind. These operations and retained values belong
to total host cost even though the existing scripted probe injects portable pointer events.
Injected native-event correctness is separate from live OS acquisition and cannot admit the
actual-host or timing tuple. Preserve earlier receipts with their original source; freeze this
resulting native host before comparative measurement. The later resize correction retains two
small per-target input/layout geometry values, prepares input layout only when that geometry
changes, and rejects a width-only manual shortcut on height changes. Its scale/size packet adds
one portable event per admitted native scale transition. All of this remains total host/UI cost,
including click/history invalidation at each accepted scale callback even if scale returns
before the next pointer event. This is not a measured improvement or a waiver for full-visit/byte/live-set reporting. Sampling and
memory budgets are unchanged.


The later [typing state/Unicode pixel slice](../U26_PROGRESS_2026-11-01_TYPING_ORACLES.md)
prospectively extends only the explicit bundled-font tuple to `probe-ui-cjk-emoji-v1`. It uses
the existing six default faces plus the existing CJK and emoji bundles, eight faces/six families,
with system fonts disabled. Those two asset inputs add 15,801,492 bytes; loading, shaping and cache
costs remain in total work/memory. The dependencies also change the binary's source inputs without
the runtime flag; asset sums do not measure executable size or RSS. Original six-face coverage actually fails the fixed script;
subsequent zero-missing font preparation and offscreen pixels do not admit native timing. The
eight input requests, workload/schema and sampling/budgets are unchanged. Earlier default-subset
receipts retain their original tuple and are not comparative controls for this font/source state.


The later [exact field reference](../U26_PROGRESS_2026-11-01_TYPING_GEOMETRY.md) changes only
test-side evidence: eleven independent literal SceneOp texture submissions compare exact field
pixels and isolated negative controls. They are separate from the existing19 Workbench/two mirror
lifecycle presentations and are excluded from timing claims. The actual Workbench, native frame
driver, eight-request script, font tuple and report schema are unchanged. A source receipt still
does not identify an executable or admit any native release/memory comparison.

The [connected nested-overlay workload](../U26_PROGRESS_2026-11-01_NESTED_OVERLAY.md) introduces
workload version 6 / schema 7 only for `nested-overlay`. Its sixteen-request cycle opens/nests
Dialogs through Workbench controls, activates autofocus/restored targets with complete Enter
packets, dismisses topmost layers with Escape/outside presses, and explicitly closes both levels.
An outside press over a lower control must not activate it. Each synchronous native redraw freezes
open/action/dismiss/close state and reasons only for its single presented frame; validation occurs
at that exact frame's GPU completion. Warmup and measured counts must each be multiples of sixteen.
Any admitted campaign must therefore meet the existing minima with whole cycles (at least 128
warmup and 608 measured requests), preserving all sampling, pairing and deadline obligations.
The new scenario, typed focus fix and added scalar observations require a new frozen source/build
tuple; historical scenario versions describe their own receipts, not a reusable timing control.
Offscreen correctness and injected lifecycle results cannot substitute for native surface export,
complete workload/scales, allocation/copy/live-set admission or a U29 disposition.

The [global Theme/resize workload](../U26_PROGRESS_2026-11-01_GLOBAL_CHANGE.md) introduces
workload version 7 / schema 8 for `global-change` only. The four-request cycle changes the actual
App-scoped Theme through a real child control, narrows physical size to 800x560, restores the base
Theme and restores 960x640. Warmup and measured counts must be multiples of four. The existing
minimums of 120 warmup/600 measured requests already form whole cycles; pairing and budgets do
not change. Theme internal content revision, Resource dependency revision and renderer metrics
revision remain distinct. Corresponding-frame semantic snapshots and strict resize size/revision
stamping do not replace actual geometric/pixel evidence or a native OS-surface receipt. This
source adds scalar report and optional Entity storage, requiring a fresh frozen cost tuple for
all scenario comparisons. Existing content versions do not identify the changed executable.

The [unrelated-image workload](../U26_PROGRESS_2026-11-01_UNRELATED_IMAGE.md) introduces workload
8 / schema 9 for that scenario only. One owned image alternates actual 128x32 green/64x32 red
replacements while a separate fixed viewport remains unchanged. Two requests form one cycle;
the existing 120 warmup/600 measured minima already form whole cycles and all pairing/budget rules
remain. Actual owner registry generations are diagnostic scalar observations, separate from
accepted sequence and explicit aligned upload bytes. Diagnostic-off timing builds omit generation
observations rather than synthesizing them. Test-only source copies, the unchanged presentation
control and standalone registered-view projections remain separate from native logical requests.
The observed global-image-key encoding misses and whole-geometry uploads remain open cost gaps.
Current correctness receipts do not supply a native schema 9 OS-surface run, release timing/copy/
live-set admission or the remaining workload matrix. Added diagnostic/optional-owner storage
requires a fresh frozen source/executable tuple even for existing scenario versions.

The [fixed-visible virtualization workload](../U26_PROGRESS_2026-11-01_VIRTUAL_RESULTS.md) adds
workload 9 / schema 10 for that scenario. Logical count is exactly 100/1,000/10,000 while the
440-DIP viewport keeps twenty 22-DIP rows visible. The frozen eight-request cycle uses wheel,
local edits, End/Start controls and scroll restoration; the existing 120 warmup/600 measured
minimums form complete cycles and all sampling/decision budgets remain unchanged. At most sixteen
additional setup redraws await new completed frame identities and stay in accounting. Each steady
request must be correct in its own frame, without a repair redraw. Callback indices, actual mounted
records and literal GPU pixels are separate observations; callbacks are not a raw committed
membership product. Complete immutable key validation remains O(N). Extra ordinary Text scene
transforms preserve the baseline at large offsets and remain part of total assembly/encoding work.
These owner, observer and executable changes require a new frozen cost tuple for every scenario.
The required-adapter offscreen correctness case and bounded mounted rows do not admit native
schema 10 OS surfaces, diagnostics-off release costs, complete memory or the remaining matrix.

The [two-Window transfer integration](../U26_PROGRESS_2026-11-01_WINDOW_TRANSFER.md) is a separate
cfg(test) actual-GPU journey and does not change native CLI schemas or versions. It executes 37 UI
frames (four startup/setup, two per sixteen logical actions, one after sibling close) and 23
independent literal references with separately counted copies. Actual frame/scope/Entity/resource
checks and strict whole-image equality are useful lifecycle evidence, not a native OS-surface,
release-timing or memory campaign. Its count is not a substitute for the 120/600 sampling minima,
five pairs, admitted tuple, or remaining native/recovery rows. Surface rebind and actual Device
loss are distinct; ADR 0338 allows the existing quarantine/restart outcome. Selecting that outcome
requires real loss notification and the declared owner/supervisor evidence, not a fabricated
same-owner replacement or an injected RebindRequired alone. All protocol budgets remain unchanged.

The [reported-health correctness slice](../U26_PROGRESS_2026-11-01_DEVICE_HEALTH.md) subsequently
observes real intentional Device destruction after two completed offscreen UI readbacks. The next
input batch stays queued and the same lifecycle reaches RetainedAtProcessBoundary with honest
blocked-target and per-Window cleanup outcomes. Shared Arc identity is required because native
raw-handle equality can collide across independent Instance registries; both original failures
remain preserved. This is not a physical reset, native handler returned-owner or supervisor child
first-frame proof. Normal-work health polling changes the source/observer tuple, so all future
cost pairs must freeze it. No sampling, budget or remaining native/recovery obligation is waived.

The [initial-publication health slice](../U26_PROGRESS_2026-11-01_INITIAL_DEVICE_HEALTH.md)
adds two initial exact-target admission boundaries without changing the public workload schemas.
It records a required-M4 post-Destroyed authoring RED and a later nonterminal recovery failure;
correctness and terminal custody are validated separately. These checks change the source/observer
tuple and require a new frozen timing baseline. They do not relax any sampling or memory budget,
prove native OS/returned-owner/supervisor execution, or make health atomic with later callbacks.

The [exact mounted-scale integration](../U26_PROGRESS_2026-11-01_EXACT_MOUNTED.md) prospectively
selects workload11/schema12 for an opt-in static fixture. At each named scale N, the entire
unchanged committed-record complement after setup is N, including the explicitly named synthetic
Window scaffold; LocalPanel contributes exactly2 dirty records, complete records=N+2 and authored
records=N+1. All-dirty uses the same non-panel partition/cardinality with changed content. Actual
full tree/record census must establish those roles and every edge; requested rows or count-only
metadata cannot substitute. Count-only timing and full diagnostic inspection report their different
proof/observer boundaries. This clarifies one fixture's denominator without changing any budget,
sampling or admission rule, admitting a native/release campaign, or relabelling historical row-scale
results. The newer versioned lifecycle script remains workload10/schema11 with its separate cold
37-frame destructive boundary, not120/600 steady cost samples.

The [bounded recording-buffer experiment](../U28_PROGRESS_2026-11-01_SCENE_BUFFER.md) starts new
instrumented control/candidate tuples with scene-assembly observation version2 and exact schema13 /
workload11. It separates logical payload, new slices, actual recorded capacities/spare, completed
compact conversions and enclosing entry footprint. Its isolated diagnostic full cycles and temporary
selection gates are not this release campaign, exclusive memory/physical copies or a waiver of any
budget below. Existing non-exact workload versions preserve authored semantics, but their new nested
observation version still starts a different cost tuple. Earlier raw profiles remain historical.

The later [actual native diagnostic matrix](../U26_PROGRESS_2026-11-01_NATIVE_DIAGNOSTIC.md) observes
corresponding GPU callbacks, surface release and exact mounted censuses under an unprofiled
development binary. Its two/four steady sampling and retained late observations do not satisfy
the minima or absolute targets below. The original typing startup font-trace failure remains;
legitimate empty text requires no resolved glyph family, while positive nonempty family evidence
stays mandatory. The bounded validator correction starts a new source tuple. A built release
artifact and prepared but unexecuted locked-console replay provide no release campaign verdict.

The [unique Recorded lifetime observer](../U26_PROGRESS_2026-11-02_RECORDED_STORAGE.md) is another
default-off diagnostic tuple. Its feature-enabled guard/atomic/scalar costs and multi-load
quiescent snapshots are separate from A3/B4 allocation controls and native timing artifacts.
Final Vec destruction in one tracked family does not establish complete publication-role memory,
GPU/resource release, copies or peaks. Release timing builds omit this feature entirely; no budget,
sampling minimum or admission requirement is waived by its normal-path baseline return.

## Predetermined sampling and accounting

- Each steady scenario has at least 120 warmup rendered frames, followed by at least 600 measured
  logical updates or, for unchanged-present scenarios, 600 measured presentation requests.
- Run five alternating pairs. Odd pairs run baseline then candidate; even pairs run candidate then
  baseline. Finish both members of each pair before starting another scenario or scale.
- Keep diagnostics-on work attribution and diagnostics-off release timing as separate paired series.
  Also run the same source in both modes to characterize observer overhead; never compare unlike modes.
- Retain startup/setup, warmup, measured, resize, close, and extra OS redraw observations with explicit
  roles. Extra redraws do not create extra logical-update latency samples.
- Every input revision ends as completed, explicitly coalesced into a named later revision/frame,
  dropped, or timed out. An unexplained missing revision or timeout fails the run.
- Report each run's distribution, p50/p95/p99/max, frame count, and missed-deadline denominator.
  Compare all five pairs; never average percentiles or select the best run.
- Invalidate an entire pair for an intervening sleep/display reconfiguration, device reset unrelated
  to the recovery scenario, or an independently observed competing build/benchmark. Archive both
  members and the reason, then rerun both. Poor Fret latency alone is not an invalidation reason.
- Run measurement with no concurrent Cargo or other benchmark. Keep integration tests outside timing
  runs. Do not silently subtract polling, callback dispatch, validation, or retirement time.

## Clock and work attribution

Record input admission to CPU submit/present-call return independently of input admission to the
corresponding GPU-completion callback. The latter includes the probe's declared 1 ms polling cadence
and host scheduling delay. Both must bind the same input revision, publication, frame, and metrics.
Queue completion is a host observation bound, and present-call return is host submission
acknowledgement. GPU timestamp queries and physical scanout remain separately named measurements;
missing timestamps cannot be inferred from host clocks.

The owner counters distinguish publication preparation and validation, physical payload copies and
mounts, metadata/directory/reference work, retained inventory visits, layout/prepaint, paint/scene
assembly, encoding, upload bytes, submission, and retirement. Count failed candidates and retirement
work in total update cost. Do not estimate these counters from source searches or authoring calls.
Use existing diagnostic facilities where possible; instrumentation must not change safety admission.

## Proposed acceptance budgets

These budgets are targets for the candidate, not claims about the current implementation. Freeze
them with the admission tuple before collecting a baseline/candidate campaign. A later amendment
starts a fresh campaign and preserves the failed results.

| Budget | Initial target |
| --- | --- |
| Sparse CPU input-to-submit | All five pairs: p95 at least 20% below baseline, p99 no more than 10% above baseline |
| Small/all-dirty CPU input-to-submit | p95 and p99 no more than 10% above the same-host direct compact reference |
| Input-to-corresponding GPU callback | p95 ≤ 7 ms, p99 ≤ 8.333 ms on the named reference machine |
| Interaction deadline | At most 1% of measured logical updates exceed 8.333 ms to the corresponding GPU callback; all updates accounted for |
| Local directory/reference/retirement CPU p95 | ≤ 0.05/0.15/0.75 ms at 100/1,000/10,000 untouched mounted elements, included in total update time |
| Local directory/reference/retirement bytes | ≤ 64/256/2,048 KiB allocated or copied per update at the three scales; no unchanged physical payload clone/remount |
| Publication live storage | ≤ 2/16/160 MiB at the three mounted scales, excluding separately reported fonts/textures and executable/device memory |
| Candidate/in-flight publication storage | At most one detached candidate plus two submitted frames per Window; combined publication storage ≤ 3× the applicable live budget |
| Quiescent history growth | After release/drain and budgeted cache eviction, owner-reported live resources return to the predeclared live set; no growth with closed Window/candidate history |
| Compatible text batch | 100 compatible visible text runs form one text batch with equivalent ordered pixels; real resource/clip/pipeline/barrier splits remain |

RSS is a supporting process observation, not a substitute for owner live-set and byte accounting.
Record allocator/cache high-water behavior separately from live resources. Cold-author budgets remain
60 minutes for the starter, 90 minutes for dynamic child plus Dialog, and 120 minutes for the
separately packaged Extension task, with the plan's assistance/build-wait accounting rules.
The [source-level author protocol](U26_SOURCE_AUTHOR_PROTOCOL_V1.md) freezes the exact tasks and
evaluator rules before its first trial; those source-level outcomes do not replace U24a artifacts.

## Decision and remaining admission work

No Continue verdict is allowed from the current integration receipt. U26 needs complete counters,
all applicable workload rows, exact source/lock/profile/font tuple, cold-author tasks and evaluators,
and admitted raw runs. U27/U28/U18a/U24a must meet their own contracts before U29 Continue.
If U26 demonstrates that another stage dominates, the baseline is within measurement noise, or
cold-author cost fails the premise, record an early Simplify/Narrow decision and its unbuilt units.
Do not implement an unsupported mechanism solely to populate a checklist.
