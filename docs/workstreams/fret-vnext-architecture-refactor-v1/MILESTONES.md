# Fret vNext Architecture Refactor v1 - Milestones

Status: Active

Last updated: 2026-11-02

The plan owns execution order; these milestones record evidence scope and remaining work.
Historical completion does not imply the October incremental-performance target is implemented.

## M0 - Contract and ownership foundations

The initial owner contract set and runtime/authoring foundations are implemented at the scopes recorded in the dated audits.
Use `U8A_COMPLETION_AUDIT_2026-08-17.md`, `U9C_COMPLETION_AUDIT_2026-08-21.md`, `U10A_COMPLETION_AUDIT_2026-08-21.md`, and `U12_COMPLETION_AUDIT_2026-08-21.md` for exact boundaries.
ADR 0345 is partially aligned by the bounded description/batching slices below; its complete
physical-locality, maintained-proof and actual-host cost gates remain open.

## M1 - Actual host baseline and whole-frame attribution (next)

Units: U26 plus the minimum U13/U11a integration needed by the probe.

The current native evidence includes a real hidden OS Window with an injected backend, resize, first presentation, release timeout, and acknowledged rebind.
`U13_PROGRESS_2026-09-03_LIFECYCLE_REBIND.md` records that scope.
The supervisor exists in `crates/fretboard/src/dev/native/supervisor.rs` with `native_restart_supervision.rs` tests; packaged public restart still needs proof.
Exit requires actual wgpu pixels through the new host and the frozen U26 workload/cost artifact, not another mock-backend receipt.

The public-facade DHAT feasibility pilot now proves that standard Rust heap observations can span
real public UI updates and lifecycle retirement. It is a measurement-tool capability result only;
the owner/live-set and diagnostics-off memory campaign remain part of M1.

The first [S3 source-author trial](evidence/u26-source-author-s3-2026-10-30-attempt1/README.md)
passes independent behavior replay and the original time budget, including explicit public UI
retirement before uninstall. Missing setup command clocks/raw provenance fail its strict protocol;
neither S3 nor the packaged consumer gate is closed.
The [second S3 source trial](evidence/u26-source-author-s3-2026-10-30-attempt2/README.md) is later
accepted with a disclosed prompt-availability provisioning deviation. Required source-level
behavior/records/time pass within 22.292481 minutes; the original failure and the qualification
remain immutable. S2 and packaged/native gates stay open.

The [fifth S2 source trial](U26_PROGRESS_2026-10-30_S2_ATTEMPT5.md) passes literal behavior and
time but fails the scoped-source protocol. Its overbroad formatter failure is retained with the
root Dialog wrapper and focus/default-feature limitations; M1 still requires an accepted S2 trial.

The [child-local Dialog correction](U26_PROGRESS_2026-10-30_CHILD_DIALOG.md) removes one measured
composition rejection without changing the failed cold-author verdict. Public/owner runtime
red-green and the current facade pass; a new independent S2 source trial remains required.

The [fixed-font probe mode](U26_PROGRESS_2026-10-30_FIXED_FONTS.md) now bounds explicit bundled
sources and passes actual-adapter content and missing-glyph checks. Native frame export is not
verified while the console is locked; this is one tuple-preparation step, not M1 exit.

The [connected scroll-results workload](U26_PROGRESS_2026-11-01_SCROLL_RESULTS.md) now executes
real wheel-driven dense rows and panel-edit continuity through the existing lifecycle. Default/
heap probe tests and three required M4/Metal offscreen cases pass, including actual translated
glyphs, clipping, exact scroll-back and preserved two-Window oracles. Frame association has source
and synthetic-ledger proof; an OS-surface receipt remains unexecuted. The bound Scroll excludes
current fixed physical handoff and the local edit constructs 137 nodes at 32 rows. Neither this
correctness slice nor selective View authoring closes M1's actual-host/cost or M2's locality gate.

The [controlled-text state foundation](U26_PROGRESS_2026-11-01_CONTROLLED_TEXT_STATE.md) separates
private proposal data from the existing single-line editor's resource custody. Reviewed ADRs
define exact typed acceptance and ordinary same-epoch active-preedit continuation rather than
an idle-only substitute. Those receiving/continuation mechanisms, the connected Workbench and
native text-client journey are separate obligations; this foundation does not close M1.
The later [controlled receiver/continuation slice](U26_PROGRESS_2026-11-01_CONTROLLED_TEXT_RECEIVER.md)
passes focused full/partial/abort/timer/fault and real ingress gates, then connected CPU and
required M4/Metal literal-glyph/active-preedit/independent-publication/close oracles. Complete
default/diagnostics UI passes 1,805/1,814 tests, both consumer configurations pass 106 and strict
lint passes. The legacy-surface count gate still fails, including two current-slice categories;
there is no complete repository-policy acceptance. These portable/offscreen checks do not prove
native OS text-client/IME, OS presentation or a frozen cost baseline.

The [native text-ingress slice](U26_PROGRESS_2026-11-01_NATIVE_TEXT_INGRESS.md) now translates
admitted winit key/modifier/focus/IME values through the existing exact-Window queue. Runtime
owns the input-turn clock; adjacent queued packets keep a bounded cut and pending tails request
the same Window's redraw. Complete Runtime/native suites pass 1,095/132 tests, facade/heap
consumers pass 106, and strict lint plus four M4/Metal regressions pass. Initial focus and native
values are injected in the core tests; native IME feedback and real OS callback/presentation
remain open. This mechanism slice does not close M1 or admit a new cost comparison.

The later [present-bound feedback slice](U26_PROGRESS_2026-11-01_NATIVE_IME_FEEDBACK.md) connects
code-free current-paint focus/caret metadata through exact successful presentation to the retained
Window's cursor-area request sink. Same-Window renderer rebind preserves an applied session while
waiting for fresh presentation. Complete revised native host passes 145 tests; consumers pass
106; strict lint, format and four M4/Metal offscreen cases pass. Unchanged UI/Runtime inputs retain
their full-suite evidence. Its own-base legacy delta fails for one added internal UiTree type use
and an alignment-document type mention.
Recorded request sinks do not prove live OS activation, candidate placement or callback timing;
those, the typing CLI workload, native presentation and the frozen costs still prevent M1 exit.

The [typing/IME probe slice](U26_PROGRESS_2026-11-01_TYPING_IME_PROBE.md) implements the opt-in
eight-request Unicode selection/composition/commit/cancel cycle with exact committed model,
mirror and edit-count observations frozen on the corresponding frame. Two injected lifecycle
cycles and accounting regressions pass; both consumer configurations pass 109, strict lint and
four existing M4/Metal offscreen oracles pass. Own-base surface delta passes and inherited policy
still fails. The native CLI itself, live OS and complete text-state/geometry/pixel row remain
unexecuted; no frozen timing or memory comparison is admitted by this mechanism receipt.

The [native mouse connection](U26_PROGRESS_2026-11-01_NATIVE_POINTER.md) now translates
admitted mouse callbacks through the existing Window queue and preserves portable geometry order
through renderer rebind. Actual regressions expose missing blur cancellation, returning-drag
activation and stale relative-layout hit testing; the candidate adds explicit WindowBlurred
cancellation, honors mouse is_click and restricts the width-only geometry shortcut. Complete
default core/UI/Runtime/native passes 3,225 tests, including direct height geometry and input-budget
cases. Diagnostics UI passes 1,815. A later genuine scale-roundtrip RED is corrected at each
accepted native transition. Final native tests pass 178, consumers pass 109 in each profile,
strict lint/format, frozen diagnostics, layering/topology and four existing M4/Metal offscreen
cases pass. Earlier lint and runtime failures remain archived; own-base and inherited surface
policy remain FAIL. This is injected native event evidence, not live OS acquisition/capture,
native presentation or an admitted cost baseline.

The [independent typing oracles](U26_PROGRESS_2026-11-01_TYPING_ORACLES.md) preserve the fixed
script while adding owner-state and literal Unicode mirror evidence. Original six-face character
coverage genuinely fails; the corrected eight-face profile and seven hardware font/pixel cases
pass, preserving the reference-crop failure and its fixture-only correction. Complete UI passes
1,807 default/1,816 diagnostics, consumers 109 each, and strict lint/format/layering/topology pass.
Own-base policy passes while inherited policy fails. Exact marked glyph/caret/selection pixels, live OS,
native surface and complete costs remain open. A later [exact field reference](U26_PROGRESS_2026-11-01_TYPING_GEOMETRY.md)
uses independent literal SceneOps to cover marked glyphs, underline, selection and caret across
all sixteen corresponding input frames, with three isolated negative controls. Affected runtime,
lint/format, required-hardware checks and bounded independent source review pass. Full native
presentation/input, workload and costs remain open.

The [connected nested-overlay slice](U26_PROGRESS_2026-11-01_NESTED_OVERLAY.md) adds a real
child-owned sixteen-request workload with matched-frame state/reason validation. Two cycles
exercise parent/child autofocus, Escape/outside restoration and blocked lower controls, child
control-close restoration and final parent close. A genuine outside-dismissal focus defect and
an initial wrapper-induced LocalPanel root regression retain failed evidence; the final owner
fix and separate-View path pass 2,005 default owner/host/primitives, 1,816 diagnostics UI, 112
consumers per configuration and eight required Metal font/pixel cases. Strict lint/format,
layering/topology and bounded source reviews pass. Independent glyph references share renderer
limits; native schema 7 surface export, full workload/scales and release costs remain open.

The [connected global-change slice](U26_PROGRESS_2026-11-01_GLOBAL_CHANGE.md) uses the existing
THEME Resource and actual size requests for a fixed four-step cycle. Corresponding-frame state,
real 13px/19px typography, 22px/32px rows, 960x640/800x560 physical targets, responsive right-label
motion and exact restore pixels pass injected/required-hardware acceptance. An incorrect pure-color
row-edge predicate retains its original failure and is replaced with byte-exact literal boundary
quads, with no tolerance increase. Both consumers and strict lint/format/layering/topology pass.
This is a source/offscreen correctness slice; native schema 8 OS-surface export, complete matrix,
release timing and complete memory remain open.

The [unrelated-image slice](U26_PROGRESS_2026-11-01_UNRELATED_IMAGE.md) adds real replacement
uploads and actual registry-generation telemetry while a fixed viewport and complete UI remain
unchanged. Separate source-copy and registered-ID projections, release zero and the final
unchanged presentation control pass required hardware. Eleven hardware cases, 270 renderer tests,
both consumers and strict lint/format pass, with bounded source review. The cost observation is
explicitly incomplete: image-generation-only whole-scene misses reencode all ordinary content,
and even the unchanged control still uploads full geometry. No cache/locality optimization or
budget acceptance is claimed. Native surface export, complete scaling/workload/recovery and
release timing/memory gates remain open.

The [fixed-visible virtualization slice](U26_PROGRESS_2026-11-01_VIRTUAL_RESULTS.md) connects true
placement-owned list construction at 100/1,000/10,000 logical rows with a fixed twenty-row viewport.
Same-request input placement invalidation and local Text baselines repair stale membership and
large-scroll glyph precision. Two cycles at each scale pass strict hardware pixels and exact input
owner tests; all original failures remain. Full UI default/diagnostics pass 1,818 each, default-optimization host/primitives 189, both consumers
121 each, with strict default lint and format. The opt-level=0 eight-root host stack abort remains
open; source review and original failures remain preserved. At most 57 mounted records do not make total work constant: complete keys, full-root scrolling,
scene encoding/uploads and source/observer changes remain measured obligations. Native surfaces,
recovery, release timing and full memory remain open.

The [dynamic two-Window transfer slice](U26_PROGRESS_2026-11-01_WINDOW_TRANSFER.md) proves a
later-opened B target, one Entity's preserved state under four occurrence moves, Window Resource
rebinding, old-source inactivity and B-close/A-survival. Whole-image GPU pixels pass 37 UI frames
with 23 independent reference frames; complete hardware/consumer/lint checks pass. Original
reference/style failures and full geometry writes on unchanged presentation remain. This is a
test-only integration, so native CLI/OS surfaces and genuine device-loss notification plus the
selected existing-owner recovery/restart outcome remain open. It does not admit a new in-process
resource-family replacement mechanism or U26-U29 completion.

The [bootstrap coordinate-consumption correction](U26_PROGRESS_2026-11-01_PREBOUND_REBIND.md)
reproduces a default-surface first-binding guard that survives its consumed surface and rejects
a fresh binding generation. The private custody regression now clears that guard on exact
consumption and retains foreign-request/resource-drop checks. Full renderer274, hardware13, both consumers122 each, strict lint/format and focused source review
pass. No actual native surface or Device-loss recovery execution is inferred.

The [reported Device-health slice](U26_PROGRESS_2026-11-01_DEVICE_HEALTH.md) connects a shared
sticky real loss observation to early normal-work admission and the existing Fatal quarantine.
The initial cross-Instance raw-handle equality/admission failures remain retained; strong Arc
identity passes the two required hardware cases, and the actual two-Window lifecycle yields the
same owner's RetainedAtProcessBoundary outcome. Original custody bodies fail three coordinator
and two native tests; fixed source passes all nine/two focused tests, complete owners1,318,
renderer275, both consumers122 each, hardware14+2 and strict lint/format. Independent follow-up
closes both custody defects; raw sealing is tracked in the progress note. Initial CPU publication
on a bound pending target remains a separate unguarded follow-up. Intentional destroy is not physical reset, and direct lifecycle recovery does not prove native
handler returned-owner custody or supervisor/replacement-child execution. U26-U29 remain pending.

The [initial-publication health fence](U26_PROGRESS_2026-11-01_INITIAL_DEVICE_HEALTH.md) adds the
required exact-target admission before root allocation and before the whole batch publication
continuation. Original M4/Metal post-loss authoring and host REDs are retained. Focused owner checks
preserve known-absent publication and primary member errors; actual recovery additionally exposes
nonterminal Retryable custody. Terminal AdmissionFailed correction passes the same actual-GPU
journey with ack/drop[1,0] and blocked_windows0 because B has no scope. Complete owners1,327,
UIdefault1,809/diagnostics1,818, both consumers122 each, required hardware15 and strict lint/format
pass. Independent source review closes the known findings; raw sealing is tracked in the receipt.
This uses the same lifecycle without a fake publication ID or an in-place GPU owner.

## M2 - Reusable publication and ordinary rendering (pending)

Units: U27, U28, U18a; U18b completes with M4 before final deletion.

The first U27 [test-only storage experiment](U27_PROGRESS_2026-10-30_STORAGE_EXPERIMENT.md) records
current candidate-failure custody and description-copy amplification in two fixed layouts. It does
not install sharing, transfer mutable kernels or select the final representation.

The [single local-update heap window](U27_PROGRESS_2026-10-30_LOCAL_UPDATE_HEAP.md) now attributes
one 1,000-row update directly: 86,955,512 requested bytes, with distinct description-buffer,
record-directory, mutable-kernel and layout/scene sites. It measures tracked allocation requests;
physical reuse, complete live sets and production representation selection remain open.

The [first production description store](U27_PROGRESS_2026-10-30_SHARED_DESCRIPTIONS.md) now reuses
exact-occurrence blocks through capture/mount/phase reads. Its one 4,008-record local update has
zero preserved clones and 18.250721% fewer requested allocation bytes, with 27 more events.
New tree/kernel construction and four full inventories remain; final validation and complete
physical-locality/memory/time gates are still open.

The later [kernel-custody slice](U27_PROGRESS_2026-10-30_KERNEL_CUSTODY.md) moves selected unique
kernels after head swap, retaining old source custody through abort/staleness and fencing failed
postcommit installation. Its corrected 4,008-record allocation window is 67,793,456 bytes / 73,159
events; the first quadratic attachment regression remains archived. Node slots grow by eight bytes,
and all-dirty cost increases are retained. New trees/layout/topology and full inventories remain.
The [resource-retirement repair](U27_PROGRESS_2026-10-31_RESOURCE_RETIREMENT.md) now cleans old
all-slot/deferred ownership with exact renderer services after handoff and fences ambiguous release
without ordinary retry. Actual-adapter reference/native-service proofs do not execute an OS surface
or submit/present GPU work; no long-session memory budget or complete U27 result is accepted.

The initial U28 [cache-order correction](U28_PROGRESS_2026-10-30_CACHE_ORDER.md) moves a valid
complete-frame hit ahead of redundant assembly with owner red/green and renderer correctness
checks. The later [adjacent text batch](U28_PROGRESS_2026-10-30_TEXT_BATCH.md) slice supplies actual
ordered-pixel and range/marker proofs for 100 compatible labels. Neither slice establishes
measured net cost, complete mixed input or full U28 acceptance.

The [wrapped-Text cache-input slice](U27_PROGRESS_2026-10-31_WRAPPED_TEXT.md) preserves the
rejected seal-only scale result and binds cache inputs to the actual Taffy owner, with unkeyed
revocation and active-resize fallback. Final default/diagnostics UI, consumers, lint and exact
local/three-scale confirmation pass. Local allocation volume falls while context residency and
startup/full-rebuild requests grow; full host costs, complete locality and M2 remain open.

The [closed mixed-input slice](U28_PROGRESS_2026-10-31_MIXED_INPUT.md) now accepts authoritative
closed resource-bearing manifests into existing compact execution, with five required-hardware
offscreen gates, full renderer unit/selected conformance/lint and exact custody evidence.
Native complete-directory publication and surface/present, broader mixed resource/lifetime
coverage and net cost remain M2 prerequisites.

The later [native-manifest input slice](U18A_PROGRESS_2026-10-31_NATIVE_MANIFEST.md)
returns a complete UI-owned Window directory to the native lifecycle, with separate assembly
counters and schema 4/workload 3 receipts. Three focused owner/host and eight required-hardware
offscreen gates pass, including nonempty effects, image-mask switches and warm viewport metadata
updates. Full affected default/diagnostics/consumer/renderer tests, actual-adapter reference
owners and strict lint pass. Exact-binary three-scale observations retain the new full-frame
conversion cost; independent allocation review passes 1,356 evidence checks and explains all
tracked end blocks, including 1,344 additional scalar-observation bytes. Original oracle failures
are retained.
Actual native surface/present/completion and complete lifetime/release-cost gates stay open.

The subsequent [authored native offscreen bridge](U18A_PROGRESS_2026-10-31_AUTHORED_OFFSCREEN.md)
connects actual UI-owned native manifests to hardware submission, queue completion and pixel
readback. Its exact-binary two-logical-Window overlay/scale/close execution passes on M4/Metal
with independent visible glyph/color and unchanged-frame oracles, 1,144-input custody and reviewed
source. Probe default/heap and strict lint pass. Separate devices and texture targets do not
prove shared-device isolation or OS surface/native presentation acceptance.

The later [shared-device authored test](U18A_PROGRESS_2026-10-31_SHARED_DEVICE.md) uses one exact
Device/Queue and independent renderers. Actual TextBlobIds collide; A retirement/destruction
leaves newly submitted B pixels and live resources intact. Both hardware modes, default/heap
probe, strict lint and final exact-binary/1,145-input custody pass. This does not prove shared
atlas, in-flight retirement, device recovery, OS presentation or complete memory/cost gates.

The [closed element-state catalog slice](U27_PROGRESS_2026-10-31_ELEMENT_CATALOGS.md) omits only
six closed-schema catalog walks in ordinary phases, preserving dynamic predicates and all full
oracles. Default UI/host 1,843, diagnostics UI 1,769, facade/heap probe 144, three required-adapter
regressions, strict lint and repository gates pass. Exact-binary/1,145-input allocation observations
retain unchanged local request counts and whole-cycle +504 bytes; independent review accounts for
every final block, with a qualified scalar-layout reconciliation. This is not a CPU-time gain or
full U27 acceptance. A slot-only census and a later raw mutable-kernel escape are rejected.
The subsequent [NodeStore total-cost experiment](U27_PROGRESS_2026-10-31_NODE_STORE_EXPERIMENT.md)
does not adopt the isolated summary: three uncensored 30-execution campaigns include a release
control without UI owner samples, retain every slow pair and do not show stable sparse-edit/
total-cycle improvement across scales. Production storage/full inventories stay unchanged.

Exit requires safe physical product reuse, mutation-boundary proof maintenance, complete mixed scene coverage, equivalent batching, and measured costs through the actual host.
No clean physical-node remount or repeated stable-phase inventory is allowed in the covered local-update workload.
Compact full-frame assembly/upload remains valid under ADR 0345 and the cost budgets.

## M3 - Consumer and product-investment checkpoint (pending)

Units: U15a/U15b, U24a, U29.

The [public native Spec run](U15B_PROGRESS_2026-11-02_PUBLIC_NATIVE_RUN.md) is now composed
from the actual shared preparation, existing native owner, wgpu bootstrap and one production
Tokio dispatcher. One through eight concrete root call sites compile from an independent
fret-only source consumer. Complete148 default/workspace and thirteen final native CPU cases,
strict lint and bounded source review pass. OS/GPU admission, full services/defaults, supervisor
and packaged journeys still gate M3.
The [independent counter executable](U15B_PROGRESS_2026-11-02_NATIVE_CONSUMER_LINK.md) now fully
links under the explicit functional dev profile and passes strict lint/format. Its frozen binary
has no OS/GPU execution: the fresh post-link console is locked, with no session intervention.

The [shared actual Spec intake](U15B_PROGRESS_2026-11-02_SHARED_SPEC_STARTUP.md) is now the
production TestApp path and enters the real native owner in CPU-only opaque-target evidence.
Complete92/135, final four custody cases, both strict lint profiles and the existing standalone
compiler harness pass. Exact Resource/panic/exit oracles close the review's two test gaps while
preserving original failures. This does not supply public native run or admit M3/U29.

The [minimal application dependency cut](U15A_PROGRESS_2026-11-02_APP_DEPENDENCY.md) removes
one actual package from the independent defaults-off consumer. Exact lock pruning, public4,
minimal88, workspace90, desktop-workspace131, default124 and four strict lint profiles pass.
The two generic menu/command and five native-handler cases remain executed in their real feature
profiles; original cfg failures and separate clean-base replay remain. Default desktop transitive
policy, kit/Model and complete M3 admission stay open.

The [command-owner correction](U15A_PROGRESS_2026-11-02_COMMAND_OWNER.md) removes the old-app
route for existing runtime data and the raw installer from the focused public module. Public4,
facade88, cookbook38, forbidden import and five actual old-example compilation/lint gates pass.
Source-policy drift is corrected without restoring a raw export; original failures remain. This
is a source seam correction, not the remaining app/kit dependency cut or M3 admission.

The [explicit Occluded owner](U26_PROGRESS_2026-11-02_OCCLUDED_OWNER.md) now passes complete
injection/behavior, native/browser lint and real Device-loss priority checks with bounded review.
No ticket, success count or polling permit is invented while parked. OS execution of this newer
source remains separate from the earlier admitted native tuple; complete M3 is still open.

The [frozen managed-native success](U26_PROGRESS_2026-11-02_NATIVE_MANAGED_RUN.md) now proves
one actual ten-checkpoint M4/Metal route with GPU completion, idle proxy and independent clean
finalization. Its source8511 tuple predates the pending Occluded owner and identifies no old
acquire failure. Packaged/public journeys, complete costs and M3/U29 acceptance remain open.

The [packaged descriptor profile](U24A_PROGRESS_2026-11-02_PACKAGED_DESCRIPTOR.md) now consumes
the original archives through a complete authenticated mirror under checkout/cache/network denial.
The inert provider executes and compiler/feature/source exclusions pass. This clears the bounded
descriptor delivery prerequisite; full independent lifecycle and authoring journeys still gate M3.

The [actual native acquire checkpoint](U26_PROGRESS_2026-11-02_NATIVE_ACQUIRE.md) reaches native
M4/Metal surface creation but fails before first presentation in both frozen routes. The separate
cause/attempt diagnostic passes affected tests, both lint profiles, build and bounded review;
the later frozen tuple passes the finite native route above. Neither the diagnostic nor this
bounded native success completes M3.

The [unused child View bridge deletion](U15A_PROGRESS_2026-11-02_UNUSED_CHILD_BRIDGE.md) removes
one old state implementation without replacing it or moving consumers. Existing Entity and
retained root/cache behavior, default lint and source-policy checks pass. Live facade dependencies
and complete M3 acceptance remain open.

The [Cargo-native package experiment](U24A_PROGRESS_2026-11-02_CARGO_MULTIPACKAGE.md) verifies
eighteen original producer archives, progressing beyond the earlier single-package resolution
failure. Its selected docking lock contains thirteen Fret inputs, not the full producer set.
Both initial HTTPS mirror attempts fail; the later authenticated mirror and bounded consumer
pass as recorded above. Early preparation
inputs do not receive release admission or alter final V1 support-closure requirements.

The [runtime source-boundary follow-on](U15A_PROGRESS_2026-11-02_RUNTIME_MODEL_BOUNDARY.md)
now checks default compilation without the existing Model owner and explicit legacy compilation
with its real census. Both runtime suites, paired compiler source-membership, final negative
imports, affected behavior/selected lint, twenty native CI packages and own-base/repository gates
pass. Pure-domain lint and inherited surface FAIL14 independently reproduce the clean base;
original failures remain sealed. The later producer and packaged descriptor evidence above
supersedes that checkpoint's next-step status; complete M3 acceptance remains separate.

The [docking descriptor profile](U15A_PROGRESS_2026-11-02_DOCKING_CONTRACT.md) now separates
code-free official metadata and synchronous public observation from the explicit old runtime.
Independent compiled source/negative import, owner/public/legacy tests and strict lint pass.
The real offline package attempt fails on inactive optional `fret-authoring`; its original runtime
Model compilation is separately addressed by the source-boundary follow-on above. The archive
failure and broader owner/journey gates remain unresolved, not M3 acceptance.

The [locked archive transport foundation](U24A_PROGRESS_2026-11-02_REGISTRY_TRANSPORT.md) now
consumes one unmodified Cargo-verified support archive through an isolated local registry. Its
five real Cargo rejection cases, receipt/replay/configuration controls and bounded source review
pass. The original shared-target sandbox denial remains recorded. This is infrastructure only:
the actual facade cut, packaged TestApp/native/Extension journeys, cold authors and root admission
remain pending; M3 is not complete.

The [native initial-batch capability](U15B_PROGRESS_2026-10-31_NATIVE_BATCH.md) is a bounded host
prerequisite with full affected correctness, focused release/offscreen and independent review evidence. It preserves the one prepared lifecycle, typed roots/results,
exact installed/release receipts and recoverable pending-target cleanup. It does not establish the
public Spec/native route, full consuming final exit, supervised restart or package acceptance.

Exit requires packaged cold-author/native/Extension use plus U29 Continue on cost, correctness, and authoring friction.
Simplify or Narrow stops broad migration and records the changed assumption.
Earlier source-level probes inform design without substituting for package isolation.

## M4 - Browser and scoped migration (pending)

Units: U19/U14b/U15c, then U16/U21/U22 after U24a/U29.

Exit requires actual browser input/IME/accessibility/full reload, journey-backed recipe/domain migration, and compile-checked public teaching surfaces.
Native measurements do not close browser gates; deferred catalogs are not mechanically ported.

## M5 - Deletion, package proof, and V1 handoff (pending)

Units: U9b/U20/U23, U24b, U17.

Exit requires the old generation and direct-apply hooks to be absent, final native/web package and workload gates to pass, and coherent registry V1 to be independently consumed.
V1 includes supervised restart/full reload and excludes in-process patching.
U25/U10b/U11b are deferred follow-on work and do not block this milestone.

The [versioned native lifecycle integration](U26_PROGRESS_2026-11-01_NATIVE_LIFECYCLE.md)
adds workload10/schema11/script1 through the existing owner: dynamic B after A completion, two
transfer cycles, B close, surviving A and retained same-lifecycle loss handoff. The complete CPU37
journey, five new dynamic host cases, full owners1,332/consumers131 per configuration,15 existing
required-hardware cases, strict lint and CLI build/admission checks pass. The published-before-Accepted
recovery race has an actual retained RED/GREEN. Native OS execution remains unadmitted under two
locked-console preflights; complete costs/memory/five release pairs and U29 stay open. These results
do not reclassify older offscreen transfer/device receipts as native surface execution.

The [exact mounted-scale checkpoint](U26_PROGRESS_2026-11-01_EXACT_MOUNTED.md) freezes the entire
complement at 100/1,000/10,000 committed records, including the explicit scaffold and excluding the
two-record dirty panel. Complete CPU and M4/Metal nine-frame journeys, actual full graph/content,
close/exit, full-cycle allocator observations and strict lint pass. A real first-frame Word-width
rounding defect has preserved owner RED/GREEN and an unchanged pixel oracle. Old row/heap tuples
remain historical. Own-base surface policy fails two new categories and inherited debt fails 14;
this is an unmerged feature-branch checkpoint, not full module, native/release/memory or U29 admission.

The [explicit test-boundary and allocation-origin follow-up](U26_PROGRESS_2026-11-01_OWNER_ACCOUNTING.md)
preserves the prior checkpoint's failure and makes the existing test-only compilation boundary
local to the regression fixture. Original-base policy now passes without scanner/ref/name changes;
both focused configurations under the new module path, strict lint and format pass. Independent three-scale direct
record-Box origins and scene-buffer transfer reconciliation reuse the immutable final-v19 profiles,
with explicit unknown role/live/copy categories. No production storage optimization or U26 acceptance
is inferred; inherited policy debt and actual native/release/full-memory gates remain open.

The [bounded scene-buffer experiment](U28_PROGRESS_2026-11-01_SCENE_BUFFER.md) freezes an instrumented
compact-slice control before comparing one private moved-buffer candidate. Core ownership RED/GREEN,
all sixteen M4/Metal cases and three whole-cycle allocation/peak gates pass. Actual retained spare,
entry stride and same-frame render metadata remain explicit; earlier failed or wrong-scope commands
are retained. Complete affected suites and strict lint pass for the selected bounded prototype;
inherited policy debt, native/release/full-owner memory and U29 remain open. The relative per-buffer
capacity bound does not amend the frozen live budgets.

The [native diagnostic admission](U26_PROGRESS_2026-11-01_NATIVE_DIAGNOSTIC.md) records actual
visible-surface static journeys at all three exact scales and an acknowledged scroll journey.
Its original typing startup fails before input on empty font-trace rows; the bounded correction
passes real regression RED/GREEN, required hardware and affected checks. Fixed-source native replay
remains unexecuted after a locked preflight. All late samples and unexecuted dynamic rows remain;
neither the short development series nor a built release artifact passes the release/memory/U29 gates.

The [default-off Recorded lifetime evidence](U26_PROGRESS_2026-11-02_RECORDED_STORAGE.md) observes
unique two-Vec payload construction/final destruction at actual isolated CPU lifecycle seams.
Clone/fallback/panic controls and three complete scales pass; render live capacity returns to zero
at every immediate driver-return sample. Affected hardware/host/consumer and corrected strict
checks pass, retaining the original lint failure and both source families. This does not complete
deep/exclusive live roles, shared/GPU storage, copy/peak or native/release admission.

The [fixed direct compact reference](U28_PROGRESS_2026-11-02_DIRECT_REFERENCE.md) now supplies a
fresh-only default-off alternative in the same renderer, retaining complete admission/preparation
and primitive execution while bypassing both scene-encoding caches, their maintenance and payload
alignment. A real four-readback warm RED/GREEN, ten mixed cases per selection, sixteen workbench
hardware cases per selection, actual boundary counters and private scratch reuse distinguish the
route from a flag or forced miss. Affected owners, strict checks and bounded release controls
pass; original macro/lint failures and source variants remain. Native functional replay, the
frozen paired release campaign, full memory/copy budgets and production strategy choice are open.

The [prepared-device actual-GPU heap observations](U26_PROGRESS_2026-11-02_GPU_HEAP.md) extend the
existing exact-complement pixel fixture with optional process-wide DHAT windows. Six fixed
single-scale/current-or-direct processes complete 54 UI frames plus independent references,
full graph/pixel/resource checks, close and final exit. Snapshots stop after actual driver return
and, for the full cycle, after all run-local owners drop. Original no-profiler controls and
affected default/combined/strict checks pass. The observed mode differences are small relative
to the gross cycles; one sample per tuple is no latency/strategy verdict. Native/release,
exclusive live roles, machine copies, RSS and native/GPU memory remain unverified.

The [bounded Parley count correction](U28_PROGRESS_2026-11-02_PARLEY_CLUSTER_COUNT.md) preserves
complete real glyph counts through the former eight-bit and inline-sentinel boundaries, with
source/path consumer, release, affected renderer/probe and original hardware controls. Its
private storage grows by four bytes on this target. The pre-implementation capacity-control
failure, original corpus and format failures remain; reserve selection requires a new
same-dependency comparison contract. Registry delivery and complete U26-U29 remain open.

The [same-dependency capacity comparison](U28_PROGRESS_2026-11-02_CLUSTER_CAPACITY_REJECTED.md)
completes both actual-GPU arms and all prescribed candidate checks but rejects the hint: gross
requests/events fall while three observed global peaks violate the frozen no-increase rule.
Only the experiment's line is removed; the original repaired-dependency materializer, both
arms, source/binary identities and all unfavorable results remain. This is a bounded rejected
experiment, not production optimization or native/release/full-memory/U29 admission.
