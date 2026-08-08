# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-08-08

Plan: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`

This is the sole mutable unit checklist. A unit is complete only when every applicable acceptance
scenario and Verification Contract gate in the plan has an observed result in
`EVIDENCE_AND_GATES.md`.

## Unit status

- [x] **U1 - Freeze vNext contracts and active truth**
- [x] **U2 - Lock baselines, package roles, and migration gates**
- [x] **U3 - Establish concrete runtime and epoch ownership**
- [x] **U4 - Implement scoped Resources**
- [x] **U5 - Implement transactional Extensions**
- [x] **U6 - Make Task and Subscription quiescent**
- [x] **U7 - Remove UiHost propagation and merge UI integration**
- [x] **U8 - Land the sole View/RenderOnce/IntoElement path**
- [ ] **U9a - Close vNext retained-code authority and fail closed on legacy retention** (partial)
- [ ] **U8a - Close public authoring contracts before facade freeze**
- [ ] **U9c - Land placement-owned virtual windowing and close retained scan debt**
- [ ] **U10a - Establish mode-neutral runtime recovery coordination**
- [ ] **U12 - Establish the backend-neutral render contract**
- [ ] **U13 - Establish the native host**
- [ ] **U11a - Establish supervised native restart**
- [ ] **U18 - Close normal FlatCompat by render class**
- [ ] **U19 - Establish the web host and full-reload truth**
- [ ] **U14a - Establish the minimum host-neutral primitives and one deep vertical slice**
- [ ] **U15a - Isolate and freeze the minimal facade, defaults, diagnostics, and test harness**
- [ ] **U15b - Compose public native startup and supervised developer journey**
- [ ] **U24a - Run early packaged native cold-author and Extension preflight**
- [ ] **U14b - Close native/web interaction-owner parity**
- [ ] **U15c - Compose public web startup and full-reload journey**
- [ ] **U16 - Migrate shared component and recipe consumers**
- [ ] **U21 - Migrate domain ecosystem waves**
- [ ] **U22 - Migrate apps, scaffolds, gallery, and current docs**
- [ ] **U9b - Retire the generic element-state generation**
- [ ] **U25 - Produce trustworthy patch manifests**
- [ ] **U10b - Add the runtime-owned in-process patch coordinator**
- [ ] **U20 - Delete the old host stack and aggregate dependents**
- [ ] **U23 - Delete the old API generation and remaining crates**
- [ ] **U11b - Adapt Subsecond behind the final safety gate**
- [ ] **U24b - Validate the final packaged graph before publication**
- [ ] **U17 - Publish coherent editor-workbench vNext V1 and hand off external validation**

## Current execution

U8's base lowering unit is complete. The production Entity/View/RenderOnce/IntoElement path now lowers primitive,
downstream direct advanced, and RenderOnce children through one publication contract. Direct and
nested components observe App, Workspace, and Window Resources through the same render attempt,
and exact placement invalidation follows every committed scoped update. Compiler-owned fixtures
prove root availability of the 12-noun vNext vocabulary, representative capability and raw-integration exclusions, and downstream
coherence without parsing Rust source. Complete Window publication products, exact placement
identity, atomic head replacement, owner-bound work, and tear-out identity already have runtime
evidence. Required-missing Resource interest and retry are now implemented under U9a/R9 rather than
being misattributed to U8 authoring closure. Packaged
cold-author judgment belongs to U24a; complete hosts, consumer migration, and old-facade deletion
belong to their later units and did not block U8 closure. No second prelude, feature-gated vNext
facade, or old-to-new forwarding layer was added.

The 2026-08-04 public-author audit found that U8's existing compile fixtures prove name availability
and base lowering, but not a complete editor-author journey. `UpdateCx` cannot dynamically allocate
an Entity; Pressable activation still fixes a unit result; unkeyed runtime iterators can drift child
identity; optional composition is only an accidental `Option::IntoIterator` path; third-party
Extension construction still requires maintainer plumbing; and the runnable vNext fixture manually
assembles raw Application, scope, and Window UI authority. U8a owns those amendments after U9a's
safety prerequisites and before U14a or U15a. U5 and U8 remain complete only for their originally
accepted graph-mechanism and lowering scopes; no amended authoring clause is marked implemented.

The first U8a correctness prerequisite is now closed without widening the author surface. A
stateless Window listener carries an opaque runtime-created invocation-scope token into its
captured-Entity update, so `UpdateCx` resolves Window and Workspace Resources through the admitted
publication rather than silently falling back to App scope. The token is invocation-lifetime-bound,
and a foreign Application is rejected before the update callback runs. Regression tests cover a
Window override and a Workspace fallback. This does not yet remove the broad transitional
`ActionCx`, add event-time Entity allocation, or implement typed outcomes, so U8a remains open.

U9a has sealed concrete stores for framework kernel state, and the retained virtual-list host no
longer uses generic `Any` or `TypeId` dispatch. Legacy `ElementContext` provider values have also
left retained element state: they now exist only for the lexical callback extent as counted
`FrameLocal` carriers, unregister after successful destruction, and leave a poisoned census
blocker plus supervised-restart request if destruction panics. Framework erasure in that active
frame is permitted by ADR 0336; it is not another retained state store. One
`FrameCodeCarrier<T>` owns the provider value and lease, so sibling UI code cannot substitute a
payload or finish through an unrelated `Application`. It intentionally avoids strongly retaining
the full runtime, which would permit retained cycles and relocate shutdown into carrier drop.
Live-runtime destructor, unregister, and owner-reaper failures are isolated and preserve first-fault
restart arbitration; terminal completion after runtime teardown stays bound to the original ledger.
Live-runtime direct carrier teardown now has an explicit `Deferred | AfterSuccessfulRelease` reaper
policy and a closed outcome for clean release, value panic, accounting fault, or reaper panic. It
unregisters the temporary `ActiveExecution` without reaping, keeps the main carrier on value or
accounting failure, and never starts a reaper from `CodeLease::drop` during Rust unwind. Entity owner
close, handler/resource batches, shutdown, handler replacement, and live-runtime pending Window
handler/source cleanup use the appropriate boundary. Pending Window Handler and Subscription source
declarations now move one `TransferableCodeCarrier<T>` that owns both the user value and its exact
lease. They validate the registering runtime before census mutation, transfer only at the registry or
activation boundary, and use the original ledger after `Application` teardown. A terminal value-drop
panic remains isolated and counted. Staged Extension Resource values remain caller-owned through
inert validation, then move into an opening-owner `TypedState` carrier before the close guard can span
a driver turn. Pre-close rejection uses no-reap unregister before returning the original value;
commit transfers the same carrier into `ResourceStore`, and accounting uncertainty requests restart.
Compound Entity, Resource, Task, and Entity-Task callbacks hold a
runtime-wide reaper deferral through callback cleanup, explicitly no-reap unregister the outer
`ActiveExecution`, and run one final reaper only after every required cleanup releases. Callback
panic remains primary over cleanup, accounting, and unrelated owner-reaper failures; incomplete Task
records stay fenced for supervised restart.
Equal-identity/equal-descriptor Window Subscription reuse now keeps the newly declared but unused
activator as publication-bound counted code through commit. Post-commit activation releases the
complete reuse set with no reaping, runs one final reaper, and only then starts new sources;
abandonment and retirement drain the same bucket. Cleanup or reaper failure preserves the committed
head and returns restart-required rather than reporting false activation success.

External Window publication retention is now counted exactly. The prepared publication guard
registers one root-owned `ExternalRegistration` with exact Window/publication diagnostics before
the sibling UI product becomes reachable and returns one non-cloneable receipt that moves into the
private product. Safe publication is available only on the retention-registered prepared typestate;
the runtime-only code-free lane is explicit `unsafe` integration machinery. Candidate abort,
unconsumed receipt, and receipt loss before commit fail closed without changing the Window head.
Replacement, close, and shutdown consume the receipt only after all UI fields are destroyed; a
replacement receipt consumes an opaque request bound to runtime, Window, retired publication, and
swap nonce and produces one non-cloneable proof. Only proof acceptance retires old runtime products
and yields the source-activation typestate. Failed or unaccepted retirement keeps the new head,
retains a named blocker, and aborts unstarted sources before any activator runs.
`Application` and `WindowUiRuntime` now share one strong lifetime anchor, so dropping the Application
first cannot remove accounting before UI teardown. Non-empty runtime abandonment closes admission,
clears heads, destroys every UI product, and then releases the anchor; successful destruction
releases its carrier honestly, while destructor or accounting failure retains a named blocker or
ledger poison. Outstanding products now live in a per-publication index. Each receipt retains its
root carrier; audited claims normalize to exact Extension-root generations, validate against owner
ancestry and the live Extension ledger, and register exact generation carriers. Incomplete products
still block every departure; complete disjoint products do not. The runtime now issues a
transaction-bound exact pre-close batch for complete intersections: each named current head must
retire, preserve Window management/platform binding, release its receipt, and contribute to one
sealed proof before owner close. A runtime-issued preparation-only all-Window shell now enumerates
every managed Window in stable scope-key order, validates the exact retire subset and current
runtime/UI product coordinates, and captures code-free platform/scope/publication/bounds/root/
interaction reconstruction data before any target can be consumed. Dropping that batch requests
restart and every preparation failure preserves the old heads, products, enrollment, and platform
bindings. Retirement proof is no longer a terminal success: after owner close and graph apply, the
runtime retains `ExtensionClosing`, the close guard, and a code-free pending commit, then requires one
sealed reconstruction acknowledgement per retired Window before returning `ExtensionCommit`.
Opening Extension activation sessions and deadlines remain unstarted behind that barrier. Request
drop, forgotten handles plus the bounded runtime deadline, foreign proof, panic, and shutdown fail
closed under the sticky first fault. The runtime now consumes each exact reconstruction target into
a private transaction-bound publication admission, validates the matching draft/render attempt, and
can prepare owned inactive candidates for multiple Windows without retaining `Application`,
publishing a head, activating a source, or acknowledging reconstruction. Candidate cleanup aborts
runtime products before the generic reconstruction fault. Each inactive target now builds one owned
detached UI sibling under the exact runtime cleanup barrier. Preparation and retention registration
keep UI-first rollback through Handler sealing, source installation, and mutation-after
root/Extension-carrier or product-index insertion. Explicit owner-reap checkpoints run after
preparation and registration before either half can become reachable; reconstruction carries only
the exact target-derived `ExtensionClosing` permission, releases its deferral before the generic
barrier, and restores depth relative to nested deferrals created by user Drop. Abort destroys every
UI field before consuming the unpublished request/receipt, removing carriers/index state, and
clean-aborting the runtime candidate. Batch cleanup continues after one sibling failure, while
runtime-owned restart staging and checked-out-target ordering preserve the precise UI/carrier/reaper
fault over the generic fallback. Exact intersecting production products remain restart-only because
the success acknowledgement/publication path is still absent.
Complete inventory proofs are non-cloneable and require explicit unsafe consumption by their exact
prepared product. Preparation now binds the exact Entity, resolved Resource-provider, Handler, and
Subscription origins to one runtime/Window/publication inventory. The ordinary production path may
mark it complete only after `fret-ui` exhaustively classifies the detached publication, tree, nodes,
frame variants, and Window element state. Carrier and index release are one panic-isolated
accounting boundary, including partial multi-origin failure.
Fresh install remains available. Sealed code-free `WindowUiPublication` products now register
complete and no longer block an unrelated Extension replacement. Legacy typed state, model/global
observation or model-backed elements, static SVG pointers, diagnostics callsite pointers, and test
behavior remain explicitly incomplete and continue to force restart before departure. This closes
the production retained-field/provenance inventory slice. Reconstruction now allocates fresh View
placements and rebases interaction provenance only through one unique same-`GlobalElementId`,
same-`EntityId` occurrence; changed or ambiguous identity fails that target closed. A consuming
precommit transition now requires the complete descriptor set and one paired inactive candidate per
exact runtime target. Partial preparation consumes and aborts the whole batch, while the complete
move-only set can now enter exact batch admission. Admission revalidates every reconstruction
capability, source origin, and platform Window, then reserves all executor permits before any
activator or managed Subscription registration runs. One exclusive runtime-store reservation spans
pre-reserved UI-map insertion and an allocation-free multi-Window head swap, so the method boundary
exposes the complete replacement product/head set together while preserving disjoint Windows. The
post-commit typestate now consumes the exact admitted source batch without reopening ordinary
dispatch. Each source revalidates its committed reconstruction coordinate and platform binding,
then consumes a sealed source-bound registration token carrying its exact identity, original
activator, and pre-reserved permit. Middle failure makes started sources cancellation-reachable,
removes the unstarted tail, releases every unused permit before one final reaper, and leaves every
committed product/head visible under sticky restart. After that reaper, every committed member and
exact active source is revalidated; a normal gate transition or identity mismatch cancels all
started sources instead of returning Activated. A source-free batch requires no execution ports or
platform-source lookup. Activated reconstruction retains the armed exact-source witness. Its private
kernel-ready transition validates the committed runtime/source/barrier and exact UI product sets,
releases every render-attempt pin under one owned deferral and one consuming final owner-reap
checkpoint, then repeats the validation after resulting destructors and owner close. Reaper panic,
a nested deferral retained by user Drop, UI drift, or source-owner closure fails closed. The resulting
`KernelReadyNoProof` runtime/UI typestates keep sources, barriers, targets, and the reconstruction
request armed and expose no detached acknowledgement or proof value. Abandonment retires sources
and fails closed while committed heads/products remain visible for supervised recovery. The
post-reap checkpoint also requires fresh attached placements, live placement owners, and
independent owner/dependency Entity leases at their recorded revisions; a primitive-only
publication may have no placements. Its consuming production acknowledgement transition now
revalidates the complete replacement-plus-preserved UI/attachment set, repeats replacement
liveness, acquires affected and preserved finalization pins, and moves exact source/barrier
authority plus the affected/preserved/absent Window identity into the transaction ledger. The
private UI finalizer keeps its complete descriptor set and exclusive store borrow while an unsafe
owner-crate attestation seals the proof. The same runtime call accepts it, releases pins under one
reaper deferral, re-enumerates every managed Window, revalidates replacement and preserved
Entity/source liveness, then commits and reopens dispatch. Guard or proof loss fails closed and
source/barrier cleanup remains armed until commit. U9a still has generic-state deletion, frozen
Window runtimes, legacy action hooks, complete interaction patches, renderer
submission/presentation, and final old-epoch-zero coordination open. Pending Handler and
Subscription values already move atomically with their original carrier leases. They now also share
the exact draft cleanup barrier: close seals late declaration admission before carrier registration,
fallible rejection returns the original values, and the infallible assertion path defers owner
reaping across the complete rejected sibling set before one final reaper. Checked-out target
coordination includes request abandonment, retained participant failure, and candidate failure, and
delays the generic reconstruction fault until every derived runtime holder cleans. Failed batches
cannot accept or seal success. This is runtime-enforced ownership rather than a Rust borrow; a
forgotten holder still relies on the bounded transaction deadline.

Required Resource failure on a current placement now records one code-free interest keyed by the
placement generation, declaration, lookup-start Window, resolution stamp, and monotonic attempt.
The failed draft publishes no dependency or product and leaves the current head unchanged. An
eligible direct provider or committed Extension Resource graph schedules the current placement at
most once; unrelated and rejected Extension providers schedule nothing. A newer failure rearms the
interest, while successful required/optional lookup, successful publication without the dependency,
scope rebind, placement detach, and Window retirement clear obsolete state. First-publication
failure remains an explicit retry because an aborted never-published placement has no retained
author callback or current membership.

Extension replacement no longer silently resets state. Contract version 2 records one incoming
`Reject | Reset | Migrate` disposition and the low-level manifest defaults to `Reject`. `Reject`,
missing migration support, and clean encoder failure return the incoming Extension before
destructive close and preserve the installed graph, revision, Resource values, owner state,
ordinary admission, and restart state. `Reset` transfers no old state. `Migrate` is operational for
exact scoped `SnapshotBytes` overlaps: departing encoders run under counted execution, every source
and codec is exactly restored before one move-only batch seals, old work quiesces and typed state
reaches zero, and opening decoders replace staged defaults inside the existing counted carriers
before atomic Resource/graph publication. Post-close failure keeps all opening state runtime-owned,
destroys every value and codec under one deferred-reaper batch, returns no retry Extension, and
records the sticky first fault plus code-free decoder error. Runtime-owned terminal teardown records
a transaction-level `Abandoned` reason for sealed migration and uses the same batch cleanup. Pending
replace/uninstall state, opening carriers, close authority, and the bounded deadline are now
runtime-ledger-owned behind an opaque no-Drop identity. Drop, `mem::forget`, never-poll, late-poll,
sticky-restart, and runtime-shutdown paths converge on runtime-owned cleanup without retaining the
runtime or pinning `ExtensionClosing`; late-poll teardown unwind removes the ledger slot before
resuming the primary panic. The transaction timeout is independently finite when owner quiescence
is unbounded, and official native/web event loops consume it instead of relying on delayed
Dispatcher callbacks. Deadline expiry observes exact owner quiescence before the transaction
fallback so Task and Subscription blockers retain first-fault priority. Every committed Extension
generation now has a runtime-owned root session. Pure-data generations activate without ceremony;
required executable declarations remain admission-closed until complete activation, with runtime
time deciding the terminal deadline disposition before author code and after success, error, or
panic. Exact-generation Task and Subscription work survives dropped public observation handles,
preserves natural Task completion, and is cancelled by replacement, uninstall, or shutdown.
Production Extension Subscription activation uses a code-free inbox, counted callback route, exact
diagnostics, and panic fencing. The runtime exact pre-close Window retirement typestate now proves
the synthetic complete-product ordering and preserves the first fault on duplicate, foreign,
partial, or cleanup-failed acknowledgements. Production attribution now selectively completes only
the audited sealed class and keeps every known legacy/static/diagnostics gap conservative. The
prepare-only participant closes all-Window snapshot/preflight without exposing retirement or proof
authority. Destructive retirement, inactive reconstruction failure cleanup, exact same-Entity
replacement placement rebasing, atomic all-Window publication/source activation, and ledger-owned
finalization through atomic commit now exist, but this does not close U9a: ordered focus fallback,
caret/selection/IME transfer, external/shared Scroll mounted-state isolation, VirtualList anchor
transfer, cross-process attachment reconstruction, renderer submission/presentation, and final
epoch coordination remain open. The
in-process participant now freezes exact Window/Workspace attachment coordinates, including the
resolution stamp, and revalidates the complete target-plus-preserved set before retirement proof
sealing, across reconstruction, candidate construction, admission, publication, source activation,
and the final kernel-ready reaper. Attachment ABA fails closed without reattachment. Active IME
preedit is now an explicit restart-only blocker before an exact retirement target can be consumed;
this does not claim host-mediated text-state transfer.
U8a still owns the typed third-party
builder, local contribution keys, activation slots, child sessions/factories, observation, and
per-scope authoring contract.

Stateful and stateless authoring now share publication-owned handler reachability. Runtime
membership is a sealed `WindowRoot | Placement` enum; root handlers use runtime-root code origin,
install inactive, become reachable only with the current Window head, and retire through the same
census and panic-isolated cleanup as Entity listeners. Typed Pressable activation exercises this
path through `ComponentCx::listener`. Current Window publication layout, recursive measurement,
paint into a caller-owned Scene, post-layout runtime-snapshot refinement,
pointer/keyboard/timer dispatch, accessibility ingress, semantics, command snapshots, and platform
text-input query/edit now share one borrowed exact-publication phase. Typed Pressable
pointer, keyboard, and accessibility activation reject stale publication membership. Execution
panic—including stale typed-state destruction during frame preparation—records the first exact
Window/publication/phase fault, closes ordinary admission, resumes the primary payload, and leaves
only supervised shutdown admitted. ManagedSurface and debug virtual-list layout also read the
publication-owned state while the legacy runtime is borrowed. Platform TextInputRegion hooks and
bound TextInput/TextArea model-failure timer cleanup also remain publication-local; same-identity
replacement cannot reach retired hook state, and a platform callback panic records the exact phase.
Legacy `UiTree` wrappers and callback hooks remain migration-only until U9b consumer zero; they are
not vNext authority and may not gain new callers. Stateless Window-root handlers now receive a
stack-borrowed runtime action-state port from the admitting publication phase, so timer and
transient-event mutations cannot fall back to the legacy `ElementRuntime` or recover publication
authority from `Application` alone. Target-host renderer submission and presentation remain
U12/U13/U19 work; final legacy callback-state deletion remains U9b work.

The consumer audit found that the original U9 ordering was impossible without either migrating a
repository-wide legacy authoring generation early or adding a second implicit Entity/state bridge.
The plan now separates U9a's fail-closed vNext retention authority from U9b's physical deletion.
U10a may implement mode-neutral recovery after U9a without patch manifests; after U24a proves the
packaged native product and records the early public-path restart regression baseline, U25 owns
manifest authenticity and U10b owns the fake-engine transaction model. U11b alone owns the final
paired restart-versus-patch R33 disposition campaign, and it runs only after U23 freezes the
destructive source topology that the campaign measures.
Production in-process patching remains unavailable while U9b is open. Supervised restart is the
honest native path throughout that interval.

The current code contains exactly these two known U9b debts:

- `crates/fret-ui/src/elements/runtime.rs:WindowElementState.next_state`
- `crates/fret-ui/src/elements/runtime.rs:WindowElementState.rendered_state`

These fields currently mix persistent user state, callback registration, and framework mechanism
state. Split those responsibilities into their final owners before deleting the generic maps:

- persistent application state belongs to `Entity<View>` or an exact Resource;
- event and action code belongs to owner/epoch-aware handler bindings with publication membership;
- advanced element values and phase carriers are frame-local;
- code-free framework state belongs to sealed concrete stores.

Do not replace those fields with a counted `(element, TypeId) -> EntityId` compatibility arena.
That would preserve implicit creation, callsite identity, two-frame liveness, cache replay, and
runtime downcasts as a second component lifecycle. U14a/U14b/U16/U21/U22 migrate or delete
consumers; U9b then removes the entire generation atomically.

The former retention parser, generic/universal inventories, policy ledger, and synthetic parser
tests are deleted. `tools/check_u9_retained_state_debt.py` only enforces a shrinking
`LegacyTypedValue` occurrence budget in `runtime.rs` and absence from other `fret-ui` source files;
it recognizes no fields or enclosing owner and proves no Rust semantics or safety. Delete it
atomically when the type and its legacy consumers reach zero.

Authoring evidence is also compiler-owned now. `tools/test_vnext_authoring.py` keeps a compact
rustc compile matrix for independent capability and lifetime categories, while the facade-only
fixture compiles the real stateless, stateful-child, Resource, and owned-work journeys. The former
source-string pseudo-proofs, automated GPUI ceremony parser, examples/IMUI source snapshots, and
unowned one-shot gates are deleted. U24a must obtain cold-author, real native startup/restart, and
GPUI ergonomics evidence from packaged public artifacts and human/external evaluation rather than
another source analyzer. U24b then proves the final post-deletion package graph and freezes the exact
release-root closure before release authority exists.

Registry publication is frozen. The transitional 0.1 package graph has no automated release or
release-PR workflow, and CI receives no registry credential. `release-plz.toml` remains a migration
inventory until U24b validates the final graph and freezes the journey-backed release roots. U17 then
introduces protected release authority, consumes that exact cohort, and adds provenance, registry
ledger, and registry-only consumer proof atomically.

The legacy public and maintainer `new` commands and their embedded 0.1 templates are deleted. U22
must create the scaffold from the final startup-to-root contract and external compile fixture; it
must not restore the deleted template corpus or expose a placeholder command.

Default docs and skills are also closed against the removed scaffold and frozen authoring APIs.
The old app-builder recipes and architecture notes were deleted rather than maintained as a second
doctrine; specialized component-alignment skills may inspect legacy code only to extract behavior
into the U14a/U14b owners.

## Next actions

1. U9a.3 closed on 2026-08-05: each committed generation has a runtime-owned root session,
   required activation has a ledger-owned finite deadline and fail-closed admission, exact Task and
   Subscription generations are retained and cancelled by runtime lifecycle, and the production
   Extension Subscription path has code-free retention plus exact failure attribution. Preserve the
   completed required-missing retry and operational `Migrate` rules: reversible failures return the
   incoming Extension without changing the installed generation; destructive failures return no
   runtime-owned opening values and never downgrade to `Reset`.
2. U9a.4's ordinary focus sub-slice closed on 2026-08-05: the current publication captures only
   code-free coordinates/provenance/kind, prepare validates an exact detached candidate, and a
   candidate-bound move-only patch applies once before head publication. Fixed structural/name/View
   placement identity may restore eligible Pressable/Semantics focus; arbitrary `Hash`, unkeyed
   dynamic descendants, text editing targets, and pointer capture fail closed or reset. The
   2026-08-07 publication-owned Scroll sub-slice now classifies owner/accessory bindings, mounts a
   private state slot for `Scroll(None)`, retains only exact provenance/axis/finite offset, and binds
   the single-use patch to the complete detached product. Exact matches restore into a fresh handle,
   incompatible or ambiguous matches preserve the candidate baseline, later geometry clamps the
   desired offset, and external/shared handles are never written. Reconstruction rebases the same
   Entity into a fresh placement. VirtualList raw offsets remain excluded in favor of U9c's stable
   anchor product. The 2026-08-07 attachment sub-slice now carries exact generational Window and
   optional Workspace scopes, both stable keys, and the Window resolution stamp in a code-free,
   non-serializable coordinate. Every target and preserved Window is revalidated before retirement,
   after cleanup before proof sealing, around candidate construction, before
   admission/publication/source activation, and around the kernel-ready reaper; A -> B -> A ABA
   fails closed. Continue U9a.4 with ordered focus policy producers, caret/selection/IME,
   external/shared Scroll mounted-state isolation, cross-process stable-key attachment
   reconstruction, destructive all-Window retirement, exact Window close/removal, the
   reconstruction barrier, named blockers, and one atomic head publication per Window. Preserve the
   completed reversible all-Window prepare shell, Application/UI lifetime anchor, post-swap proof,
   and validated single-use product index. The
   2026-08-05 runtime slice adds the exact pre-close request/proof typestate and Window-preserving
   current-head retirement for complete synthetic products; its focused proof covers two Windows,
   partial/duplicate/foreign proof rejection, cleanup first-fault arbitration, and platform binding
   preservation. The production retained-field/provenance inventory slice closed on 2026-08-05:
   runtime preparation binds exact Entity, Resource-provider, Handler, and Subscription origins to
   one runtime/Window/publication inventory, and `fret-ui` completes only the exhaustively audited
   sealed product class. The participant now validates every managed Window before mutation,
   destructively retires the exact subset in stable order, continues cleanup after the first fault,
   retains only code-free descriptors across owner close, and binds the exact runtime reconstruction
   request. The runtime already delays close-guard completion and activation through reconstruction
   proof. The 2026-08-05 runtime candidate slice now binds a private admission to the exact live
   transaction/revision/Window/source publication and draft/render attempt, admits only that attempt
   to the post-apply Resource graph, and transfers prepared products into owned inactive candidates.
   Multiple Window candidates coexist after releasing the `Application` borrow while every head is
   absent and every source remains inactive; candidate Drop aborts products before recording generic
   reconstruction failure. The declaration-cleanup slice now gives the draft, render attempts,
   pending Handler/Subscription declarations, and prepared candidate one exact sealed barrier.
   Late fallible declarations register no carrier and return their original values; the infallible
   assertion path cleans all rejected siblings under one owner-reap deferral and one final reaper.
   The 2026-08-06 success-typestate slice now permits one pristine retirement request to issue only
   one all-Window participant. That move-only participant consumes the exact reconstruction request
   into a bound batch, and only the bound batch can seal a production proof; successful seal leaves
   no stale participant failure capability, while the raw request seal is test-only. Bound-batch
   abandonment and an earlier clean candidate wait for every checked-out target, so later precise
   cleanup faults remain first; failed batches cannot accept or seal success. The inactive-sibling
   slice now owns each detached UI build with its runtime candidate, tears UI down before every
   preparation or registration rollback, and handles faults after root-carrier and product-index
   mutation without double unregister. Two explicit owner-reap checkpoints reject the candidate
   before reachability, exact `ExtensionClosing` authority remains guard-bound, and relative depth
   restoration preserves a nested deferral created by user Drop. Clean abort removes UI fields,
   root/Extension carriers, the product index, and runtime products in order; a later candidate's
   precise UI or reaper fault still wins over the generic fallback. Equal-descriptor Subscription
   reuse also retains its otherwise-unused activator through commit, releases the full set no-reap,
   and performs one final reaper before new-source activation; failure reports the committed head as
   restart-required. Stable reconstruction placement rebasing now records code-free source
   occurrence/Entity identity, allocates a fresh candidate placement, rewrites every placement
   provenance segment for a unique same-Entity match, and fails closed across Entity changes without
   publishing a head. The complete inactive candidate-set precommit transition now consumes the
   batch only after both descriptor and paired-candidate counts equal the exact runtime target set;
   partial preparation aborts fail-closed. Exact batch admission now revalidates all candidate/source
   coordinates and reserves every executor permit before any activator runs. One exclusive runtime
   store borrow spans pre-reserved UI-product insertion and all detached head swaps, so the complete
   replacement product/head set becomes visible at one method boundary and disjoint Windows remain
   unchanged. The published typestate now consumes sealed source-bound registration tokens and
   every pre-reserved permit in stable order. Middle failure cancels started sources, removes the
   unstarted tail, releases unused permits before one final reaper, and preserves committed
   visibility. The final reaper is followed by complete member/source revalidation before Activated
   can be produced; source-free batches need no execution ports. The activated typestate still
   exposes no acknowledgement or proof authority and retains the armed exact-source witness. The
   kernel-ready/no-proof slice now preflights the complete runtime/source/barrier and UI-product sets,
   releases every render-attempt pin under one owned deferral and one consuming final reaper, then
   revalidates after user Drop. Reaper panic, retained nested deferral, UI drift, and source-owner
   closure fail closed. The final post-reap checkpoint checks fresh placements, live placement
   owners, and exact owner/dependency Entity leases. Its consuming production acknowledgement now
   transfers exact all-Window identity, affected/preserved pins, sources, and barriers into the
   transaction ledger. A private UI typestate retains the external store borrow through one atomic
   finalization-and-commit call; after final pin release and one reaper, runtime Window, attachment,
   source, placement, owner, and Entity state is checked again before sessions or dispatch reopen.
   Continue with complete interaction patches, renderer submission/presentation, and final epoch
   coordination. Before final U9a acceptance, extend the post-ack negative matrix across every
   managed-Window coordinate drift, direct unsafe finalization-proof misuse, preserved-source
   failure, and commit-time reaper first-fault arbitration. A forgotten runtime holder remains
   bounded-deadline fail-closed rather than type-level impossible.
   Incomplete legacy/static/diagnostics products and every exact intersection must keep the
   conservative restart-only gate until that full barrier closes. The 2026-08-06 active-IME slice
   adds a code-free `Idle | Active` disposition to the interaction snapshot and rejects an active
   preedit on an exact retirement target after structural validation but before target/head/product
   mutation. A preserved non-retiring Window may remain active. After preparation, the
   `ExtensionClosing` gate rejects ordinary Window event dispatch, so safe code cannot change the
   frozen disposition before retirement. Host commit/cancel and coordinated caret/selection/preedit
   transfer remain future work, and a resolved preedit requires a fresh participant.
3. After U9a, land U8a before U14a or U15a: add owner-bound dynamic Entity allocation, typed
   stateful outcomes, fixed-versus-keyed child contracts, explicit conditional composition,
   managed third-party Extension sessions, and one hidden Application lifecycle core. Exact
   Extension attribution is a U9a exit gate: the current branch remains restart-only until U9a
   closes, and U8a cannot treat that conservative path as completed replace/unload authoring.
4. Execute U9c separately: replace retained row/range/key callbacks and post-mount mini-reconcile with
   frame-local placement rendering and code-free `VirtualWindowProduct`; make keep-alive a bounded
   placement/list-binding bucket, then close the 10k identity scan and ready-queue debt. U9b later
   deletes the migration-only retained path after consumer zero.
5. Then land U10a, U12, U13, U11a, U14a, U15a, and U15b. U15a first retargets unmigrated
   consumers to existing legacy owner crates and removes the old generation from packaged `fret`;
   U24a then proves TestApp, a real native startup/restart executable, and a third-party Extension
   from package archives.
6. Only after U24a passes may U25/U10b implement artifact manifests and the mandatory fake-engine
   disposition for the optional in-process profile. In parallel, U19/U14b/U15c close web startup and
   cross-target interaction parity.
   U16/U21/U22 migrate broad consumers only after the native package proof, and U9b then deletes the
   generic APIs, both maps, retained mini-reconcile, ownerless keep-alive roots, `fret-ui-kit`, obsolete
   tests, and the temporary debt checker in one zero-consumer cut.
7. Keep plot, chart, AI, and other deferred ecosystem redesign out of the critical path. Extract
   only behavior evidence required by the active cohort; U23 must delete any deferred package that
   still depends on the retired generation rather than hiding it outside the workspace.

## Working rules

- One public doctrine: the 12 vNext nouns from ADR 0334. No compatibility product is published.
- One owner per hard contract. Update its ADR and concise alignment row with implementation changes.
- One machine source per volatile inventory. Narrative docs link to it instead of copying counts.
- Each migration wave deletes the old path when its consumers reach zero.
- Manifestless workstreams are archival and may be reduced to a self-contained closeout or deleted
  when Git or immutable Wiki memory already preserves the redundant execution history.
