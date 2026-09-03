# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-09-03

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
- [x] **U9a - Close the mandatory retained-code and Window-publication safety floor**
- [x] **U8a - Close public authoring contracts before facade freeze**
- [x] **U9c - Land placement-owned virtual windowing and close retained scan debt**
- [x] **U10a - Establish mode-neutral runtime recovery coordination**
- [x] **U12 - Establish the backend-neutral render contract**
- [ ] **U13 - Establish the native host**
- [ ] **U11a - Establish supervised native restart**
- [ ] **U18 - Close normal FlatCompat by render class**
- [ ] **U19 - Establish the web host and full-reload truth**
- [x] **U14a - Establish the minimum host-neutral primitives and one deep vertical slice**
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
- [ ] **U10b - Add the shared conditional structural-reconstruction coordinator**
- [ ] **U20 - Delete the old host stack and aggregate dependents**
- [ ] **U23 - Delete the old API generation and remaining crates**
- [ ] **U11b - Adapt Subsecond behind the final safety gate**
- [ ] **U24b - Validate the final packaged graph before publication**
- [ ] **U17 - Publish coherent editor-workbench vNext V1 and hand off external validation**

## Current execution

U10a is complete at the mandatory runtime boundary. `fret-runtime` now owns one mode-neutral
recovery coordinator for sticky first-fault admission, live-code safe-point accounting, R34
checkpoint capture, consuming final exit, and bounded native/web handoff. Recovery preserves the
original request reason while naming secondary teardown failures and retained Window/runtime
blockers. The coordinator has no patch, artifact, reconstruction, engine, or Subsecond authority.
The immutable completion mapping is recorded in
`U10A_COMPLETION_AUDIT_2026-08-21.md`; native/web scheduling, first-frame/full-reload journeys,
and the supervised process loop remain U13/U19/U11a work.

U12 is complete at the backend-neutral render boundary. `fret-render` owns the portable frame,
surface-target lease, presentation ticket, target-generation, metrics-revision, release-ack,
resource/service-port, and lease-dominated asynchronous bootstrap contracts;
`fret-render-wgpu` implements them without host imports. Surface-compatible adapter selection,
exact release rejection, stale-coordinate failure, timeout quarantine, target-thread raw-handle
access, wasm compilation, and zero-direct-`fret-render-core` consumer gates are recorded in
`U12_COMPLETION_AUDIT_2026-08-21.md`. The full workspace nextest remains blocked by one
independently reproducible, untouched `fret-chart` slider test; the U12 package/conformance gates
are green. U13 is next for the real native host and first-frame acknowledgement.

The first U13 implementation slices are landed through `4e123f4dde`. `fret-host-winit` owns a
bounded native frame-phase driver, an exact target/lifecycle port, a backend-neutral render driver
that retains one target through asynchronous bootstrap and release acknowledgement, and a
bounded event-loop-owned ingress for origin-bearing platform completions. Reversible
bind/bootstrap rejection returns the exact target; panic or unknown acknowledgement is quarantined
for recovery; rejected completions remain sealed until the host explicitly retries or disposes of
them. The lifecycle owns the runtime origin/admission step while the native port owns the queue;
ports without completion support return the original value. Focused host/runtime tests, render
conformance, strict clippy, layering, topology, and the native-only wasm boundary pass. A new
bidirectional native/runtime Window registry rejects duplicate keys and stale captured generations
before an event reaches lifecycle code; only the registry can advance a replacement generation.
The crate now also owns a real `winit::ApplicationHandler`: OS Windows are created only during
surface-capable turns, events are fenced by registry-issued generations, only redraw events enter
the frame callback, and close retains each Window until lifecycle/renderer release before waiting
for exact destruction. The target handoff is a lexical non-`Send`/non-`Sync` lease rather than a
raw Window handle. Each install attempt now has one event-loop-issued single-use identity;
asynchronous bootstrap retains it while Pending, and the Window opens only after the prepared
driver installs the exact target into the same lifecycle port and returns the matching proof.
Foreign proofs, close-during-install, failed bootstrap, and repeat polling fail closed. This is not
U13 completion. The runtime lifecycle and native port now compose one exact Window through bounded
input/runtime work, isolated invalidation republication, layout/paint, render, presentation,
completion, and safe-point phases. Presentation authority is exact and move-only; drop, deliberate
forget, foreign replay, renderer failure, present panic, and explicit abandon retain recovery or
unknown-release custody instead of manufacturing success. A hidden production composition now owns
that lifecycle, renderer bootstrap, initial typed root, pending exact binding, and frame driver. It
issues the initial open request, polls the same authenticated bootstrap, lexically installs the
prepared target into the lifecycle-owned port, commits the initial publication, drives the exact
admitted redraw, and maps close through renderer release to exact native destruction. The real
`winit::ApplicationHandler` owns this type, while behavior evidence still uses the owner-crate
headless target lease rather than a display-backed Window. The exact live lifecycle target now
accepts only preflighted native size/scale changes, assigns monotonic metrics revisions, updates the
injected renderer, and queues the matching portable event for the next frame; duplicate metrics are
ignored, while invalid geometry and backend rejection enter recovery. Real hidden-window
creation now runs on the process main thread through the same composition: an injected backend
borrows real window/display handles, first and resized frames present, an OS-delivered physical
resize advances renderer metrics, Closing/stale bindings reject later resize requests, and native
destruction occurs only after a deliberately pending renderer release acknowledges. The same
harness now proves release-timeout custody and an injected device-loss rebind: recovery keeps the
OS Window and exact binding retained on timeout, while a `RebindRequired` render result starts an
acknowledged `Rebind` release, recreates the renderer binding for the same logical Window, requests
another redraw, and completes a second present without runtime recovery. A headless lifecycle
regression defers and coalesces a resize until the fresh binding exists. An isolated macOS CI job
owns all three hard display gates. The 2026-09-03 driver and lifecycle slices keep the fresh
binding generation, released-coordinate rejection, reversible bind-rejection custody, and
backend-panic quarantine guarantees. This remains injected-backend evidence; real-wgpu
composition/device recreation, the remaining native event translation and service producers,
dispatcher acknowledgement, dynamic public Windows, and supervised restart remain open.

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

The 2026-08-04 public-author audit found that U8's existing compile fixtures proved name availability
and base lowering, but not a complete editor-author journey. At that checkpoint `UpdateCx` could not
dynamically allocate an Entity, Pressable activation still fixed a unit result, unkeyed runtime
iterators could drift child identity, optional composition was only an accidental
`Option::IntoIterator` path, third-party Extension construction still required maintainer plumbing,
and the runnable vNext fixture manually assembled raw Application, scope, and Window UI authority.
U8a owns those amendments after U9a's safety prerequisites and before U14a or U15a. U5 and U8 remain
complete only for their originally accepted graph-mechanism and lowering scopes.

The first U8a correctness prerequisite is closed without widening the author surface. A stateless
Window listener carries an opaque runtime-created invocation-scope token into its captured-Entity
update, so `UpdateCx` resolves Window and Workspace Resources through the admitted publication
rather than silently falling back to App scope. The token is invocation-lifetime-bound, and a
foreign Application is rejected before the update callback runs. A root-only `RenderOnce` handler
uses an explicit runtime-root origin; a stateless handler nested in a `View` derives its carrier
and invocation origin from the exact enclosing render attempt. Regression tests cover a Window
override, a Workspace fallback, exact View-render-attempt Extension-origin attribution, and
execution-origin propagation into dynamic Entity allocation. The final single-path UI regression
that combines public `ComponentCx::listener` wiring with an Extension-owned View remains paired with
the in-progress Extension authoring slice rather than being inferred from a synthetic invocation.

On 2026-08-09 the first event-time Entity slice landed. `UpdateCx::try_new_entity` is now the only
direct dynamic allocator in the ordinary update capability: target and execution origins resolve
the most restrictive comparable Application/Extension lifetime domain, the new Entity is a sibling
of its creator, and unrelated Extension domains reject with the original value and zero owner/
Entity/carrier residue. Nested updates, Handler ingress, and View-nested stateless Window ingress
preserve the execution origin. Domain close fences surviving strong handles before controlled
carrier teardown, and a later author panic does not roll back an accepted allocation. A real press
activation creates and releases a child Entity, while compiler-backed fixtures reject direct
allocation from ViewCx, ComponentCx, and ActionCx.

On 2026-08-10 Entity-bound Task, TaskLocal, and Subscription work gained the same dual-axis
contract. A sealed target binding retains exact Entity admission and target-close cancellation,
while a distinct executable origin owns code carriers, ingress, callback execution, restart
attribution, and nested allocation. Separate registry indexes cancel and fence the work when either
the target owner or executable owner closes. Extension-to-App callback re-entry therefore remains
in the Extension lifetime domain, unrelated Extension domains reject before runtime publication,
and queued completions or source events cannot cross execution-owner close. Production-path tests
exercise the complete Extension activation, Handler invocation, `UpdateCx` registration, completion
or event ingress, and uninstall sequence rather than injecting an origin through a test-only seam.

On 2026-08-10 the Extension graph also stopped treating contribution keys as ecosystem-global IDs.
`LocalContributionKey` is provider-local on the manifest wire contract, while every graph-global
lookup uses the exact `(ExtensionId, LocalContributionKey)` identity. Resource scope preparation,
activation claims, ExtensionPoint entries, and Subscription diagnostics retain the provider
coordinate. Two Extensions may reuse one local key for independent commands, Resources, runtime
capabilities, and multi-provider point entries; a duplicate within one Extension still fails with
the exact provider and key. The old `ContributionId` name and wire field are removed rather than
kept as an alias or compatibility path.

The second U8a author-contract slice now gives stateful and stateless Pressable activation one fixed
`Result<ActivateOutcome, ActionFailure>` protocol. Exact target/publication admission runs before and
after the callback; stale ingress executes no author code. Context-built and returned command/focus
requests merge after focus targets are resolved against the receiving element, so equivalent
receiving-control and returned focus requests coalesce while distinct targets fail before
acceptance. Pointer and accessibility activation apply accepted focus requests through the same
active focus-layer and trap policy. Author failure preserves ordinary mutation and revision
without emitting either batch.
Public Entity/Resource/Task/Subscription conversion creates owned diagnostics only. The runtime
records the first recovery-grade failure where the actual operation executes,
using a one-shot proof bound to the exact runtime, Window, publication, and handler binding;
author-created or replayed error values cannot manufacture that authority. For ambiguous source
activation errors, the checked operation also observes whether it started runtime recovery rather
than classifying the freely replayable error value. Stateful and stateless callbacks use the same
proof, so swallowing or rewrapping the returned error cannot downgrade recovery, while a later
callback panic still resumes its original payload without replacing the first fault. Drain-time
failure preserves an already consumed command prefix plus the first exact restart reason. Stateless
components receive only captured-Entity update, admitted scoped-Resource read, command, and focus
authority through an opaque runtime-issued invocation context; the sibling integration seam no
longer exposes `&mut Application`. Task/Subscription creation remains available only inside the
owner-bound `UpdateCx`. A deliberately wrong Subscription activation receipt proves that an actual
operation-started restart survives author swallowing. Compiler-backed downstream cases reject raw
Application/scope, direct Task/Subscription creation, allocation, Model, timer, clipboard, URL,
payload, Effect, and dispatcher access, plus Application deref, thread transfer, and
invocation-borrow escape.

The third U8a author-contract slice replaces the temporary child-identity model. `.children(...)`
now accepts only sealed fixed arrays and heterogeneous tuples; `Vec`, mapped iterators, `Option`,
and downstream accumulator implementations cannot enter that structural lane. Dynamic collections
must use `.keyed_children(...)` with a canonical `ElementKey`: exact owned bytes define equality,
the stable fingerprint is diagnostic/lookup data only, and same-batch or cross-publication hash
collisions fail before any child lowering or head mutation. Duplicate diagnostics include the
author callsite, non-value fingerprint, and first/duplicate indexes. Surviving keyed Entities keep
their `GlobalElementId`, `ViewPlacementId`, and eligible focus across head insertion/reorder; removal
retires the exact placement, while later reinsertion receives a fresh placement under the same
logical element coordinate. `optional_child` publishes no phantom placement for `None` and does not
shift later siblings, while sealed `EitherElement` gives Left/Right distinct branch identities and
retires the old branch before the replacement becomes current. There is deliberately no blanket
`Option<T>: IntoElement`. Runtime/UI tests, positive and negative rustc fixtures, and the facade-only
fixture cover these contracts.

The fourth U8a author-contract slice binds every Resource declaration to one exact provider
authority. The ordinary constructors declare a Runtime-root Resource; an Extension declaration
names one stable `ExtensionId`, and every staging, direct provision, restore, migration-route,
migration-codec, capture, decode, and install boundary validates that exact identity before moving
the user value or invoking decode. Rejection returns the original staged value, leaves the live
Resource graph and invalidation state unchanged, and prevents an unrelated Extension from claiming
or shadowing the same Resource ID/schema at another scope. Durable snapshots remain cloneable,
serializable, code-free version-2 envelopes carrying provider metadata; the transaction-bound
migration batch remains a separate move-only authority.

The fifth U8a author-contract slice establishes the first managed Extension definition and root
session path without exposing raw runtime plumbing. `Extension::builder` stages one exact-provider
App Resource plus required root Subscription, Task, and Application-targeted unit Handler
declarations; move-only `DeclaredSlot`
receipts store inert recipes in their originating builder, while only the runtime can construct and
consume exact-generation activation slots after graph commit. The complete activation program
becomes counted only after the opening owner is reserved, runs while ordinary dispatch remains
closed, and either activates every required recipe before reopening or enters runtime-owned
recovery. Runtime-clock deadline classification wins over author errors/panics, cleanup preserves
the first fault, and compound program/source/callback/future teardown isolates every sibling Drop.
The root session retains the live Subscription and Task until natural completion, uninstall, or
shutdown. Task executor admission precedes carrier registration; natural completion releases the
session retention without rewriting the result as cancellation, including when completion wins the
driver-exit race before uninstall observes acknowledgement. Completion-won work still owes exact
acknowledgement by the close deadline; a late acknowledgement preserves `Completed` while producing
quiescence timeout. An executor-side driver exit without runtime cancellation and a future panic
enter structured recovery. During activation, the runtime-clock deadline disposition is selected
before a synchronous Task failure or panic can publish its own reason. A managed Handler commits its
code-free category in the graph fingerprint, registers only for the exact opening generation while
ordinary dispatch is closed, and resolves the current provider-local binding at each invocation.
Ordinary Handler failure remains owned author data; Handler panic records the exact Extension and
local key before resuming. `ExtensionSessionCx` exposes only exact-provider App Resource reads and
updates; the Task factory receives only `TaskCancellation`. The defaults-disabled facade can define
this Extension without manifest, registrar, commit, transaction, ticket, dispatcher, spawner, raw
Source/codec, owner, or epoch access; compiler fixtures reject slot cloning and reuse. The hidden
pre-UI lifecycle bootstrap now preflights the complete ordered builder-artifact set before graph
mutation and submits it through one atomic runtime install transaction. Reversible rejection
returns every exact artifact in input order; committed activation failure retains the complete
graph under recovery and returns no false rollback values. The one-Extension entry point is only a
one-member adapter over that batch. The running lifecycle now owns one exact
managed install/replace/uninstall operation, retains its opaque transaction across `Pending`,
returns the exact replacement artifact only after reversible carrier and opening-owner cleanup is
fully authenticated, surfaces retained-UI departure as `RecoveryRequired` before owner `Closing`,
and consumes the same pending operation during final exit. The focused public
`fret::extension::Controller<'_>` is a bounded borrow of that same lifecycle. Fresh install remains
synchronous; replace/uninstall return a move-only exact `Operation` that exposes neither deadline nor
restart policy, rejects foreign or stale identities without mutating the current operation, and
cannot cancel ledger state when dropped or forgotten. Reversible rejection returns the exact
incoming builder artifact, while retained UI and every uncertain/post-boundary disposition remain
`RecoveryRequired`. Focused builder artifacts explicitly select `Reject`, destructive `Reset`, or
typed App Resource `Migrate`, with `Reject` as the default. A move-only migration recipe declares
exact source schemas plus encoder/decoder code; focused staging rejection returns both the original
value and recipe for exact retry. Runtime-owned fail-closed custody
also prevents an unexpected install/replace preflight panic or uncertain cleanup from exposing or
dropping uncounted author values after transfer. Authenticated deadline/shutdown teardown removes
every carrier before destroying the settled code-free Extension shells. The exact child-session
kernel and per-scope factory substrate are landed. Code-free `EachWorkspace` and `EachWindow`
selectors participate in the committed graph fingerprint, while each callback moves once into a
counted root-owned `FnMut` registry. Initial activation enumerates every current matching Open scope
in factory-local-key then stable `ScopeKey` order, keeps the root pending until the entire cohort is
active, and treats an empty current cohort as complete. A current-scope author failure remains the
exact returned error while runtime recovery owns the committed disposition; FinalExit retires the
partial child cohort and the persistent factory carrier. Future matching scopes remain `Opening`
while the complete active factory cohort is prepared and invoked; only an all-success cohort
publishes the scope and activates every exact child session. Clean author rejection aborts the
unpublished scope and allows the stable key to be reused, while panic or uncertain cleanup enters
recovery without publishing the scope. Ordinary and UI-managed scope close retain one
runtime-owned move-only child-close cohort across `Pending`, exclude competing Extension
transactions, and consume each exact generation only after owner retirement; Window detach closes
only the Workspace child and preserves the Window child.

The focused facade now exposes the first typed per-scope product through
`ExtensionBuilder::{each_workspace_resource, each_window_resource}`, move-only
`ScopeResourceSlot<T>`, and `scoped_resource::provide`. The committed descriptor remains code-free;
the callback and captured value stay in the counted factory carrier. Current and future instances
install the Resource under the exact child origin, and future instances remain unannounced until
the scope publication commits. Announcement then emits the Resource change and invalidates exact
missing/observed dependencies. A provider-defined synchronous `ResourceMutation<T>` now preserves
the caller's execution origin independently of the provider child, resolves the current exact
child generation at the call boundary, and rejects unrelated or sibling Extension code before its
closure/drop glue can enter the provider carrier. Successful replacement publishes one revision
and one coalesced invalidation; provider rejection restores the original value and revision, while
panic enters the exact provider recovery path. Transaction preflight compares ordinary and scoped
declarations even when no matching scope exists, and replacement requires one stable
descriptor/type/selector/target contract before destructive close. Replacement, uninstall, scope
close, and FinalExit retire the exact child values and factory carriers. Async/multi-resource
operations, arbitrary typed payloads/results, and per-scope migration remain intentionally out of
this narrow slice.

The next focused per-scope slice exposes exact child Tasks through
`ExtensionBuilder::{each_workspace_task, each_window_task}`, move-only `ScopeTaskSlot`, and
`scoped_task::run`. The recipe receives only `TaskCancellation`; it cannot name the child scope,
Application, Task ticket, executor permit, dispatcher, or owner identity. Executor admission is
reserved before code-bearing Task registration, retention binds to the exact child generation,
and the complete current or future factory cohort is staged before any driver is submitted. Future
scope publication and atomic child activation both finish before submission. A later factory's
clean author rejection intentionally cancels and synchronously acknowledges every already-staged
unsubmitted Task, reaps its exact record and child retention, then rolls back the unpublished scope
with zero Task/carrier/child residue and stable-key retry preserved. Natural completion, one-scope
close, replacement, uninstall, and FinalExit retain their exact acknowledgement requirements;
driver loss or panic identifies the child owner rather than the Extension root.

The next focused per-scope slice now exposes exact child Subscriptions through
`ExtensionBuilder::{each_workspace_subscription, each_window_subscription}`, move-only
`ScopeSubscriptionSlot`, and `scoped_subscription::listen`. The recipe constructs one source and
event-only callback per exact scope without naming the scope, source/driver permits, dispatcher,
Application, or owner identity. The complete current or future cohort registers every source,
route, callback, and child retention before any source activates; each source activator remains a
counted child carrier until activation. A later clean factory rejection aborts all earlier prepared
sources and registrations before the unpublished scope rolls back, preserving exact stable-key
retry with no source, Subscription, carrier, or child residue. Activation error and callback panic
identify the exact child owner and scope. Closing one scope leaves sibling/root sources live, while
replacement, uninstall, and FinalExit wait for every exact unregister acknowledgement.

Focused dependency authoring now exposes required and optional graph edges through the inert
builder, including `Any`, `Exact`, `AtLeast`, and caret-compatible version requirements. Each
declaration validates nil, self, and duplicate targets against a candidate manifest before
mutation; failure preserves the builder and previously declared slots. Canonical dependency order
and target/mode/requirement all feed the existing graph fingerprint and atomic transaction
validation, while raw manifests and dependency descriptors remain outside the facade.

This closes U8a's accepted third-party author path. Per-scope Resource migration and any narrower
scoped context remain conditional on a concrete product; native/web startup adapters remain owned
by U15b/U15c. Lifecycle-owned controller acquisition, the first public TestApp path, and the narrow
synchronous provider-defined scoped Resource mutation slice are landed.

View and View-nested Component authoring now observe typed ExtensionPoints through the exact
placement scope. Resolution is Window -> attached Workspace -> App; known-empty visibility is a
dependency, graph or attachment changes invalidate only current heads whose exact ordered stamp
changed, and initial multi-Window publication revalidates every stamp before reserving heads. The
ordinary facade exposes only shared closure-scoped values, while the runtime retains exact provider
leases through synchronous lowering and isolates decoded-value destructor panic under supervised
recovery. The lower-level owner-crate retained-entry decoder now delegates to the same hardened
boundary: exact pre/post validation surrounds one provider execution lease, malformed payload is an
ordinary typed error, deserializer panic names and poisons the exact provider/local key before the
original payload resumes, and wrapper/value Drop panic is isolated before lease release. Root
stateless components cannot manufacture placement observation identity.

The first U8a lifecycle-substrate correction makes first-publication UI management provisional.
Every ordinary candidate created before the first committed head participates in the same
enrollment. A move-only lexical frame starts before fallible root intake, then binds to one
runtime-issued publication attempt. The frame, cleanup barrier, and prepared candidate retain that
exact lease, so candidate destruction, same-Window interleaving, or a stale attempt cannot release a
later enrollment. The last exact lease removes an uncommitted enrollment only after clean frame
settlement. One successful head establishes the enrollment permanently. An unrelated Extension
close does not block clean rollback, and a later headless reconstruction gap cannot make an
established Window provisional again. Author panic, cleanup, accounting, owner-reaper failure,
release-time borrow contention, or an unresolved lease retains the exact managed enrollment for
recovery shutdown instead of claiming rollback. `WindowUiRuntime` close and shutdown status now
report whether the Application requires recovery after teardown, including a sticky reason that may
predate the operation. Ordinary sibling cleanup no longer has a public raw path that can bypass the
exact frame; reconstruction uses a separately named, admission-checked seam. Release-time gate,
pending-reason, reservation, and publication-store contention records a code-free recovery latch
before the attempt can be released. This lower-level correction does not by itself close the full
Window transaction or public lifecycle.

The second U8a lifecycle slice introduces the single runtime-owned lifecycle core instead of
wrapping the old public startup sequence. `ApplicationLifecycle` holds the private `Application`,
singleton UI authority, exact logical/platform Window identity, host target, and initial root
Entity. A single-Window intake now prepares the target, creates and binds the Window scope,
allocates the root, delegates detached publication, and reverses every clean pre-commit step before
returning the original root value. Reclaim requires exclusive strong and weak root authority, no
live placement, an immediately quiescent owner subtree, exact carrier removal, and zero owner
census. It removes the live Entity entry before owner fencing; any later uncertainty returns the
value with a recovery disposition instead of reconstructing an ordinary Entity or claiming no
residue. Commit requires a sealed runtime-issued initial-root placement proof plus a linear receipt
for the exact first publication and root Entity, then revalidates the current head and exclusive root
custody after the port returns. Ordinary and sibling placements cannot authenticate that transition.
Allocation admission, lifetime-domain resolution, Entity/owner/census preborrows, and reclaim
preflight keep the author value or exact owned Entity behind fail-closed transfer guards across the
tested borrow/panic boundaries. Recovery records publication
state as exact present, exact absent, or unknown; callback/receipt uncertainty is never reported as
an authenticated empty head. Close keeps one runtime-defined code-free move-only retirement token
and fixed code-free failure data under the same Window record
while `Pending`, accepts `Retired` only after exact scope/head/management/binding validation, and
then releases the root handle. The host target is released only after the root owner and census are
terminal. A root destructor or owner-retirement failure retains the target and reports recovery
without claiming `Closed`. A retryable target error retains the already-retired target and the first
close fault; a release panic has unknown external disposition and is neither retried nor
automatically dropped. A no-unwind cleanup request cannot replace an active structured unwind fault,
including while the reservation ledger is temporarily borrowed.

The third U8a lifecycle slice adds a consuming, non-relaunching final-exit typestate over that same
owner. A non-borrowable latch closes new user and Extension admission immediately, including while
the runtime gate is contended, and an in-progress Extension close hands the gate directly to
`FinalExit` without reopening dispatch. Final exit freezes a deterministic order across already
retired Windows, exact pending retirement tokens, fresh Windows, and quarantined targets. It drives
bounded runtime work, exposes the next quiescence deadline and explicit repoll demand, resumes the
same pending token, retries only an exactly retired target with a reversible release error, and
forgets an outcome-unknown target only after exact retired-state validation. First-fault reporting
is independent from progress classification: a later structural owner/retirement blocker cannot be
hidden by an earlier recovery reason or retried forever. One blocked Window does not prevent later
Windows from reaching terminal teardown, but any unauthenticated Window state retains the whole
port/authority/Application bundle at the process boundary. Only an empty Window/quarantine state
drops the port, UI authority, and Application in that order, isolating destructor panics into one
structured `ExitedWithFailure` result. Before authority release, final exit proves the Window
product/publication/placement/head stores, both platform-binding indexes, every Window source and
reverse/ready/reuse-activator index, and pending UI shutdown empty while the local authority and
runtime attachment bit agree. It then releases the authority and repeats that proof with the bit
detached. Whole-graph Extension shutdown validates graph, topology, owner, session, reverse, and
capability indexes before mutation, captures every departing owner subtree, and waits for Task,
Subscription, and managed unregister acknowledgement. Delayed acknowledgement remains `Pending`;
timeout, driver failure, orphan ledger/owner state, Window source residue, or authority mismatch
retains the connected lifecycle at the process boundary. Activation panic after submitting a
driver likewise cannot report exit until that exact driver acknowledges. A final runtime snapshot
requires every departing owner stale and all carrier census, Task, Subscription, Window source,
pending owner-reap, and transaction state empty. Dropping an unresolved ordinary lifecycle or
final-exit typestate still requests recovery and forgets the connected state rather than violating
release order.

The atomic multi-Window startup transaction now consumes this owner, and one sealed recursive
static family drives an arbitrary finite set of concrete root types through that same transaction.
The public heterogeneous application specification and its flat one-through-eight Window spelling
now feed the first public `fret::testing::TestApp` adapter. That adapter owns only a deterministic
cooperative executor and fail-safe target/UI port over the shared lifecycle: it publishes and
closes multiple Windows, preserves complete public Window values on reversible rejection, exposes
the same borrowed Extension controller, runs managed Task/Subscription work, and reaches consuming
final exit. Lifecycle-owned input now validates the exact current target/publication, performs
layout before Pointer Down, and routes one real press through the shared UI store. That press can
create, reorder, and release exact child Entities; a separate exact EachWindow Extension Resource
slice proves both render-time and handler-time observation. The application `Spec` and each initial
Window may also carry Runtime-owned typed Resources through move-only public values. App Resources
are preflighted and installed unannounced before the ordered Extension batch; a clean Extension
rejection reclaims their exact slots and carriers before returning the complete `Spec`, while a
committed or uncertain graph boundary retains the Resource state under recovery. Window Resources
install at the exact Window generation before root allocation, commit only after publication
acceptance, and reclaim slots, carriers, and values in reverse order before returning a cleanly
rejected Window for exact retry. Resource-store or carrier-ledger contention returns only values
authenticated as caller-owned and otherwise retains recovery custody. A real press mutates only the
addressed Window Resource and republishes only that Window; another mutates one shared App Resource
and republishes every observing Window. One accepted typed activation outcome
mutates View state, emits one exact `CommandId`, and focuses the receiving control; TestApp observes
that focus only through its stable `test_id`, not a raw element identity. A conflicting command pair
returns ordinary `Rejected` after preserving the state mutation while committing neither command
nor focus, and a handler panic remains a distinct structured recovery result. Window close also
hands an exact retained UI product back to the same pending child-session close claim after head
retirement, so UI retention no longer self-blocks the child owner. Accepted Entity and Resource
invalidations now drain through one deterministic lifecycle frame boundary. A counted typed-root
route re-enters the exact root Entity origin, rebuilds each affected Window once, and remains
separate from the code-free retained product. Reversible authoring rejection restores the exact
invalidation for retry; a failing rebuild that already changed its head or panicked becomes
recovery-required. The dynamic child proof now observes visible `test_id` order across create,
insert, reorder, and delete, while a second regression proves the same rejected frame succeeds on
retry. This is still not U15a completion. The standalone public corpus and its Dialog coverage,
defaults/diagnostics, vNext-only facade deletion, native/web adapters, renderer release
acknowledgement, and target scheduler integration remain open. On 2026-08-17 the default
`desktop + app` profile stopped inheriting `fret-ui/diagnostics` through
`fret-bootstrap/ui-app-driver`. On 2026-08-18 the retained-product audit stopped treating feature
presence as provenance: a tree that retained no debug telemetry is complete in both explicit
diagnostics-off and diagnostics-on profiles, while actually enabling pointer-bearing debug recording
keeps that exact product sticky `TreeField`-incomplete. CI now runs both profiles independently.
This closes feature-unification lifecycle drift, not the remaining owned/interned diagnostics
representation, extraction, or final-defaults work.

On 2026-08-17 a focused U8a lifecycle/facade slice closed Extension-owned startup Window roots
without adding a broad public controller. `Extension::startup_window_owner` issues a code-free token
with no public constructor, and `StartupCx::extension_window` binds that token to one typed Window.
Before any target, scope, Resource, or Entity mutation, the lifecycle resolves the declaration to
the exact active Extension root session and allocates the root Entity in that lifetime domain. A
missing Extension returns the complete Window value with no host side effect; an installed
Extension-owned Window contributes exact product attribution, so ordinary in-process uninstall or
replacement remains fail-forward as `RecoveryRequired` while the product is retained. Runtime-owned
Window Resources keep Runtime authority. Production Window reconstruction and native/web startup
adapters remain separate open work.

On 2026-08-17 U14a's implementation scenarios closed from the minimum structural vocabulary through
one complete Dialog vertical slice. `fret-ui-primitives` owns Container, Flex, Grid, Text, Scroll,
Pressable, and neutral Dialog composition; `fret-ui-headless` owns the pure controlled Dialog state
machine; `fret-ui` owns publication-local overlay roots, typed Escape/outside-dismiss HandlerIds,
modal barriers, and focus handoff; and `fret-ui-shadcn::vnext` owns the first visual recipe. Nested
Dialog evidence proves topmost-only Escape and outside press, pointer/keyboard/focus/accessibility
inertness, one modal trap stack, trigger restore plus disabled-trigger fallback, stable selectors and
semantics, exact handler-census retirement, and stale-handler rejection after republication. On
2026-08-18 the dismiss path was brought under the same accepted-request boundary as Pressable:
command availability, protocol/sink support, and exact focus membership all preflight before the
frozen command-then-focus drain. Unsupported focus and disabled commands now return ordinary
zero-request failures; the existing injected drain fault still preserves only the accepted command
prefix and exact first restart reason. The new modules add no `fret-ui-kit`, host, erased-child, raw
`ElementContext`, or recipe-token dependency. The U8a completion audit now satisfies U14a's declared
dependency. No Dialog implementation or behavior scenario remains open in this unit, so U14a is
complete.

The fourth U8a lifecycle slice establishes the runtime-only atomic initial-Window head foundation
without looping the already-committing single-Window lifecycle API or borrowing Extension
reconstruction authority. An owned homogeneous-root candidate releases the single-Window
`Application` borrow but has no independent publish operation. The complete batch validates exact
runtime, unique Window/publication membership, designated initial-root placement, exclusive root
lease, prepared state, empty heads, absence of unadmitted sources, and the complete code-free
Entity/Resource/scope freshness inventory before reserving one allocation-free fresh-head commit.
The commit pins the exact UI authority and holds the publication store plus an owner-reap deferral
through one synchronous `publish_and_accept` transition. Runtime admission and full freshness are
rechecked immediately before visibility; no owner reaper or user destructor can run between the
first and last head; the final reaper runs only after every head is visible. Clean pre-commit abort
returns every root Entity in input order and publishes no head. Stale, escaped, source-bearing, or
closed-admission members reject the entire batch without a visible prefix. Dropping an unpublished
or reserved batch forgets author values and requests recovery. After the visibility boundary, any
cleanup, reaper, admission, or final-authentication failure preserves every head and returns
`RecoveryRequired`; there is no intermediate receipt window. This lower-level foundation
intentionally stops before sibling UI product storage, source admission/activation,
target/scope rollback, heterogeneous author specs, and the `ApplicationLifecycle` adapter.

The fifth U8a lifecycle slice consumes that foundation without acquiring a second UI authority.
`ApplicationLifecycle` stages every target, scope, platform binding, and homogeneous root before a
borrowed-authority `LifecycleWindowUiStore` builds every detached sibling. Runtime source admission
then validates the complete ordered source set, obtains every execution port, and reserves every
permit before the allocation-free zero-or-all head commit. The lifecycle installs every Window
record before minting exact source membership and activating in stable Window/source order. Clean
pre-commit rejection destroys each unpublished UI sibling through its exact cleanup proof, returns
all roots in input order, and reverses bindings, scopes, and targets. Post-commit activation or
cleanup failure preserves every head, product, target, and lifecycle record under
`RecoveryRequired`. Pending close retains the exact product set and target until a managed source
driver acknowledges unregister; only then are UI products retired before root and target release.

The sixth U8a lifecycle slice proves that heterogeneous roots do not require another runtime or a
universal root Entity. A sealed recursive static family allocates every value as its real typed
Entity, and `fret-ui` completes each typed initial-root lowering before flattening only the Entity
handle family into the existing root-neutral batch kernel. A three-View proof shares one lifecycle
authorization, one source admission set, and one zero-or-all head commit. Clean failure while
lowering the third root destroys every earlier unpublished sibling and returns all exact typed
values in input order; wrong Window/root coordinates reject before lowering; post-commit UI-store
loss retains every lifecycle record and the exact failing publication; and an error-mapper panic
records recovery before any author destructor can run. The former fixed-pair runtime/UI state
machine was deleted. This proof intentionally stopped before the public application specification,
Extension-owned startup roots, or the Test/native/web adapter surface.

The seventh U8a facade slice freezes `fret::application::new`, move-only `Spec`, bounded
`StartupCx`, stable author `WindowKey`, and one unowned typed `Window<V>`. The root factory returns
one Window or a flat heterogeneous tuple of two through eight; empty, dynamic `Vec`, nine-member,
prebuilt-Entity, and direct-context-construction forms fail downstream compilation. A private
adapter maps that conventional tuple into the existing recursive runtime/UI static family without
`dyn View`, `AnyElement`, a universal root Entity, or a second lifecycle. Owner-crate evidence
installs the ordered startup Extension batch before calling the factory exactly once, atomically
publishes two distinct root types through one authority, uses the same lifecycle controller, and
reaches final exit. This is the public specification plus shared-kernel proof, not yet a public
Test/native/web runner or controller-acquisition path.

The 2026-08-08 dependency audit narrows U9a to the mandatory retained-code and ordinary
Window-publication safety floor. Complete all-Window reconstruction, cross-epoch interaction
transfer, renderer/surface presentation, and final epoch advancement are conditional U10b work and
no longer block U8a, U12, U13, or first-Window product evidence. Existing reconstruction code remains
tested production-shaped conditional substrate behind the explicit unsupported unsafe regression
seam. U9a now has an explicit ordinary-V1 disposition branch and a behavior gate proving that safe
replace/uninstall/cascade cannot enter the all-Window path: a
retained-UI Extension departure returns runtime
`RestartRequired` before `Closing`, while fresh, UI-free, and complete disjoint transactions retain their in-process
paths.

U9a has sealed concrete stores for framework kernel state, and the retained virtual-list host no
longer uses generic `Any` or `TypeId` dispatch. Legacy `ElementContext` provider values have also
left retained element state: they now exist only for the lexical callback extent as counted
`FrameLocal` carriers, unregister after successful destruction, and leave a poisoned census
blocker plus a runtime recovery request if destruction panics. Framework erasure in that active
frame is permitted by ADR 0336; it is not another retained state store. One
`FrameCodeCarrier<T>` owns the provider value and lease, so sibling UI code cannot substitute a
payload or finish through an unrelated `Application`. It intentionally avoids strongly retaining
the full runtime, which would permit retained cycles and relocate shutdown into carrier drop.
Live-runtime destructor, unregister, and owner-reaper failures are isolated and preserve first-fault
runtime recovery arbitration; terminal completion after runtime teardown stays bound to the original ledger.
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
commit transfers the same carrier into `ResourceStore`, and accounting uncertainty requests runtime recovery.
Compound Entity, Resource, Task, and Entity-Task callbacks hold a
runtime-wide reaper deferral through callback cleanup, explicitly no-reap unregister the outer
`ActiveExecution`, and run one final reaper only after every required cleanup releases. Callback
panic remains primary over cleanup, accounting, and unrelated owner-reaper failures; incomplete Task
records stay fenced for a mode-neutral recovery request.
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
fault over the generic fallback. This machinery is now conditional U10b substrate; the V1 ordinary
path must not enter it for an exact retained-UI intersection.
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
source/barrier cleanup remains armed until commit. Generic-state deletion belongs to U9b; complete
ordinary interaction policy belongs to U14b and U9c; renderer/surface presentation and final epoch
coordination belong to U10b and the target hosts. Those gaps no longer block U9a. The
mandatory-floor exit audit and final evidence gates now pass,
including the recursive retained-product owner inventory, exact current-head phase matrix,
ordinary-publication recovery behavior, and retained-UI recovery-before-`Closing` reachability
gate. U9a is complete without enabling the conditional all-Window path.
Pending Handler and Subscription values already move atomically with their original carrier leases. They now also share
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
U8a now also has the exact child-session kernel and the per-scope factory substrate. Every
child identity is the exact `(ExtensionId, LocalContributionKey, ScopeId)` tuple; only the runtime
can create its direct Extension-root descendant owner after validating the live scope kind and
generation. A code-free `EachWorkspace | EachWindow` descriptor is committed with the provider-local
capability and changes the graph fingerprint, while callback code does not. Activation consumes the
move-only recipe once into a counted root-owned `FnMut` registry, declares the complete current Open
scope cohort in factory-local-key then stable `ScopeKey` order, and keeps the root pending until all
children are active; zero matching scopes is a valid completed cohort. Current-scope author failure
keeps the committed graph under recovery, returns the exact local key, scope, and author failure,
and leaves FinalExit to retire the partial cohort. Extension departure claims children in the same
deterministic order, retires each owner subtree before consuming its move-only close claim, removes
every reverse index before graph commit, and removes the persistent factory carrier. FinalExit may
recover only the exact previously claimed Closing generation, and lifecycle terminal proof counts
both child-session maps and the factory registry. Focused public Resource, Task, and Subscription
declarations now spell the two selectors without exposing them directly: typed recipes create exact
child-owned values, Tasks, or Subscriptions while raw scope, factory, Task ticket, source permits,
dispatcher, executor, and owner authority remain hidden. Any narrowly justified scoped context and
per-scope Resource migration remain conditional product-driven follow-ons. Focused required/optional dependency declarations now
reuse the existing future-graph topology, version, cycle, and teardown validation without exposing
the raw manifest or querying the live graph during builder construction. Future matching scopes
now stay `Opening` until the full graph-ordered factory cohort succeeds; clean author rejection
aborts the unpublished scope and permits exact stable-key reuse, while panic or uncertain cleanup
enters recovery. Ordinary and UI-managed scope close share one Application-owned move-only claim
cohort across `Pending`, reject competing Extension graph transactions, and prove exact-generation
retirement plus ABA-safe key reuse. The first Workspace close policy is encoded in the Closing
generation; an opposite-policy retry is a structured, non-mutating mismatch, while the original
policy remains resumable. `DetachWindows` retires only the Workspace child and preserves the
attached Window child. Every attached Window resolution-stamp transition is prepared before the
first child-close claim, so overflow rejects without changing attachment, child admission, queued
Subscription ingress, or restart state. Controller acquisition still
belongs to the final heterogeneous application/root specification and Test/native/web adapters
rather than a temporary public constructor.

Stateful and stateless authoring now share publication-owned handler reachability. Runtime
membership is a sealed `WindowRoot | Placement` enum; root-only handlers use explicit runtime-root
origin, while handlers nested in a View retain the enclosing Entity execution origin. Membership
and code origin are separate coordinates. Handlers install inactive, become reachable only with
the current Window head, and retire through the same census and panic-isolated cleanup as Entity
listeners. Typed Pressable activation exercises this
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

The 2026-08-17 U8a completion audit maps all ten plan scenarios to current production paths,
owner-crate tests, and compiler-backed downstream fixtures. The current checkpoint passes all
1,048 runtime tests, all 1,586 UI tests, all 86 defaults-disabled facade tests, both authoring
fixtures, strict runtime/UI/facade lint, and every workstream boundary gate. Per-scope Resource
migration remains conditional on a concrete product, and any additional scoped context requires a
new narrow product-driven slice; neither is an unbounded U8a acceptance item. U8a and its dependent
U14a unit are therefore complete. The standalone public corpus, final facade/defaults/diagnostics
freeze, native/web composition, packaged cold-author evidence, and legacy deletion remain owned by
their named downstream units.

## Next actions

1. U9a.3 closed on 2026-08-05: each committed generation has a runtime-owned root session,
   required activation has a ledger-owned finite deadline and fail-closed admission, exact Task and
   Subscription generations are retained and cancelled by runtime lifecycle, and the production
   Extension Subscription path has code-free retention plus exact failure attribution. Preserve the
   completed required-missing retry and operational `Migrate` rules: reversible failures return the
   incoming Extension without changing the installed generation; destructive failures return no
   runtime-owned opening values and never downgrade to `Reset`.
2. U9a closed on 2026-08-08. The goal-backward exit audit and final gates cover code-free retention,
   transferable declaration carriers, exact current-head/scope authority, ordinary detached prepare
   plus atomic head swap, fail-forward retirement, required-missing retry, Application/UI accounting
   lifetime, complete/incomplete attribution, and explicit legacy blockers. Production reachability
   tests prove that Extension replace, uninstall, and dependent cascade return runtime
   `RestartRequired` before any departing owner enters `Closing`, while fresh, UI-free, and complete
   disjoint transactions keep their in-process paths. The all-Window
   retirement/reconstruction/finalization code remains conditional U10b substrate behind an explicit
   unsafe runtime-bound owner-crate test seam; do not continue
   focus/caret/IME/shared-Scroll/VirtualList, presentation, or final-epoch work under U9a.
3. U8a closed on 2026-08-17. The completion audit covers all ten scenarios: owner-bound Entity
   allocation, dual-axis async origin, typed activation, fixed/keyed/conditional identity, exact
   Resource and provider-local Extension authority, root and child sessions, current/future
   `EachWorkspace | EachWindow` products, the single hidden lifecycle, the heterogeneous public
   specification, the focused controller, and the first TestApp editor mechanism. Preserve the
   two-mode Extension outcome: UI-free and complete disjoint transactions may finish in-process,
   while retained-UI intersections surface `RecoveryRequired` until conditional U10b enablement.
   Per-scope Resource migration is added only for a concrete product, and additional scoped context
   must remain narrow and product-driven. The real scheduler, renderer, native, and web adapters
   must reuse this lifecycle rather than build a second one.
4. Execute U9c separately: replace retained row/range/key callbacks and post-mount mini-reconcile with
   frame-local placement rendering and code-free `VirtualWindowProduct`; make keep-alive a bounded
   placement/list-binding bucket, then close the 10k identity scan and ready-queue debt. U9b later
   deletes the migration-only retained path after consumer zero.
   The first production slice landed on 2026-08-17: `ViewCx::virtual_list` preflights the complete
   key/specification set before any row callback, lowers a deterministic bounded initial window
   through the exact active View placement, and commits only code-free active membership plus the
   publication/placement/list binding. Focused tests prove independent products for the same Entity
   in two placements, exact one-placement removal, and old-head preservation on row panic. The
   second slice binds prepaint to that exact current product, queues only its placement when the
   requested window shifts, rejects a stale publication binding, and prevents the bound vNext path
   from falling through to retained mini-reconcile or nearest-cache-root invalidation. The current
   lifecycle still republishes at Window granularity after consuming the exact placement request.
   The third slice records exact build-time membership for ordinary `ViewCache` roots, re-resolves
   every member through the seeded live-element index, validates the complete set before replaying
   any cached product, and restores observation/layout/environment/action/retention/nested-cache/
   scroll state without traversing the retained subtree. Missing or stale membership rebuilds the
   exact cache root without a scan fallback or partial-prefix replay. Ordinary nested, layout-query,
   and VirtualList cache-hit regressions keep the retained-membership scan counters at zero, while
   explicit `view_cache_keep_alive` alone may prune stale recorded members and the migration-only
   retained walks now increment those counters explicitly. The fourth slice moves the rendered
   range, axis/measure/key-cache and extent policy, plus exact shared active-row membership into the
   immutable `VirtualWindowProduct`. Published prepaint resolves that product by exact
   element/count/revision, ignores stale retained kernel range state, computes requested coverage
   from committed membership, and fails closed rather than falling back when the product is absent
   or stale. A warmed 10k-key regression records one product hit, zero misses, bounded membership
   probes, zero retained-subtree scan roots/nodes, and only three active row renders. The fifth
   slice captures the code-free render seed from the exact current product before an ordinary
   Window draft begins. The next normal View render consumes the latest
   prepaint-requested range only when element, placement, item revision/count, keep-alive, and
   geometry policy still match. Revision drift and replacement placement reject the seed before row
   construction; seeded row panic preserves the old head. The sixth slice transfers the exact
   measured extent index and revision with shared copy-on-write custody. The seventh slice now
   rebuilds an exact code-free key-to-index map, remaps a surviving requested Window through stable
   keys after insert/remove/reorder, preserves keyed measurements, and includes normalized explicit
   pins in the active membership. If no old Window member survives, the candidate uses a fresh
   bounded Window rather than inventing continuity at index zero. A warmed 10k mutation regression
   proves bounded row construction, exact index lookup, pin membership, measurement continuity,
   zero retained-subtree scans, and no parent-pointer repair. This closes the keyed mutation portion
   of the matrix through Window-level republication, not final isolated placement rerender.
   The eighth slice introduced a typed VirtualList command envelope. The thirteenth slice closes its
   receiver lifetime: each explicit request mints a fresh `(handle namespace, sequence)` identity
   independent of base telemetry; a placement registers the current identity as its publication
   watermark only after all author code for the frame settles; and exact watermark/last-consumed
   state survives ordinary republication independently of extent/spec compatibility. Prepublication
   commands do not reach a new placement, a replacement handle starts a fresh namespace, a later
   placement cannot replay an older command, and one shared command reaches every placement that
   was already registered when it was issued.
   The ninth slice builds a code-free exact element-membership index per ordinary View placement
   during lowering and requires it at both current-product lookup and cross-publication seed
   capture. A malformed sibling-placement binding is rejected as one indexed miss while the valid
   sibling remains usable, with no retained topology scan. This is prerequisite evidence for final
   placement-local rerender, not detached subtree transfer.
   The tenth slice lands the first real detached-row custody. An allocation-complete precommit plan
   selects exact compatible rows, then the committed replacement moves only sealed resource-free
   Spacer leaves out of the retired active/archive membership. The ordered archive keeps the
   deterministic newest suffix within budget; budget eviction and host removal destroy rows exactly
   once, while a failed candidate leaves the old archive untouched. Resource-bearing, interactive,
   and multi-node rows remain active-only because they still need an exact `UiServices` release
   receipt.
   The eleventh slice completes the first sealed detached-to-active reuse path for exact one-node
   Spacer rows. Normal row code still constructs the current candidate; precommit requires exact
   membership, full key/spec equality, code-free leaf shape, and identical Spacer props. After the
   head swap, a move-only transfer preserves only the archived kernel and measurement caches while
   the candidate's topology, frame props, invalidation, and element identity stay authoritative.
   Prop drift rebuilds and releases the old row once; row-code panic preserves the old archive.
   The twelfth slice generalizes the same move-only custody to complete sealed resource-free
   Stack/Spacer subtrees. Precommit validates every child edge, node kernel, frame record, element
   identity, prop, and overlapping claim before the head swap; postcommit transfers only each old
   kernel and measurement cache into the current topology. Descendant prop drift rejects the whole
   subtree, candidate panic preserves the old archive, and budget eviction or host removal still
   destroys each row once. The shared Window publication kernel now also completes every fallible
   placement/subscription/handler preflight before omitted candidate cleanup, so a late prepare
   rejection leaves exact placement owners available to ordinary abort instead of stranding an
   anonymous owner. Typed command closure, broader/resource-bearing row kinds, final
   placement-local rerender, and physical deletion of the migration-only retained callback and
   mini-reconcile path remain. The kernel ready-source queue already has independent zero-idle-scan
   and exactly-once transition evidence, but these substrates alone do not close the unit.
   The next handoff slice now carries a runtime-issued exact invalidation batch from the lifecycle
   frame coordinator into the UI port. The batch retains one current publication and its unique live
   placement IDs; detached/stale coordinates are filtered before the port call, and runtime plus UI
   membership is checked before the counted root authoring route is taken. At that checkpoint the
   adapter still performed a Window-level rebuild after this validation, so the slice was an exact
   boundary for the future detached placement patch, not evidence that placement-local rerender was
   complete.
   The following runtime slice adds a sealed placement plan for that handoff: invalidated,
   preserved, and retired members are validated before prepare, eligible siblings carry their exact
   attempt/dependency proofs and physical Handler/source identities into the detached candidate, and
   publication-local handler membership is rebound only after validation. Candidate abort leaves the
   old head authoritative; one committed head swap makes the new membership reachable. At that
   checkpoint the UI adapter still rebuilt the Window shell, so placement-local authoring and
   resource-bearing detached reuse remained open.
   The subsequent authoring-custody slice now gives every ordinary View placement one counted typed
   route outside the code-free publication product. It binds the exact Window, candidate publication,
   placement, Entity, and Entity lifetime-domain origin, requires a fresh admitted render attempt for
   invocation, and does not keep the Entity alive. Initial batches, ordinary replacement, Extension
   reconstruction, close, shutdown, and reconstruction retirement validate and transfer or release
   complete route sets; initial startup reserves destination capacity before the head commit. This
   closed route ownership and teardown, not selective placement authoring: at that checkpoint the
   adapter still rebuilt the Window shell, while route carry/rebinding and resource-bearing detached
   reuse remained open.
   The next placement-authoring patch slice records one exact code-free seed per current View
   placement. The current publication alone mints a sealed snapshot of the complete seed/catalog/key
   and VirtualList membership. A detached move-only patch then holds the current counted route and
   target draft, checks the source head plus exact platform Window, scope, target draft, render
   attempt, placement, Entity, and current product membership before author code, freezes the exact
   source descendant closure, and reports deterministic rebuilt, new, and retired placement sets.
   Author rejection, panic, or patch Drop leaves the current head and route reusable. VirtualList
   patching preserves offset, viewport, extent, keyed membership, and command watermark while
   carrying only the requested render range until layout produces a visible range. The patch has no
   runtime prepare/publish path. The following composition slice accepts only a Window-root patch
   whose frozen source closure covers every current placement. It derives cleanup authority from the
   exact target publication frame, mounts one complete detached Window candidate with the patch's
   replacement bounds, and keeps the source product, reused root route, and target draft borrowed.
   Nested patches and foreign frames reject before mounting or consuming cleanup authority. The
   complete-root publication slice now consumes the exact runtime placement plan, prepares Handler
   and Subscription membership, seals the detached product, registers external retention, commits
   one head, reanchors the reused root route, installs fresh nested routes, retires the exact source
   product with the VirtualRow handoff, and activates sources only after retirement. The lifecycle
   regression removes the outer typed-root route for two consecutive press-driven frames, proving
   repeated placement-local re-entry rather than a hidden Window-level rebuild. The complete-root
   transaction now holds the source UI product behind a private move-only transfer guard during
   remaining precommit work; rejection or Drop restores the exact old publication slot, while only
   the post-swap path consumes it for retirement. The nested preserved-sibling slice now selects the
   smallest current placement closure covering the invalidation batch and, when the current product
   is one code-free base layer with exactly one physical source-subtree hole, builds a sealed shell
   before taking the placement route. The fresh patch fills that hole while preserved Handler,
   Subscription, interaction, canonical-key, and VirtualList products enter the same detached
   candidate. Runtime prepare, one head swap, route reanchor, exact source retirement, VirtualRow
   handoff, and source activation then use the complete-root transaction. Author rejection preserves
   the old head and exact retry; overlay-bearing, multi-hole, unsupported-kind, or tree/frame-drift
   shapes fall back before placement author code. The 2026-08-21 completion audit maps all seven
   scenarios to production paths and focused regressions, so U9c is complete. Resource-bearing rows
   remain active-only until an exact service-release receipt exists; broader shell shapes keep the
   pre-authoring full-root fallback. Physical retained-callback/mini-reconcile deletion remains the
   consumer-zero U9b cut rather than a hidden U9c blocker.
5. U14a closed on 2026-08-17 after U8a satisfied its dependency. U9c closed on 2026-08-21. Continue
   with U10a, U12, U13, U11a, U15a, and U15b. U15a
   first retargets unmigrated consumers to existing legacy owner crates and removes the old
   generation from packaged `fret`; U24a then proves TestApp, a real native startup/restart
   executable, and a third-party Extension from package archives.
6. After U24a passes, U25 may implement artifact manifests while U19/U14b/U15c close web startup
   and complete ordinary cross-target interaction parity. U10b starts only after U9c, U14b, and U25
   have closed; it then implements the shared conditional all-Window coordinator with fake
   engine/presentation ports for both patch-driven and Extension-driven reconstruction.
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
