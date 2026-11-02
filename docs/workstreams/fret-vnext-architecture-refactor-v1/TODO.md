# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-11-02

Authority: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`.
This file records current execution state; the plan owns requirements and dependency order.
Older detailed checkpoints are retained in dated audits and Git history, not competing open task lists.

## Current checkpoint

- [x] Reassess publication/rendering against source at `38fe6397f5` and local GPUI `7f9a39a9c0`.
- [x] Accept ADR 0345 and amend ordering, retention-proof, publication, and restart-only V1 scope.
- [x] Replan U26-U29 before broad migration; preserve existing unit IDs and scoped completion evidence.
- [ ] Implement ADR 0345. The initial U26 actual-GPU integration slice is implemented; whole-frame measurements and the target mechanisms remain open.

U8a/U14a ordinary authoring and Dialog work, U9a safety floor, U9c virtual-window scope, U10a recovery, and U12 render boundary have their recorded completion evidence.
U13 includes real hidden-Window/injected-backend presentation, resize, release-timeout custody, and acknowledged lifecycle rebind; actual-wgpu device recreation and the remaining input/services/public Windows are still open.
U11a has supervisor implementation and dedicated tests in `ce3f5b9989` plus fixture repair in `38fe6397f5`; full public packaged restart is not yet proven by that fact.

## Next executable slices

- [ ] U15b: validate and admit the [public Spec native run](U15B_PROGRESS_2026-11-02_PUBLIC_NATIVE_RUN.md).
  Actual shared startup, host-owned consuming event loop, one production Tokio dispatcher,
  typed failure handback and non-relaunching explicit exit are implemented. Complete148 default/
  workspace, final13 native oracles, probe60 and affected strict lint/source reviews pass;
  actual admitted OS/GPU, complete services/defaults, supervisor
  and packaged journeys remain separate gates. Do not infer U15b/U24a/U29 acceptance.
  The [independent consumer now links](U15B_PROGRESS_2026-11-02_NATIVE_CONSUMER_LINK.md) under an
  explicit repository-equivalent functional dev profile; its exact frozen executable still has
  no native application run. The fresh post-link console is locked; no child/session intervention.
- [x] U15b prerequisite: share the [actual typed Spec preparation](U15B_PROGRESS_2026-11-02_SHARED_SPEC_STARTUP.md)
  between production TestApp and native owner-composition evidence. Complete minimal92 and
  desktop-workspace135 pass; final four strengthened custody cases, strict lint and standalone
  compiler harness pass. Initial lock/Debug/lint failures and two review-driven oracle corrections
  remain. Public Spec run/execution/default/recovery/supervisor and full U15b/U24a remain open.
- [x] U15a prerequisite: remove the [minimal facade's old application dependency](U15A_PROGRESS_2026-11-02_APP_DEPENDENCY.md).
  Independent graph73 to72 removes only the old application package; Cargo owns the exact lock
  prune without upgrades. Public4/minimal88/headless-workspace90/desktop-workspace131/default124
  and all four strict lint configurations pass. Original cfg/lock failures remain; kit/Model,
  default desktop transitive policy and complete facade/native/package gates remain open.
- [x] U15a prerequisite: correct the [focused command owner](U15A_PROGRESS_2026-11-02_COMMAND_OWNER.md).
  Public composition4, defaults-off facade88, complete cookbook38 and exact forbidden-import
  rejection pass; five affected old examples compile with strict lint. Initial cookbook/own-base
  failures remain. Actual app/kit Cargo edges and full U15a/native/package acceptance stay open.
- [x] U26 prerequisite: implement the [explicit occluded drawable owner](U26_PROGRESS_2026-11-02_OCCLUDED_OWNER.md).
  Complete affected3,619, defaults-off runtime1,079, strict native/browser lint, real reported-loss
  priority, browser compilation and bounded review pass. Original compile/oracle/lint failures,
  exact visibility permits and error/target custody remain explicit; old Other is not attributed.
- [ ] U26: execute one fresh-admitted frozen owner-native control against build31/source identities.
  Preserve the original60/external90-second managed bounds and complete success predicate. The
  earlier8511/14038 native PASS does not validate this newer owner or an actual Occluded acquisition.
  Fresh03:34/03:50 UTC passive preflights remain locked; no new owner child is launched.
- [x] U24a prerequisite: prove the [packaged descriptor profile](U24A_PROGRESS_2026-11-02_PACKAGED_DESCRIPTOR.md)
  through a complete authenticated89-entry mirror and an empty Cargo home under actual
  checkout/cache/network denial. Positive execution, four E0432 rejections and actual Model-source
  exclusion pass. The inert maintainer fixture does not admit a full third-party Extension
  lifecycle, TestApp/native/cold-author journey or release root.
- [x] U26 prerequisite: preserve the [native acquire cause and bounded observations](U26_PROGRESS_2026-11-02_NATIVE_ACQUIRE.md).
  Occluded/Validation stay distinct without altering recovery. Affected649, both strict lint
  profiles, build and completed source review pass; original actual failures remain separate.
  The later [frozen native run](U26_PROGRESS_2026-11-02_NATIVE_MANAGED_RUN.md) passes the finite
  managed route; old Other remains unknown and the successor Occluded owner is a separate tuple.
- [x] U15a prerequisite: delete the [unused old child View bridge](U15A_PROGRESS_2026-11-02_UNUSED_CHILD_BRIDGE.md)
  and both re-exports. Defaults-off facade88, two selected default root/cache regressions and
  default all-target strict lint pass. Live root/theme/interop responsibilities and the complete
  app/kit dependency cut remain open; no wrapper or consumer migration is added.
- [x] U15a prerequisite: implement the [runtime Model source boundary](U15A_PROGRESS_2026-11-02_RUNTIME_MODEL_BOUNDARY.md).
  Default-off and legacy-on runtime suites pass1078/1102; paired rustc dependency files exclude/include
  all six existing Model files. Final import rejection and affected behavior pass2079/56/29;
  twenty native CI packages compile, and own-base/repository gates pass. Pure-domain lint and
  inherited surface FAIL14 reproduce the clean base; original failures remain sealed. Physical deletion remains
  U9b/U23; archive resolution and full U15a/U24a remain open.
- [x] U24a prerequisite: execute the [Cargo-native multi-package producer experiment](U24A_PROGRESS_2026-11-02_CARGO_MULTIPACKAGE.md).
  All eighteen archives verify; docking's real embedded lock selects thirteen Fret and seventy-six
  third-party inputs. Direct and single proxy mirror attempts fail TLS acquisition and retain
  partial evidence; no consumer runs. This grants no early journey or final cohort admission.
- [x] U24a prerequisite: acquire a complete authenticated mirror for that original docking lock,
  then execute isolated packaged descriptor-profile consumption as recorded above. Both network
  failures, original producer archives and separate final V1 closure obligations remain intact.
- [x] U15a prerequisite: separate the [permanent docking descriptor profile](U15A_PROGRESS_2026-11-02_DOCKING_CONTRACT.md)
  from its explicit temporary legacy runtime. Contract owners, original docking/IMUI behavior,
  public TestApp observation and an independent compiled graph/negative import pass. Preserve the
  schema-test review correction and actual offline package FAIL on optional `fret-authoring`.
  That checkpoint's runtime compilation is superseded by the separate source boundary above;
  optional archive resolution and complete U15a/U24a remain open.
- [x] U24a prerequisite: implement the bounded [locked archive transport](U24A_PROGRESS_2026-11-02_REGISTRY_TRANSPORT.md)
  using one Cargo-verified support package, a checksum-verified third-party mirror and independent
  consumer locks. Actual consumption and five Cargo rejection cases pass under checkout/cache/network
  denial, with receipt-bound replay and inherited-configuration controls. Preserve the original
  shared-target denial. This admits no public root or TestApp/native/Extension/cold-author journey;
  the actual facade cut and complete U24a remain open.
- [x] U26: prove the test-only [connected managed validation](U26_PROGRESS_2026-11-02_MANAGED_VALIDATION.md)
  with real Tokio Tasks, independent panel/dense publication and literal GPU pixels. Preserve
  the original compile and dense-rerender failures; await the App-domain controls Task separately
  after Window close, then require final exit and the executor drain. Native idle proxy delivery,
  OS surface admission, full costs and U29 remain separate.
- [x] U26: execute one admitted [frozen managed-native route](U26_PROGRESS_2026-11-02_NATIVE_MANAGED_RUN.md)
  with real execution ports, ten GPU-completed checkpoint frames, decisive idle proxy result and
  independent clean finalization. The source8511/binary14038 functional tuple passes; old first-frame
  failures and the separate fixed campaign remain unchanged. The new Occluded owner, public packaged
  startup/restart, full costs and complete U26-U29 are separate obligations.
- [x] U28: execute the [same-dependency cluster-capacity v2 comparison](U28_PROGRESS_2026-11-02_CLUSTER_CAPACITY_REJECTED.md).
  All twelve actual-GPU journeys and prescribed candidate checks pass, but three global-peak
  observations fail the frozen no-increase condition. Reject and remove only the hint, retaining
  both arms, original failures and historical profiles. No favorable retry or threshold waiver;
  prioritize actual-host/package/cold-author prerequisites over another local hint variant.
- [x] U28: complete the [bounded Parley glyph-count repair](U28_PROGRESS_2026-11-02_PARLEY_CLUSTER_COUNT.md)
  and its affected/release/hardware/review gates. The original capacity control exposed a real
  512-to-zero truncation and a separate 255-count inline collision before any reserve hint.
  Preserve the corpus and all original failures. The [original capacity experiment](U28_TEXT_CLUSTER_CAPACITY_CONTRACT_2026-11-02.md)
  was suspended; its six old heap observations cannot isolate a reserve hint after the dependency
  representation changes. Registry-only package delivery and complete U26-U29 remain open.
- [x] U26: compose the smallest actual-wgpu probe through the new host; keep injected-backend and real-GPU results distinct. See [integration receipt](U26_PROGRESS_2026-10-29_GPU_PROBE.md); this does not close U26.
- [x] U26: add explicit phase/request outcome accounting and unchanged-present/pointer-only scenarios to the internal probe. [Behavior proofs](U26_PROGRESS_2026-10-29_INPUT_ACCOUNTING.md) remain separate from actual-GPU campaign admission.
  [Six subsequent schema 3 GPU integration runs](evidence/u26-schema3-gpu-2026-10-30/README.md) completed all requests in local-edit/unchanged/pointer scenarios in both diagnostic modes; development-profile late observations remain recorded and the frozen release campaign is still open.
- [x] U26: add the [version 2 all-dirty workload](U26_PROGRESS_2026-10-30_ALL_DIRTY.md) with root/child revision and actual painted-background proofs. Its one actual-GPU attempt failed before presentation; version 2 GPU validation and full-assembly comparisons remain open.
- [x] U26: connect [opt-in scroll-results](U26_PROGRESS_2026-11-01_SCROLL_RESULTS.md) to the existing keyed rows,
  real wheel ingress and exact-frame observations. Injected panel-edit continuity and three required M4/Metal
  offscreen cases pass, including exact glyph translation, clipping, round trip and old chunk cardinality.
  Bound Scroll still reconstructs physical nodes (137 at 32 rows); actual OS present, frozen paired costs
  and complete memory/locality gates remain open. Earlier non-scroll receipts are not cost controls.
  A later [bounded native surface attempt](evidence/u26-native-scroll-surface-attempt-2026-11-01/README.md)
  creates one Metal surface but fails first drawable acquisition: zero frames and zero admitted
  inputs, with normal exit and unchanged scoped source/binary. Native presentation remains open.
- [x] U26: implement controlled text receiving and ordinary editor custody in Entity/View and the real Workbench. The
  [private editing-state foundation](U26_PROGRESS_2026-11-01_CONTROLLED_TEXT_STATE.md) separates
  proposal data from resource custody and freezes the receiver/ordinary-continuation contracts.
  The [receiver and ordinary-custody slice](U26_PROGRESS_2026-11-01_CONTROLLED_TEXT_RECEIVER.md)
  passes focused owner/ingress, connected Workbench CPU/M4-Metal glyph gates, complete default/
  diagnostics UI (1,805/1,814), both consumer configurations (106 each) and strict lint. The
  legacy-surface count gate still fails in two categories against this slice's base; no complete
  repository-policy, cost or U26 acceptance is claimed.
- [x] U26: implement admitted native keyboard/focus/IME value translation through the existing
  lifecycle queue. The [native ingress slice](U26_PROGRESS_2026-11-01_NATIVE_TEXT_INGRESS.md)
  passes complete Runtime/native owner suites (1,095/132), facade/heap consumers (106), strict
  lint and four required M4/Metal regressions. Genuine clock/budget/capacity failures are retained;
  bounded input continuation adds no counted legacy surface against its own base. These tests
  inject winit values and initial pointer focus; they do not supply real OS input evidence.
- [x] U26: connect current-frame native IME activation/caret feedback.
  The [present-bound feedback slice](U26_PROGRESS_2026-11-01_NATIVE_IME_FEEDBACK.md) implements
  code-free current-paint focus/caret capture, exact successful-present custody and the retained
  native Window's request adapter. Same-Window renderer rebind preserves the applied session.
  Complete revised native host (145), consumers (106), strict lint and four M4/Metal offscreen
  regressions pass. Its own-base legacy delta still fails for an internal UiTree type use
  and an alignment-document type mention;
  actual OS activation/candidate behavior and frozen costs are not established by these tests.
- [x] U26: connect admitted native mouse values through the existing Window queue.
  The [native mouse slice](U26_PROGRESS_2026-11-01_NATIVE_POINTER.md) adds click/cancel normalization,
  ordered deferred-DPI/rebind input and current-prefix hit geometry. Original blur/drag/height/DPI
  REDs remain archived. Core/UI/Runtime/native passes 3,225, diagnostics UI 1,815; after the later
  scale correction final native passes 178, both consumers 109 each, strict lint/format, frozen
  diagnostics and four existing M4/Metal offscreen cases pass. Own-base and inherited surface
  policy remain FAIL; none of these results proves live OS input or a cost improvement.
- [ ] U26: prove real OS text-client/IME and presentation. Physical pointer acquisition, callbacks
  crossing Redraw, candidate UI and platform focus/DPI/composition behavior remain unexecuted.
- [x] U26: connect the [fixed typing/IME CLI workload](U26_PROGRESS_2026-11-01_TYPING_IME_PROBE.md).
  Its prospective eight-request sequence freezes committed draft/mirror/edit-count expectations
  before implementation; a later sentinel rejects ignored preedit. Corresponding-frame accounting,
  two repeated lifecycle cycles, both consumer configurations (109 each), strict lint and four
  existing M4/Metal offscreen oracles pass. Own-base surface delta passes; inherited policy fails.
  Native CLI execution, live OS and complete text-state/geometry/pixel evidence remain unexecuted.
  The later [independent typing oracles](U26_PROGRESS_2026-11-01_TYPING_ORACLES.md) expose missing
  Unicode fonts in the six-face tuple, then pass zero-missing eight-face preparation and two-cycle
  mirror/preedit-ink hardware checks. Complete UI passes 1,807 default/1,816 diagnostics, both
  consumers pass 109 each, and strict lint/format/layering/topology pass. Own-base policy passes;
  inherited policy fails. The later [exact field reference](U26_PROGRESS_2026-11-01_TYPING_GEOMETRY.md)
  compares all interior field pixels with independent literal SceneOps across both cycles and
  rejects isolated glyph/caret/selection errors. Seven hardware cases, both consumer profiles,
  strict lint/format/layering/topology and bounded source review pass. Actual native input,
  candidate UI, native presentation and full costs stay open.
- [x] U26: connect the [nested-overlay workload](U26_PROGRESS_2026-11-01_NESTED_OVERLAY.md),
  with an independent child View, fixed sixteen-request cycles, corresponding-frame state/reason
  validation and real Enter restoration/barrier outcomes. Original failures expose and repair
  typed outside-dismissal focus loss; a first branch wrapper's ordinary LocalPanel root regression
  remains archived and the final separate-View candidate preserves the old assertions. Default
  owner/host/primitives 2,005, diagnostics UI 1,816, consumers 112 each and eight required Metal
  font/pixel cases pass, as do strict lint/format/layering/topology and bounded source reviews.
  Own-base surface passes; inherited workstream surface remains FAIL. No native CLI schema 7
  OS-surface export, physical focus/input, release-cost or full-workload admission is claimed.
- [x] U26: connect the [global Theme/resize workload](U26_PROGRESS_2026-11-01_GLOBAL_CHANGE.md).
  Existing App-scoped THEME, real child controls and actual native size requests implement the
  four-step cycle; separate Theme-content/renderer-metrics revisions and matching-frame snapshots
  retain exact admission. Required M4/Metal pixels prove font/row-height changes, 160px right-label
  relocation, same-Theme left overlap and base-wide restoration. Three focused CPU/report cases,
  nine hardware cases, both consumers (115 each) and strict lint/format/layering/topology pass.
  Native CLI schema 8 surface export, full workload/scales, release costs and complete memory remain
  open; original boundary-oracle failure is preserved. Source review and sealed evidence are tracked
  in the progress note rather than inferred from runtime checks.
- [x] U26: connect the [unrelated-image workload](U26_PROGRESS_2026-11-01_UNRELATED_IMAGE.md),
  with real owned image replacements, fixed viewport, actual owner registry generations, exact
  frame/upload accounting, full unchanged UI pixels and separate registered-ID/source witnesses.
  Eleven required hardware cases, 270 renderer tests, consumers 117 each, strict lint/format and
  bounded independent review pass. Original compile failure remains. This exposes an open cost
  gap: image-only generation changes reencode the entire scene; an unchanged control encodes zero
  ops, but both still request 48,848 geometry-write bytes at the fixed 32-row correctness scale.
  No cache behavior was changed to hide that observation. Native schema 9 surface export,
  virtualization/recovery, release comparisons and complete allocation/copy/live sets stay open.
- [x] U26: connect and validate the [fixed-visible virtualization slice](U26_PROGRESS_2026-11-01_VIRTUAL_RESULTS.md).
  Actual M4/Metal pixels pass two eight-request cycles at 100/1,000/10,000 logical rows with a fixed
  twenty-row viewport. Exact input-owner tests pass after correcting an inactive-axis test predicate.
  Input-time placement invalidation fixes stale rows in a presented request; local Text transforms
  fix large-scroll glyph cancellation. Every scale observes at most 57 mounted records and 265 row
  constructions, while full-root scroll rebuilds, O(N) keys and full encoding/uploads remain visible.
  Full UI default/diagnostics pass 1,818 each; default-optimization host/primitives pass 189, and
  both consumers pass 121 each. Strict lint and format pass. The opt-level=0 eight-root host stack
  abort remains explicit and open; native schema 10 surfaces, recovery, release costs and complete
  memory remain open. Original CPU/GPU/fixture and configuration failures remain archived.
- [x] U26: execute the [dynamic two-Window transfer slice](U26_PROGRESS_2026-11-01_WINDOW_TRANSFER.md).
  A handles setup before B target/Window registration; the same App-owned Entity moves through
  exact Window scopes with independent Local state. Thirty-seven UI frames and 23 independent
  references pass whole-image M4/Metal pixels, scoped author/handler reads, old-source inactivity,
  B-close/A-survival and consuming final exit. Thirteen hardware cases, consumers 122 each, strict
  lint/format pass. Original clear/line-height reference and style failures remain. This cfg(test)
  integration adds no native CLI scenario; multi-Window OS input/surfaces, real device loss/restart,
  release comparisons and complete memory still need admission. Source-derived prebound-coordinate
  rebind rejection is unexecuted; ADR 0338 permits quarantine/restart without a new in-place owner.
- [x] U26: correct the [bootstrap coordinate-consumption handoff](U26_PROGRESS_2026-11-01_PREBOUND_REBIND.md).
  The private production handoff reproduces a retained first-binding guard and fresh-generation
  rejection (two RED/two PASS), then clears coordinates only on matching consumption (four GREEN).
  Full renderer274, required hardware13 and consumers122 each pass, with strict lint/format and
  no confirmed source-review P0-P2. Sentinel
  custody tests are not native surface rebind; actual Device-loss notification and the declared
  quarantine/restart outcome, native OS surfaces and complete memory/release costs remain open.
- [x] U26: connect the [reported Device-health slice](U26_PROGRESS_2026-11-01_DEVICE_HEALTH.md).
  Strong Arc identity, early normal-work rejection, original cleanup namespaces and same-lifecycle
  retained recovery pass actual M4/Metal checks. Original identity and custody failures remain
  retained; coordinator/direct/async bind RED/GREEN and independent follow-up close two custody
  defects. Complete owners pass 1,318, renderer 275, both consumers 122 each, required hardware
  14+2 and strict plain/heap-diagnostics lint/format. Initial CPU publication below, physical reset,
  idle wake, native handler/supervisor replacement and complete U26-U29 gates remain open.
- [x] U26: validate the [initial-publication health fence](U26_PROGRESS_2026-11-01_INITIAL_DEVICE_HEALTH.md).
  Required exact-target checks precede scope/root allocation and the whole batch continuation.
  Original authoring-after-loss and endless recovery failures remain retained. Known-None/primary
  errors and terminal AdmissionFailed custody pass five Runtime/four host tests and actual M4
  recovery with no B authoring, same lifecycle, no invented publication ID or release acknowledgement.
  Complete owners1,327, UIdefault1,809/diagnostics1,818, both consumers122 each, required hardware15,
  strict plain/heap-diagnostics lint and format pass. Native OS/handler/supervisor, complete memory,
  release costs/five pairs and U26-U29 remain open; raw sealing is tracked in the progress note.
- [x] U26: implement the [versioned native lifecycle script](U26_PROGRESS_2026-11-01_NATIVE_LIFECYCLE.md).
  The same owner queues B after A completion, preserves typed G/receipts and returns the original
  lifecycle for recovery. Complete CPU37/A19B18, five new dynamic host cases, owners1,332, consumers131
  per configuration, required offscreen15 and strict lint PASS; F4 actual RED/GREEN is retained.
- [ ] U26: execute that schema11/workload10/script1 CLI on a drawable native desktop. Both read-only
  preflights report locked; CPU/opaque and existing offscreen GPU cases do not admit OS surfaces.
  Complete mounted scales, owner/copy/live-set and release pairs remain open.
- [x] U26: record the [bounded actual native static admission](U26_PROGRESS_2026-11-01_NATIVE_DIAGNOSTIC.md).
  Twelve exact-scale/static-scenario journeys and scroll complete native surfaces, corresponding
  GPU callbacks and acknowledged close. All late requests remain diagnostic, not release passage.
  Original typing startup fails on legitimate empty font-trace rows; the bounded correction passes
  actual RED/GREEN and affected hardware/lint checks. Fixed-source native replay remains unexecuted
  after a fresh locked preflight; the rest of the dynamic/recovery and full U26 gates stay open.
- [ ] U26: validate [exact unchanged mounted-record scales](U26_PROGRESS_2026-11-01_EXACT_MOUNTED.md)
  through the same Workbench and complete startup/update/close/final-exit journeys. Actual whole
  N-member complement (including scaffold), dirty2 and totalN+2 pass full CPU/M4/Metal checks.
  Full-cycle heap, focused intrinsic Word RED/GREEN, complete owners and strict lint pass.
  The checkpoint retains its original own-base policy failure. The later
  [explicit test-boundary and owner-origin slice](U26_PROGRESS_2026-11-01_OWNER_ACCOUNTING.md)
  passes the unchanged original-base policy and both focused configurations under the new path.
  This corrects test-only classification, not production retirement. Inherited debt and native/
  release/complete-memory obligations remain; finite allocation origins do not close those gates.
  Count-only does not prove per-member continuity or complete owner/live-set/copy budgets.
- [ ] U26: instrument publication preparation, validation, layout/prepaint, scene assembly, encoding, upload, and submission work using existing diagnostics. [Owner costs](U26_PROGRESS_2026-10-29_OWNER_COSTS.md) cover inclusive UI phases, full-root subsets, actual frame records, and named renderer upload streams; complete visit/byte/live-set coverage remains open.
  The [default-off Recorded lifetime slice](U26_PROGRESS_2026-11-02_RECORDED_STORAGE.md) adds unique
  two-Vec payload accounting. Three Core controls and three isolated complete nine-frame journeys
  pass; observed buffers are gone at each immediate driver-return seam. Affected consumer/hardware,
  host, strict and own-base source/doc gates pass; inherited policy debt remains open. This is not
  deep/exclusive owner, peak, copy or GPU-memory admission.
  [Borrowed tree-operation counters](U26_PROGRESS_2026-10-29_NODE_WORK.md) add actual layout/measure/prepaint/paint calls; this still does not count every inventory field or byte.
  [Short-circuit inventory observations](U26_PROGRESS_2026-10-29_INVENTORY_VISITS.md) cover four named predicate scans; earlier/nested fields and directory work remain outside those counts.
  [Construction and storage observations](U26_PROGRESS_2026-10-29_CONSTRUCTION_STORAGE.md) add real detached mount/shell operations and shallow owner-role capacities; actual allocator/copy bytes and complete live sets remain open.
- [x] U26: observe [prepared-device actual-GPU frame allocations](U26_PROGRESS_2026-11-02_GPU_HEAP.md)
  in the unchanged complete pixel/lifecycle fixture. Six frozen one-scale/mode processes finish
  54 UI readbacks with same-binary route, full graph/pixel and cleanup checks. Gross requested
  allocation and tracked-window peak/live observations now include actual renderer/readback work;
  diagnostic/retained RGBA costs remain charged. One sample per tuple does not select a strategy
  or close native/release, deep owner, copy, RSS or GPU-memory gates.
- [x] U26: run the [public Fret DHAT feasibility pilot](U26_PROGRESS_2026-10-30_DHAT_PILOT.md). It proves the standard heap tool can observe 64 public lifecycle cycles; owner attribution, native/GPU memory, scale budgets and the full U26 memory campaign remain open.
- [x] U26: add [optional probe heap observations](U26_PROGRESS_2026-10-30_HEAP_PROFILE.md) with feature/CLI admission, standard DHAT output and failure-preserving redraw snapshots. Successful native frame heap export and complete memory admission remain open; timing builds exclude the feature entirely.
  A [current-source release attempt](evidence/u26-native-current-2026-10-30/README.md) builds cleanly at `acaf6b25a4`, but the console changes to locked before invocation and surface acquisition fails with zero frames. Preserve this failed result; no native heap or release campaign passage is inferred.
- [x] U26: execute [injected-backend row scaling](U26_PROGRESS_2026-10-30_CPU_SCALING.md). One local child edit rewrites 408/4,008/40,008 actual records at 100/1,000/10,000 rows and invokes both Views; corrected explicit exits pass. This is structural/heap evidence, not exact target-element scales or actual-GPU/release timing admission.
- [x] U26: [characterize the early default-layout gap](U26_PROGRESS_2026-10-30_DEFAULT_ENVIRONMENT.md). Theme/font legacy-global indexes alone make the fixture incomplete before named record scans, and the intact product refuses the local shell.
- [x] U26: migrate the needed kernel environment observations through their final owner before interpreting selective-publication costs. Preserve complete phase/cache invalidation, exact provider/Window generations, incomplete admission and full-root fallback until replacement ownership is proven.
  The [scoped environment foundation](U26_PROGRESS_2026-10-30_SCOPED_ENVIRONMENT.md) declares the two Runtime Resources and immutable code-free captures. The [published cutover](U26_PROGRESS_2026-10-30_PUBLISHED_ENVIRONMENT.md) implements placement subscriptions, captured phases, cache identity, stale-candidate rejection and environment-aware VirtualList handoff; cutover correctness, native input batching and strict owner checks pass. Absent legacy callback queries also stop creating typed state, admitting the native local edit with zero full-root fallback and 0/1 root/child renders. The [clean scoped structural follow-up](U26_PROGRESS_2026-10-30_SCOPED_CPU_SCALING.md) confirms 405/4,005/40,005 preserved clones and 408/4,008/40,008 mounted writes, plus four complete full-product scans. Selective authoring is now measured; physical locality, dependency-key cost and the shared-product representation remain open.
  [Owned text tag values](U26_PROGRESS_2026-10-30_TEXT_TAG_OWNERSHIP.md) move nested label ownership into the portable DTO boundary shared by Theme, ordinary styles and attributed spans; the Theme-only normalizer is removed. This closes that data-provenance class, not the environment/invalidation or complete-product gate.
- [x] U26: preserve callback absence in [keyboard, Timer, command and layer queries](U26_PROGRESS_2026-10-30_OPTIONAL_HOOK_READS.md), extending input-time selective admission without weakening real callback custody or inventory.
- [x] U26: reduce the [ordinary kernel inline footprint](U26_PROGRESS_2026-10-30_KERNEL_FOOTPRINT.md) from 3,608 to 992 bytes on the measured 64-bit target by lazily allocating cold legacy bindings. Retention/resource behavior passes; the clean-source follow-up preserves work/allocation counts and observes profile peak bytes 843,746,075 → 634,977,083. This is injected-backend Rust heap evidence, not release timing or complete owner-memory admission.
- [x] U26: add and execute [per-frame process allocation deltas](U26_PROGRESS_2026-10-30_FRAME_HEAP.md). Local update allocates 9.36/86.96/1,029.18 MB across the three requested-row scales despite 0/1 authoring. Unchanged/pointer allocation also scales. These are process-boundary observations; owner/copy/live-set gates remain open.
- [ ] U26: freeze workload, machine/build tuple, sampling, absolute display target, and memory budgets; run source-level cold-author TestApp feedback. The [protocol v1 draft](evidence/U26_MEASUREMENT_PROTOCOL_V1.md) predeclares targets but is not yet admitted.
  The [opt-in fixed-font probe](U26_PROGRESS_2026-10-30_FIXED_FONTS.md) resolves six bundled assets, checks exact families and actual-adapter content/missing-glyph outcomes. Default/system-font receipts are unchanged; locked native display state leaves fixed-font frames and full tuple admission unverified.
  The [source-level author protocol](evidence/U26_SOURCE_AUTHOR_PROTOCOL_V1.md) fixes the three tasks and evaluator rules. [S1 attempt one failed](evidence/u26-source-author-s1-2026-10-29/README.md): the counter's public components/listeners did not compose; independent replay confirmed exit 101. The [fresh S1 attempt two](evidence/u26-source-author-s1-2026-10-30-attempt2/README.md) now passes the executed 0→1→2, close and exit journey on the corrected public source baseline within the original budget. This is source/path-dependency evidence only; S2/S3, U24a packaging and human onboarding remain open.
  Its S2 preflight records missing public keyboard ingress in `TestApp`; keep Escape coverage unverified until that capability is supplied.
  The subsequent [public keyboard slice](U26_PROGRESS_2026-10-29_PUBLIC_KEYBOARD.md) adds complete key presses with owner proofs; full public S2 composition and a fresh independent trial remain required.
  [S2 attempt one](evidence/u26-source-author-s2-2026-10-30/README.md) executes dynamic-child and nested-Dialog behavior on independent replay but fails protocol delivery: the mandatory author report is absent. Preserve failed Tab and compilation records; a fresh complete trial is required.
  The [explicit public Keymap supply](U26_PROGRESS_2026-10-30_PUBLIC_KEYMAP.md) now supports typed Tab/Shift+Tab bindings through the existing App Resource path, with facade-only focus/activation evidence. It does not reclassify S2; freeze a new source before another complete trial.
  [S2 attempt two](U26_PROGRESS_2026-10-30_S2_ATTEMPT2.md) independently replays the new Keymap path but fails because the surviving panel was never made non-zero before the closed sibling was removed; its incomplete monotonic/raw record is preserved. A new complete S2 trial is required.
  [S2 attempt three](evidence/u26-source-author-s2-2026-10-30-attempt3/README.md) independently replays the required non-zero survivor and Dialog behavior, but fails the source-reading and mandatory report/finish rules. Its coherent 35-command record and original failure are immutable. [Attempt four](evidence/u26-source-author-s2-2026-10-30-attempt4/README.md) executes all 15 behavior outcomes in 28m57s and delivers the required report/finish files, but discloses private-declaration filter overexposure and one missing interrupted command record; behavior passes while the strict frozen-trial gate remains open.
  [S3 attempt one](evidence/u26-source-author-s3-2026-10-30-attempt1/README.md) independently replays contribution/conflict, managed Subscription, prepared uninstall, old-ingress rejection and single-callback reinstall in about 20m40s. Its original input-read/bootstrap clock and raw-capture gaps fail the strict protocol; direct visible retained-UI uninstall also remains unsupported in that trial. Preserve the failure and prepare command recording before the first read in a fresh attempt.
  [S3 attempt two](evidence/u26-source-author-s3-2026-10-30-attempt2/README.md) is independently accepted as `pass_with_disclosed_deviation`: executed behavior, complete canonical records, public-only/no-guidance and the original budget pass in 22.292481 minutes. The parent's prompt-availability promise failed and remains disclosed; the evaluator does not treat it as a required-task/record/time failure. Public observation retirement before uninstall remains explicit ceremony, while direct mounted-UI uninstall and U24a are unverified. Preserve the qualified verdict and all earlier failures.
  [Public neutral builders and counter/Dialog fixtures](U26_PROGRESS_2026-10-29_PUBLIC_NEUTRAL.md) now use the target owner directly. The validated [initial-observation slice](U26_PROGRESS_2026-10-30_INITIAL_OBSERVATION.md) supplies startup IDs without extra rendering; S1 attempt two is accepted and a fresh complete S2 trial remains required.
  The [release startup correction](U26_PROGRESS_2026-10-30_RELEASE_STARTUP.md) preserves initial-root designation when debug assertions are disabled. The frozen S1 consumer now also passes a separate release replay; its original default-profile receipt is unchanged. This does not admit the release measurement campaign.
  [S2 attempt five](U26_PROGRESS_2026-10-30_S2_ATTEMPT5.md) independently passes behavior and the original clock budget (27.9162 minutes, zero exclusions), but fails protocol because overbroad formatting exposed frozen framework source targets. Its exact replay, all original failures, root Dialog wrapper and focus/default-feature friction remain archived; no S2 acceptance is declared.
  The [child-local Dialog repair](U26_PROGRESS_2026-10-30_CHILD_DIALOG.md) now consumes first fresh overlays from the same nested patch, with public/owner actual red-green, one child/no root render, focus/dismissal/lifecycle proofs and neighboring gates. The immutable S2 protocol failure remains failed; a fresh complete trial is still required.
  [S2 attempt six](U26_PROGRESS_2026-10-31_S2_ATTEMPT6.md) passes behavior and time (2,292.773169 seconds, zero exclusions) but fails v1's material boundary after the mandatory generic Rust-skill read. Complete available canonical/tool records and all frozen-input integrity checks pass separately. Preserve overall FAIL; reconcile mandatory operational inputs before a new protocol campaign, without changing tasks or budgets.
  [Source-author protocol v2](evidence/U26_SOURCE_AUTHOR_PROTOCOL_V2.md) prospectively admits only the predeclared, hashed mandatory generic Rust skill as operational input. Tasks, time, public-only/no-assistance and recording gates are unchanged.
  [V2 S2 attempt one](U26_PROGRESS_2026-10-31_S2_V2_ATTEMPT1.md) independently passes behavior, protocol and time: one unchanged regression replay passes with zero skips, the conservative final-seal bound is 2,852.093441 seconds with zero exclusions, and all 219 original consumer files and frozen inputs remain unchanged. This accepts the source-level S2 task under v2 only. Every v1 failure remains immutable; default-feature/native friction, packaged cold authors, complete runtime costs and U29 remain open.
- [ ] U27: characterize abort/stale-input/owner-close safety before replacing whole-Window shell reconstruction.
  The [candidate-custody characterization](U27_PROGRESS_2026-10-30_STORAGE_EXPERIMENT.md) covers detached partial abort, Entity/Resource staleness, warmed current text resources, delayed input and retired binding rejection. Competing head replacement, candidate-prepared resources, destructive close and the remaining adversarial matrix stay open.
- [x] U27: compare two bounded immutable-description layouts over the same real authored records and nested placement edges. [Fixed-shape scale observations](U27_PROGRESS_2026-10-30_STORAGE_EXPERIMENT.md#observed-description-operations) distinguish placement-block sharing from 64-record-page clean copying. Neither is a production product, a complete cost comparison or a final representation selection.
  The [historical heap-stack intake](evidence/u27-historical-heap-attribution-2026-10-30/README.md) locates distinct description, record-directory, kernel/node and layout/scene allocations in the existing combined profile. It cannot apportion a single local update; isolate that warmed window before using allocator proportions to select a production slice.
- [x] U27: isolate [one warmed local-update allocation stack](U27_PROGRESS_2026-10-30_LOCAL_UPDATE_HEAP.md) at 1,000 requested rows / 4,008 mounted records. Its 86,955,512 requested bytes match the frame delta; disjoint manual site groups separate shell buffers, mixed record slots, real kernel Boxes and layout/scene work. Preexisting live storage is untracked, and this selects no production layout or complete memory budget.
- [ ] U27: land one versioned product representation and mutation-boundary validation; remove its replaced code and losing experiments.
  The [first production shared-description slice](U27_PROGRESS_2026-10-30_SHARED_DESCRIPTIONS.md) installs placement blocks in the sole record store and borrows clean data through capture/mount/phases. One 4,008-record local update observes zero preserved clones and 71,085,504 requested bytes versus 86,955,512 before; event count rises by 27. New UiTree/kernels, whole directories and four complete inventories remain. Default/diagnostics UI suites and strict lint pass; three-scale follow-up retains the all-dirty byte/event increase. Physical locality, mutation-proof replacement and full budgets remain open.
  The later [kernel-custody slice](U27_PROGRESS_2026-10-30_KERNEL_CUSTODY.md) transfers the same eligible Box after head swap, with exact occurrence/description/environment admission and tested postcommit execution fencing. The corrected local profile requests 67,793,456 bytes / 73,159 events; the original quadratic attachment regression, Node inline growth and whole-update cost increases remain archived. New UiTree/Node/topology/layout, whole directories and complete phase audits remain. The [resource-retirement follow-up](U27_PROGRESS_2026-10-31_RESOURCE_RETIREMENT.md) now passes exact renderer services through publication/close, cleans old all-slot/deferred ownership after handoff, and permanently rejects ambiguous-release retries. Required-adapter reference/native-service tests and selected full UI suites pass; the broader consumer run retains three unchanged README-policy failures. Full resource budgets, physical Node/topology reuse and maintained validation remain open.
  The [physical-owner design](U27_PROGRESS_2026-10-31_PHYSICAL_OWNER_DESIGN.md) selects fixed-topology dirty payload staging with a post-swap unique-owner handoff and the existing layout gate. It is read-only design evidence; no locality or execution result is accepted.
  The later [bounded physical-owner implementation](U27_PROGRESS_2026-10-31_PHYSICAL_OWNER.md) now exercises that shape through real publication with same Node/child/Taffy storage, clean Box/resource custody, cold abort/staleness, fresh-layout admission and explicit forward recovery. Its constructors and full target-directory work are counted; full phase audits, complete workload/memory/release gates and maintained proof remain open.
  The [narrow immutable Frame proof](U27_PROGRESS_2026-10-31_SEALED_FRAME.md) now encapsulates raw mutation behind seal revocation and substitutes only the exact stable Frame's three predicates in ordinary phases. Other retained fields, unsupported Owned fallbacks, full attribution/lifecycle obligations and complete cost gates remain. Default/diagnostics UI (1,746/1,753 tests), facade/heap-probe (144), actual-adapter resource owners (2), strict lint and the physical geometry oracle pass. Independent 233-check allocation/custody review proves the intended phase visits disappear while recording the tiny local heap change and full-cycle +324-byte increase; complete locality, memory, release and U27 gates remain open.
  The [wrapped-Text cache-input slice](U27_PROGRESS_2026-10-31_WRAPPED_TEXT.md) rejects a real seal-only scale regression, binds effective inputs to the actual Taffy cache, revokes on unkeyed refill and keeps active-resize fallback. Final UI default/diagnostics, facade/heap-probe, strict lint, exact-binary local and three-scale lifecycle/cost gates pass. Local performed measurements fall 16,012→6 and requests 36,503,878→17,175,510 bytes; startup/all-dirty/context residency and the global peak grow. Original errors, intermediate profiles and their scope stay immutable. Whole-product locality, complete memory, actual-host release costs and U27 remain open.
  The [closed element-state catalog slice](U27_PROGRESS_2026-10-31_ELEMENT_CATALOGS.md) passes affected default/diagnostics UI, host, consumer, required-adapter, lint and repository gates. Only six closed catalog walks are omitted in ordinary phases; dynamic predicates and full oracles remain. Exact-binary/1,145-input observations retain local allocation counts, and independent review accounts for the whole-cycle +504-byte scalar-evidence increase with an explicit layout precision limit. No CPU-time gain is claimed. Slot-only census and raw mutable-kernel escapes are rejected. The [NodeStore experiment](U27_PROGRESS_2026-10-31_NODE_STORE_EXPERIMENT.md) retains all three 30-execution campaigns, explicit UI-observer-disabled release control and source/size limits, and does not adopt its isolated query/storage representation because stable sparse-edit/total-cycle benefit across scales is absent. Full shipping UiTree scans, remaining state/publication work and U27 gates stay open.
- [ ] U28: correct cache lookup ordering and artificial text batch boundaries; measure compact full assembly versus CPU-fragment reuse.
  The [private complete-frame lookup correction](U28_PROGRESS_2026-10-30_CACHE_ORDER.md) passes a real-adapter owner red/green regression, 259 renderer unit tests and strict all-target Clippy. It skips assembly on an existing complete hit. The subsequent [adjacent text slice](U28_PROGRESS_2026-10-30_TEXT_BATCH.md) merges 100 compatible labels while preserving eight actual-adapter pixel cases, exact paint ranges and scope markers; 261 renderer tests, selected conformance and strict Clippy pass. Net workload cost, complete mixed input and the remaining U28 gate are unverified.
  The [closed mixed-input slice](U28_PROGRESS_2026-10-31_MIXED_INPUT.md) now submits authoritative scope-closed text/image/SVG/mask/viewport input through existing compact encoding, with current-reference preflight and exact SVG results. Five required-hardware M4/Metal offscreen gates, 267 renderer unit tests, 21 selected conformance tests, strict lint and exact source/binary custody pass. Shared target/scissor/mask lifetime checks preserve legal effect/clip independence; actual red/green and local-mask correction evidence remain. Native complete-directory input, broader mixed matrices, full resource lifetime and net cost remain open.
- [x] U28: select the [bounded recording-buffer prototype](U28_PROGRESS_2026-11-01_SCENE_BUFFER.md).
  A3/B4 preserve one immutable SceneChunk with bounded moved buffers or existing shared slices.
  Actual core RED/GREEN, sixteen M4/Metal oracles and three isolated full-cycle cost gates pass;
  retained capacities/spare and unchanged entry strides are explicit. Complete affected suites
  and strict lint pass; the broader U28 gate remains open. No native/release/full-memory verdict.
- [x] U28: implement the [fixed direct compact reference](U28_PROGRESS_2026-11-02_DIRECT_REFERENCE.md)
  as a default-off, fresh-only mode in the existing renderer. Real warm RED/GREEN, actual full
  encoding/uploads, mixed pixels, resource rejection and private scratch reuse pass in bounded
  development/release controls; native/release paired comparison and production selection remain
  open. Keep all original compile/lint failures and schema/source families.
- [ ] U28: enable any non-adjacent scheduling only after pixel equivalence and net-cost evidence.
- [ ] U18a: integrate the complete shared scene/resource contract through actual native frames for U29; U18b separately closes browser integration and final legacy input deletion before U23/U24b.
  The [shared-device authored follow-up](U18A_PROGRESS_2026-10-31_SHARED_DEVICE.md) passes real M4/Metal collision/close-isolation pixels with one Device/Queue and independent renderers, including new identical B output after A renderer destruction. Both hardware modes, default/heap probe, strict lint and exact-artifact custody pass. Shared atlas, in-flight/device recovery/producer lifetime, OS presentation and complete memory/cost gates remain open.
  The [native-manifest input slice](U18A_PROGRESS_2026-10-31_NATIVE_MANIFEST.md) moves complete ordered Window assembly to the UI owner and removes native lifecycle input-policy selection. Three owner/host and eight required-hardware offscreen gates pass; scene assembly is separately counted and receipts advance to schema 4/workload 3. Full affected correctness/lint gates and exact-binary three-scale allocation observations pass, retaining the new whole-frame conversion cost and all original oracle failures. Complete resource/native presentation, frozen release costs and U18a acceptance remain open.
  The [authored native offscreen bridge](U18A_PROGRESS_2026-10-31_AUTHORED_OFFSCREEN.md) now sends actual UI/lifecycle-produced manifests through hardware render/submit/completion/readback for two logical Windows, overlays, scale two and isolated close. Final required-adapter exact-binary execution, independent source review, 1,144-input custody, probe default/heap and strict lint pass; exact glyph/color/unchanged-pixel and target/drop assertions retain the bounded scope. This is an offscreen texture-target composition, not native OS presentation acceptance.

## Native and browser journeys

- [ ] U13/U11a: finish real backend composition/recreation, input/IME/services, dynamic Windows, and actual first-frame restart acknowledgement.
- [ ] U15a/U15b: close facade/defaults/diagnostics and public native startup without raw seams.
  The [bounded native initial-batch owner](U15B_PROGRESS_2026-10-31_NATIVE_BATCH.md) passes independent source review, full UI/native/render correctness, default/heap consumer lint, focused release and required-adapter offscreen gates. It consumes one prepared lifecycle and a typed concrete family through the existing static publication; exact per-member receipts and terminal cleanup custody stay owned. Full final-exit/execution-port/supervisor composition, facade isolation and public native/package journeys remain open.
  U26 S1 preserves the first failed result as migration feedback; the second public-only trial passes after the target-owner neutral composition and initial observation work. V2 S2 attempt one now passes the independent dynamic-child/Dialog source task within its original budget. Do not add a compatibility facade or treat either source/path trial as U24a packaged evidence; native startup/defaults and packaged tasks remain open.
  The [gallery router/asset import slice](U15A_PROGRESS_2026-10-31_GALLERY_OWNER_IMPORTS.md) uses exact existing owners and passes 19 existing behavior cases; it preserves the remaining facade feature graph and retires only an obsolete import-spelling policy. It is not gallery evacuation or facade isolation.
  The [private gallery menubar slice](U15A_PROGRESS_2026-10-31_PRIVATE_MENUBAR.md) removes one old public facade implementation and preserves its only real caller plus all eight oracles. The facade/gallery library run passes 229 cases; strict lint, relevant teaching policy and repository checks pass. Remaining old View/AppUi/action consumers still block facade isolation.
  The [checkbox/sidebar action-owner slice](U15A_PROGRESS_2026-10-31_GALLERY_ACTION_OWNERS.md) replaces two old facade helper consumers with existing UI/recipe callbacks and exact owner-scoped command routing. Original-helper baseline, final five real-input/adjacent cases, eight affected policy/docs cases, strict lint and repository gates pass. The ENOSPC attempt and stronger demo-scoped oracle remain explicit. Remaining gallery consumers and complete facade isolation stay open.
  The [action-first lesson extraction](U15A_PROGRESS_2026-10-31_ACTION_FIRST_RETIREMENT.md) preserves shared-state/command outcomes at separate public-neutral and actual recipe-owner test destinations before retiring one old View lesson. All 14 Badge-owner, four public corpus, five Command-page and five affected policy cases pass, along with strict lint and repository gates. This does not retire the facade-owned View runtime or other legacy consumers.
  The [IMUI response-oracle slice](U15A_PROGRESS_2026-10-31_IMUI_LESSONS.md) preserves input bounds, actual accumulated lifecycle readouts, idle resets, anchors, drag totals and the positive menu-close edge before lesson retirement. Real baseline evidence exposes two existing picker focus failures; their explicit auto-focus policy fix preserves keyboard submenu entry through the existing target/timer. The final 915-owner run, strict lint, repository gates and independent follow-up review pass. At that proof checkpoint, all five lessons and diagnostic callers remain present.
  The subsequent [response-only retirement](U15A_PROGRESS_2026-10-31_IMUI_LESSONS.md#response-only-lesson-retirement) removes that exact lesson, two binary wrappers and only its active source/script registrations. Six remaining example tests, four wrapper checks, strict lint, 39 registry unit cases and repository gates pass. All twelve accepted owner files are unchanged; historical records remain. The other four IMUI lessons and their native/pixel/shell gaps remain open.
  The [gallery page owner imports](U15A_PROGRESS_2026-10-31_GALLERY_PAGE_OWNERS.md) retarget 124 top-level pages plus nav from exact facade aliases to existing context/conversion owners. Full-source substitution and policy custody are reviewed; the AI-scan spelling finding is corrected. The complete default run passes 856 and exposes two old OTP source markers, reproduced on the original baseline; final 409 policy/AI source cases pass after exact marker repairs. Both strict profiles and repository gates pass after three existing optional-only compile errors are reproduced and minimally corrected. Remaining nested pages, snippets, action helpers and facade isolation stay open.
  The [toast viewport correction](U15A_PROGRESS_2026-10-31_TOAST_VIEWPORT.md) restores existing bottom-position geometry through the current owner. Original regressions fail, the corrected complete UI-kit library passes 604/604, and all seven gallery listener controls pass with their original implementations. Direct callback substitution is a subsequent slice.
  The [nine-snippet listener slice](U15A_PROGRESS_2026-10-31_GALLERY_LISTENER_OWNERS.md) replaces thirteen thin facade adapters with existing native callbacks. Original and candidate input journeys remain separately attributable; all seven final behavior tests pass, including stronger mobile continuity/removal predicates. All 375 policies remain, with 370 byte-identical complete cases and 945 other corpus files unchanged. All 403 policy/affected docs/source checks, strict lint and repository gates pass; complete facade isolation stays open.
  The hello follow-up in the [IMUI preservation record](U15A_PROGRESS_2026-10-31_IMUI_LESSONS.md#hello-composed-owner-preservation-with-nativepixel-chain-retained) adds one composed owner input/readout case. Final default IMUI execution passes 194/194 with zero skips; strict lint, format and repository gates pass, with initial lint cleanup retained separately. Hello and its complete native/pixel diagnostic chain remain unchanged and are not retired.
- [ ] U24a: package-isolated native cold-author and third-party Extension proof; source probes do not count as this gate.
- [ ] U19/U14b/U15c: actual browser Canvas/input/IME/accessibility and full reload with shared interaction semantics.
- [ ] U29: record Continue/Simplify/Narrow from the frozen costs and cold-author evidence before U16/U21 expansion.

## Migration and release after the product checkpoint

- [ ] U16/U21/U22: migrate the journey-backed cohort and teaching surfaces; extract useful behavior before deleting deferred old-generation packages.
- [ ] U9b/U20/U23: delete legacy retained state, old hosts/aggregates/APIs, and direct patch hooks; no compatibility facade.
- [ ] U24b: final packaged native/web graph, safety, performance, and restart/full-reload proof.
- [ ] U17: publish coherent registry V1 only after applicable gates and explicitly start the external validation window.

## Deferred, not failed or completed

U25/U10b/U11b are post-V1 follow-on work, not an open prerequisite for this release.
V1 keeps the in-process profile absent and records it as deferred/not evaluated.
Ordinary lifecycle safety and restart-before-Closing for retained-UI Extension departure remain required.
Broader component work, universal GPU residency, and generic graph scheduling require separate evidence.

- [x] U15b release-start budget follow-up: [focused correction](U15B_PROGRESS_2026-11-01_RELEASE_START_DEADLINE.md) removes
  the indefinitely Pending presentation/start branch using the original target ticket and tick.
  Original driver/prepublication regressions fail; the candidate focused 33-case owner set passes.
  Final complete renderer/host execution passes 149/149, default probe 16, and two explicitly
  required Apple M4/Metal offscreen cases. Strict owner/consumer lint, format and repository gates
  pass. Full native wall-clock, wake, execution, final-exit and supervisor work is still open.
