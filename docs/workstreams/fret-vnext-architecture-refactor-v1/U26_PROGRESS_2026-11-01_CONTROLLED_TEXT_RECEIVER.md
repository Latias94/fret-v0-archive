# U26: controlled text receiver and ordinary editor custody

Date: 2026-11-01. Base: `04da957b673214891d225b4f01ad44205c02a7b1`.
Status: implemented and functionally verified on the explicit test tuple; the legacy-surface
policy gate remains FAIL. Final format, four required-hardware cases and named source custody
pass. The [raw receipt](evidence/u26-controlled-text-receiver-2026-11-01/README.md) preserves the
original failures and verification limits. No U26, U27, U28, U18a, U24a or U29 completion is claimed.

## Value receiver and proposal ownership

The ordinary neutral `text_input(value)` lowers to the existing single-line kernel. The View
Entity owns the committed String. A typed `TextEdit { previous: Arc<str>, value: String }` listener
receives a proposed base-buffer change; preedit and navigation do not emit committed values.
The kernel clones only the eight private EditingState fields, invokes the exact current receiver,
revalidates admission and installs the proposal and edit effects only after acceptance. Entered
Entity mutation/revision/invalidation still follows the existing non-rollback contract on author
refusal or panic. Repeated inputs before publication use the accepted kernel bytes as previous
text. Old frame props cannot overwrite that accepted buffer.

Keyboard/IME, supported commands, cut/paste completion, accessibility SetValue and platform
replace/mark use this boundary. Read-only selection and queries can omit a listener. Unsupported
accessibility ReplaceSelectedText is not advertised and fails closed. The ordinary advanced
constructor rejects legacy Model props before listener binding or output; it does not silently
convert or adapt a Model. Neutral composition and the sole `fret::authoring` facade forward the
same receiver rather than adding a public binding context.

## Same-epoch publication and resources

A private prepared plan authenticates Window, scope, epoch, current source head, exact element
record/provenance, Entity placement, live accepted bytes, focus disposition and the target sealed
listener. Runtime retains exclusive Application authority from preparation through installation.
After the one head swap the actual editor Box moves to the target kernel, its handler is replaced
with the target binding, and timer routes move between publication-local maps. Pending clipboard
tokens keep their existing AppWindow/origin ingress; a terminal delivery consumes its token once
even when the author refuses its text proposal.

Before the first move the plan revalidates all editors, token routes and exact temporary topology/
focus-layer coordinates without allocating. The temporary proof compares the live topology epoch,
ordered layer IDs and focus flags, root map and current focus; it is not retained normal-phase
inventory authority. Changed ancestor gates are rechecked without constructing reachability
sets. The existing shared-description and physical transfer eligibility stays narrow.

A different identity or authored value does not claim continuation. Active preedit, selection
dragging or any owned pending timer/clipboard work rejects before swap until an explicit host
disposition exists. An idle, token-free replacement receives fresh editor state (caret at the end,
collapsed selection, no inherited focus or preedit). Abort leaves source editor/resources intact.
Any failure after swap, including before the first move, fences execution and requests recovery;
it does not restore the old head or retry ambiguous cleanup.

The target clears old bounds, metrics, font keys, blobs and platform visual snapshots. Reserved
release storage carries old blob IDs exactly once. Final target layout refreshes CPU text/caret/IME
geometry with current bounds, fonts, scale and accumulated render transforms before the first
dispatch, platform query or paint. Platform point/range queries map through current target
transforms. Structural snapshots derive the actual focused controlled kernel's Idle/Active bit
and never store preedit text.

## Original failures and corrections

The original six-input gates retain missing selection/preedit failures (06 and 08). The first
continuation gate (11) passes five cases and fails a directed-selection expectation on the
normalized platform range. That observation is corrected without weakening the required directed
(3,1) snapshot or endpoint behavior. Integration16 rejects five cases because the draft reads an
unpopulated publication scale field; it is corrected to use the actual final-layout scale.
Integration18 passes all eleven cases, before later review fixes and additional tests.

Private owner fixture20 uses nonexistent Runtime reporter/republish APIs; the fixture is corrected
to the real LifecycleWindowUiStore and separate reporter custody. Focused22 passes 52 proposal,
accessibility and legacy tests but six owner cases stop at a stale global-snapshot observation;
they are not production failures. The fixture now reads the actual current kernel snapshot at
that pre-paint boundary.

Review26 is not valid production RED: moving the last Entity handle into publish makes the fixture
stale. With root handles retained, review27 executes two genuine failures: legacy props are
accepted and translated range bounds omit (+100,+50). The corresponding production corrections,
point-query inverse mapping and exact error assertions pass in focused31. Original command/failure logs remain immutable.

Independent source review identifies and corrects rejected-command application fallthrough,
post-swap focus/attachment allocations, unmatched pending-token disposition and stale structural
IME activity. Both bounded follow-up source reviews close the reported findings without additional P0-P2.
Focused31 executes 75 tests successfully (1,652 unselected), including eight private owner gates
and fourteen real-ingress cases. CompleteUI42 passes 1,804 tests and fails one new panic fixture:
after the author panics, the Runtime correctly fences ordinary Entity reads, but the fixture
unwraps such a read. The corrected fixture explicitly requires that refusal and observes the
actual entered value from the Entity's test-only Drop receipt after owner retirement. It retains
the revision, editor-state and resource assertions and does not add a production escape from
the fence. CompleteUI62 now passes all 1,805 default UI tests, including this corrected gate;
one manual layout-evidence case is skipped by that suite and explicitly passes in Layout55.
Source inspections remain distinct from executed verification.

## Connected Workbench and actual GPU scope

The existing Workbench has an opt-in field and mirror, with the committed draft held by its View.
Observations do not feed state back to authoring. A real public lifecycle Extension installation
supplies one previously absent scalar Resource observed only by LocalPanel, triggering an
independent nested publication without a focus-changing click. CPU36 passes the complete text/
reverse-selection/IME/publication/deduplicated-commit/close journey. This is one absent-to-provided
installation, not repeated provider replacement or native OS IME input.

GPU37 runs on Apple M4/Metal: the existing three native-manifest cases pass and the connected case
fails its last literal comparison. GPU39 preserves that failure with bounded SceneOp diagnostics:
322 differing pixels occur exclusively in the final two rows of a 40px reference band ending
exactly at the old viewport edge. The reference and consumer now both use 320x280, keeping the
complete third literal band inside the viewport. No crop, pixel tolerance or renderer behavior is
changed. Temporary diagnostics are removed. GPU41 passes the new required-hardware case, and
the final Hardware71 executes all four native-manifest cases successfully on M4/Metal.

Every mirror pixel matches independent literal MMMM, WWWW and WMW reference bands after actual
edits. A separate selection baseline precedes preedit; multiple rows of preedit-only purple glyph
ink are required, rejecting selection/caret/underline-only changes. The complete active-preedit
field remains pixel-identical across LocalPanel's independently visible update and ignored
ordinary input. Commit plus text echo changes committed value once. The consumer submits ten
GPU frames and the oracle submits two; completion, mapped readback, peer isolation after consumer
close, exact resource retirement and final exit execute. This remains offscreen GPU correctness,
not OS-surface presentation or a native OS text-client/IME claim.

Consumer36 passes 105 cases and fails one newly authored facade fixture expectation: startup had
already published its initial Window, so the next idle frame is correctly Idle rather than a new
publication. Its correction also requires the initial mirror test ID; Consumer56 now passes all
106 cases, including the unchanged corrected facade and Workbench journey, with nine manual
hardware/measurement cases skipped. No failed run is rewritten as PASS.

## Verification tuple and unresolved policy gate

Final Cargo checks are serial, use Rust 1.92 and the shared target directory, and retain the locked
offline dependency graph. The explicit low-storage tuple disables incremental compilation and
omits only fret-ui test/dev debug symbols. Test optimization, debug assertions and requested
features remain enabled as before. This is neither a release timing tuple nor evidence that
the ordinary debug-symbol profile passed.

Strict owner Clippy65/66 and heap-enabled consumer Clippy60 pass. Earlier lint failures and the
equivalent short-circuit let-chain/read-only-borrow corrections remain in the raw record. The
final 920 named local Rust/build input hashes match the pre-acceptance freeze; this names local
source custody only, not exhaustive external inputs, final binary identity or performance.

During Diagnostics49 compilation, an attempted new full worktree for a future native-input
worker exhausts the remaining disk while copying existing goldens. No worker had started.
The failed Git operation leaves neither that checkout nor a worktree registration; a guarded
cleanup stops on the absent path before running any removal. Existing source, other worktrees
and target caches remain. All 920 named inputs still match. The setup failure and the fact that
the enclosing shell's later mkdir masks Git's failing exit are recorded explicitly. The empty
task-owned branch is later deleted only after checking its exact original base and absence of a
registered worktree. Diagnostics49 subsequently passes all 1,814 tests and HeapConsumer50
passes all 106 tests. Native adapter preparation is deferred rather than starting another full
checkout. This is not a release measurement or an invisible exclusion of a failed timing run.

The extra legacy-surface gate68 fails with 14 growth categories against the workstream baseline
`7c9c5362d2e275badd59a57f64657204a60c0638`. An immutable-Git control finds all 14 categories
already growing at this slice's prior HEAD `04da957b673214891d225b4f01ad44205c02a7b1`.
The separate delta69 against that prior HEAD still fails in two categories introduced here:

- `host.ui-tree-generic`: 2,136 to 2,138 textual occurrences in fret-ui, including the private
  topology proof's `&UiTree` parameter and its mechanism-owner implementation.
- `state.global-api`: 250 to 252 occurrences in fret-ui, from two test-only `set_global`
  configuration calls for interaction/platform behavior.

These counts do not describe a new ordinary public authoring context, but the gate is still
FAIL. No scanner, baseline, rule, waiver, type alias or public interface is changed to suppress
it. This receipt therefore cannot claim that all repository gates or the legacy migration
policy pass. The failed commands, immutable prior-HEAD control and actual source delta are
preserved separately from functional verification.

## Final verification and remaining scope

| Check | Executed outcome |
| --- | --- |
| Complete default UI62 | 1,805 PASS; one manual layout case skipped in this suite |
| Explicit layout55 | 1 PASS; the other 1,713 library tests are unselected, not failed |
| Complete diagnostics UI49 | 1,814 PASS; one manual layout case skipped in this suite |
| Minimal facade and default probe56 | 106 PASS; nine manual cases skipped in this suite |
| Minimal facade and heap-profile probe50 | 106 PASS; nine manual cases skipped in this suite |
| Strict all-target Clippy60/65/66 | PASS for both UI modes and heap-enabled consumers |
| Workspace format70 | PASS (`cargo +1.92 fmt --all -- --check`) |
| Required M4/Metal hardware71 | Four native-manifest cases PASS; 25 tests are unselected by this explicit filter |
| Layering43, topology44, ADR45, workstream46, skills47, whitespace48 | PASS |
| Final workstream/ADR/skill/whitespace74-77 | PASS after the final documentation updates |
| Retained-state debt67, default teaching72, legacy-policy unit tests73 | PASS; policy unit tests execute 22 cases |
| Legacy surface68 / delta69 | FAIL: 14 baseline growth categories / two current-slice categories; no waiver |

The final 920 named source/build inputs and all 50 changed Rust/contract snapshots match the
executed candidate. The three paths differing from the earlier review freeze contain only the
documented Clippy branch spelling, read-only test borrow and corrected panic fixture/`Rc` import.
Original source review files remain unchanged, including their then-pending runtime conclusions;
the later parent test records supply execution separately. Native OS presentation and frozen
release/copy/allocation/live-set campaigns remain open.

Layout55 observes `ElementKernelState=1000`, `KernelLocalState=32`,
`KernelPhaseProducts=952` and `BoundTextInput=1288` bytes in this diagnostics-off 64-bit build.
The controlled slot adds eight bytes to the common kernel's prior 992-byte inline layout.
Text staging, whole-store scans,
geometry shaping, reference operations and retirement remain total-cost work. This correctness
implementation does not establish a timing or memory-budget benefit. The original non-text
scenarios retain their defaults, but their newly enlarged owner layout is not a frozen cost
control. No U26-U29 completion is claimed.

The bounded next-step source intake finds that the concrete native lifecycle currently translates
only size/scale events; keyboard/focus/IME forwarding and native consumption of frame text
snapshots are not connected. The next useful native slice is an admitted single-Window event
adapter plus exact post-frame IME activation/caret feedback to the retained OS Window. Real
input-method candidate placement and composition continuity still require an interactive
desktop receipt. Existing query/replace/mark owner methods are not evidence of an attached OS
text client; add a lifecycle bridge only for an identified platform consumer.
