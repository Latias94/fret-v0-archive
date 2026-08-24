# Fret vNext Architecture Refactor v1 - Milestones

Status: Active

Last updated: 2026-08-24

The authoritative unit contract is the vNext plan. This file is only a compact phase view; current
work belongs in `TODO.md` and observed results belong in `EVIDENCE_AND_GATES.md`.

## M0 - Contract freeze (initial freeze 2026-07-12; expanded 2026-07-15)

Units: U1.

U1 initially froze ADRs 0334-0338 on 2026-07-12. Follow-on contract decisions added ADR 0339 on
2026-07-14 and ADRs 0340-0344 on 2026-07-15; the resulting family, supersession edges, pinned
reference evidence, and downstream authoring model now agree on one vNext target doctrine.

## M1 - Kernel ownership (complete 2026-07-14)

Units: U2-U6.

The runtime owns generational Entity and owner identity, scoped Resources, transactional
Extensions, and quiescent Task/Subscription lifecycles. Migration baselines and package roles are
enforced.

## M2 - Authoring and retained execution (complete 2026-08-21)

Units: U7, U8, U9a, U8a, U9c.

U7, U8, U9a, U8a, and U9c are complete. The first three U8a slices landed on 2026-08-09: owner-bound event-time
Entity allocation, the fixed typed activation outcome with narrow stateless authority, and
canonical fixed/keyed/conditional child composition. The fourth slice landed on 2026-08-10 and
binds each Resource declaration to the exact Runtime root or stable Extension identity across
provision, restore, snapshot, migration, and transaction admission. Restore repeats the full
publication preflight after author decode so reentrant provider, scope, declaration, or duplicate
drift returns an exact failure before value transfer. The fifth slice establishes the focused
Extension builder and root-session Resource, Subscription, Task, and Application-targeted unit
Handler recipes. The hidden lifecycle now owns one pre-UI atomic complete Extension batch, one
managed install/replace/uninstall operation, root-neutral atomic multi-Window UI/source startup for
homogeneous and sealed recursive heterogeneous root families, exact pending Window retirement,
deterministic consuming final exit, and the terminal runtime proof.
Initial roots and host targets remain under fail-closed custody across reversible rejection,
committed recovery, delayed source acknowledgement, and outcome-unknown target release. Managed
Handler activation keeps ordinary dispatch closed, commits its code-free category in the graph
fingerprint, resolves only the current provider-local generation, and exposes only the narrow
`ExtensionSessionCx` callback context. A focused, borrowed `fret::extension::Controller<'_>` now
projects synchronous install plus exact move-only replace/uninstall operations without exposing the
host type, raw lifecycle, deadline, transaction, or recovery reason. Placement-scoped typed
ExtensionPoint observation now resolves Window -> attached Workspace -> App, retains exact provider
leases through synchronous lowering, records code-free ordered dependency stamps, and invalidates
current heads on exact graph or attachment drift. The exact child-session kernel now binds each
provider-local factory and exact scope generation to a runtime-created descendant owner, holds root
activation behind the complete runtime-declared cohort, closes children in deterministic order before
graph commit, and includes every reverse index in terminal proof. Focused `EachWorkspace` and
`EachWindow` Resource/Task/Subscription authoring now consumes that kernel for both current and
future scopes, while typed App Resource migration and focused dependency declarations enter the
same committed graph. A heterogeneous application/root specification exposes the controller and
feeds the first public TestApp adapter through the shared lifecycle. TestApp now proves real Pointer
ingress, event-time Entity allocation/reorder/release, visible dynamic-child republication, exact
EachWindow Extension Resource observation, exact Runtime-owned Window Resource mutation, shared
Runtime-owned App Resource mutation, and one
accepted state-plus-command/focus outcome through typed commands plus stable `test_id` focus; author
conflict and handler panic remain distinct rejection and recovery dispositions. Runtime-owned Window
Resource startup values survive clean multi-Window rejection and retry through the same lifecycle.
Runtime-owned App Resource values likewise survive a clean Extension-batch rejection before the root
factory runs, then commit on exact retry. The narrow synchronous provider-defined Extension-owned
scoped Resource mutation slice is now proven through exact provider/child-generation resolution,
value-preserving provider rejection, and panic fencing; it is not a general multi-resource or async
operation API. The 2026-08-17 completion audit maps all ten U8a acceptance scenarios to current
production paths, owner-crate behavior tests, and compiler-backed downstream fixtures. U8a is
complete. Per-scope migration and any additional scoped context are conditional product-driven
follow-ons rather than hidden U8a blockers; renderer/host integration and native/web adapters remain
owned by their later units. A 2026-08-19 hardening pass converged retained-entry and placement
ExtensionPoint decoding on one exact provider execution boundary, including structured malformed
payload rejection, exact provider/local-key panic attribution, provider poisoning, and isolated
decoded-value destruction before lease release. Diagnostics support is now lifecycle-neutral when no debug telemetry is
retained, and CI runs explicit diagnostics-off/on profiles; actual pointer-bearing debug telemetry
continues to make the exact product incomplete until its representation is owned or interned. The
activation path canonicalizes receiving-control and returned requests against the exact target,
routes pointer and accessibility focus requests through the same active focus-layer policy,
binds runtime recovery to the actual Entity/Resource/Task/Subscription operation and admitted
handler rather than to replayable author error data, and exposes no raw Application through the
sibling runtime/UI bridge. Fixed arrays/tuples now own the structural lane; dynamic collections use
exact canonical keys with pre-lowering duplicate/collision rejection and survivor
placement/interaction continuity; explicit optional/either branches retire exact placements without
an implicit `Option<T>` root. Exit when Fret has one production authoring/lowering path;
the vNext publication path retains only code-free products or counted/transferable carriers; exact
current-head execution, ordinary publication, lifetime anchoring, required-missing retry, and
Extension attribution fail closed; every remaining legacy retained path blocks false old-epoch
zero; and a retained-UI Extension departure reaches runtime `RestartRequired` before `Closing`.
U9c independently replaces the vNext retained row lifecycle and closes the 10k scan/ready-queue
debt before M2 exits. Its first twelve production slices now own frame-local bounded row construction,
an exact code-free publication/placement/list product, product-owned render geometry plus shared
active-row membership, direct current-product prepaint invalidation of only the matching placement,
and exact ordinary-`ViewCache` membership replay through seeded live-element point lookups with zero
legacy membership scans. A warmed 10k-key product/prepaint regression proves one exact product hit,
bounded membership probes, and zero retained-subtree scans while only the active rows are lowered.
The next ordinary Window publication now captures an exact code-free seed from the current product
and renders the latest matching requested range; replacement placement drift falls back to a fresh
bounded window, and row panic preserves the old head. Explicit `view_cache_keep_alive` remains a
migration-only prunable path. The sixth slice transfers the current measured extent index and its
revision into the next detached draft with shared copy-on-write custody; extent drift rejects only
the stale requested range and retains the newer measured values. The seventh slice rebuilds an exact
key-to-index map, remaps surviving requested ranges after insert/remove/reorder, preserves keyed
measurements, includes normalized pins in active membership, and uses a fresh bounded fallback when
no previous member survives. The eighth slice introduced a typed item/offset command envelope. The
thirteenth slice replaces its inferred revision handoff with a non-reused `(handle namespace,
sequence)` identity and an exact publication receiver watermark. Candidate placements register only
after all author code for the frame settles; existing placements carry watermark/last-consumed state
through ordinary republication independently of extent/spec adoption; a replacement handle starts a
fresh namespace; new placements reject commands that predate their publication; and every placement
already registered at issue time may consume the shared command once. The ninth slice builds a code-free exact
element-membership index per ordinary View
placement and requires it for current published VirtualList lookup plus cross-publication seed
handoff. A malformed sibling-placement binding becomes one indexed miss while the valid sibling
remains usable, without a retained topology scan. This is prerequisite evidence for final
placement-local rerender, not detached subtree transfer. The tenth slice adds the first real
detached-row custody: an allocation-complete precommit plan selects exact compatible rows, and the
committed replacement moves sealed resource-free Spacer leaves out of retired active/archive
membership. Deterministic budget eviction and host removal destroy each row once, while candidate
panic preserves the old archive. The eleventh slice completes the first sealed detached-to-active
loop for exact one-node Spacer rows:
normal row code creates the current candidate, precommit proves exact membership, key/spec, and prop
compatibility, then post-swap transfer preserves only the archived kernel and measurement caches.
Current topology, frame props, and invalidation remain authoritative; prop drift rebuilds and row
panic preserves the old archive. The twelfth slice extends that move-only custody to complete sealed
resource-free Stack/Spacer subtrees. It preflights every child edge, node kernel, frame record,
element identity, prop, and overlap before the head swap, then transfers only each old kernel and
measurement cache into the committed current topology. Descendant drift rejects the whole subtree,
candidate panic preserves the archive, and eviction or host removal still destroys each row once.
The shared publication kernel now likewise preflights every placement/subscription/handler product
and cleanup-result allocation before removing omitted candidate placements, so a rejected prepare
retains exact owner authority for ordinary abort.
The following handoff slice carries one runtime-issued exact invalidation batch through the
lifecycle-to-UI port. It keeps the current publication and unique live placement IDs intact,
filters detached coordinates before scheduling, and revalidates runtime/UI membership before root
authoring. At that checkpoint the consumer still rebuilt the Window shell; this was the capability
boundary for placement-local rerender, not its completion.
The next runtime slice consumes a sealed invalidated/preserved/retired placement plan during that
handoff. It carries validated sibling attempts, dependencies, and physical Handler/source custody
into the detached candidate, rebinds publication-local membership, and proves candidate abort versus
one-head-swap reachability. The UI consumer remains Window-level; resource-bearing detached reuse and
final placement-local authoring remain future work.
The following authoring-custody slice binds each ordinary View placement to one counted typed route
outside the code-free product. Initial, ordinary, and reconstruction candidates own complete exact
route sets; commit capacity is reserved before visibility, and retirement releases routes before
placement or Extension owner closure. Invocation requires a fresh admitted render attempt and the
route does not keep its Entity alive. Final selective placement authoring, route carry/rebinding, and
resource-bearing detached reuse remain future work.
The next composition slice turns only a complete Window-root source closure into one detached UI
candidate. It derives the sibling cleanup guard from the exact target publication frame, preserves
the patch's replacement bounds, and keeps the reused root route source-anchored while the source
product and target draft remain borrowed. Nested patches and foreign frames reject before mounting.
The following complete-root publication slice consumes the exact runtime placement plan, prepares
and seals the detached candidate, registers external retention, commits one head, reanchors the
reused root route, installs fresh nested routes, retires the exact source with its VirtualRow
handoff, and activates sources only after retirement. Two consecutive press-driven lifecycle frames
run while the outer typed-root route is unavailable, proving the route reanchor supports repeated
placement-local publication. The next slice selects the smallest eligible nested closure and
composes its patch into a sealed current base-layer shell with exactly one physical hole. Preserved
Handler, Subscription, interaction, key, and VirtualList products join the same detached candidate;
one head swap publishes it, while reversible rejection keeps the old head and invalidation
retryable. Overlay, multi-hole, unsupported-kind, and tree/frame-drift shapes fall back before
placement author code. The 2026-08-21 completion audit closes all seven U9c scenarios: unsupported
shells retain the pre-authoring full-root fallback, resource-bearing rows remain active-only rather
than entering service-free detached custody, and U9b owns physical deletion of the migration-only
retained callback and mini-reconcile after consumer zero. M2 is complete.
Current publication layout and paint, recursive measurement, pointer/keyboard/timer and
accessibility dispatch, stateless action-state mutation, semantics, command snapshots, platform
text input, ManagedSurface state, and virtual-list diagnostics now use one borrowed exact-product
phase; stale typed-state destructor panic fails closed at that boundary. Pending Handler and source
declarations transfer their user value with the exact accounting lease, compound callback teardown
uses first-fault arbitration, staged Extension Resource values stay counted under their opening owner
across pending quiescence and transfer the same carrier at commit, and retired-product proof plus
lifetime anchoring are established.
Required-Resource failure now retains code-free current-placement interest and schedules once only
after an eligible committed provider. Extension replacement no longer has an implicit reset: the
manifest records `Reject | Reset | Migrate`; reversible rejection preserves the installed
generation, `Reset` transfers no old state, and exact scoped `SnapshotBytes` migration now executes
departing encode, exact restore, seal-before-close, old-owner zero, opening decode into the counted
carrier, and atomic publication. Post-close failure keeps opening values runtime-owned, returns no
retry Extension, and preserves exact first-fault evidence. Runtime-owned terminal teardown destroys
all opening Resource/codec carriers under one deferred-reaper batch and records transaction-level
`Abandoned` for sealed migration. Pending transaction state, opening carriers, close authority, and
a host-visible bounded deadline now live in the runtime ledger behind an opaque no-Drop public
identity. The transaction timeout is independently finite even when owner quiescence is unbounded,
and official native/web event loops consume it directly. Forgotten, never-polled, late-polled,
sticky-restart, and runtime-shutdown paths converge without retaining the runtime, leaving a Busy
slot, or pinning `ExtensionClosing`. Production Extension sessions/subscriptions, complete
attribution, and an all-Window retirement/reconstruction/finalization substrate behind the explicit
unsupported unsafe regression seam now exist. That substrate is retained as conditional U10b
evidence; complete cross-epoch interaction transfer,
renderer/surface presentation, and final epoch coordination no longer block U9a or U8a. The
ordinary-V1 retained-UI disposition and recovery-before-`Closing` reachability gate are implemented;
the recursive retained-product inventory, exact current-head phase matrix, ordinary publication,
lifetime/attribution, and final evidence gates close the U9a mandatory safety floor without enabling
conditional reconstruction.
Legacy callback generation remains quarantined U9b debt. Target-host renderer submission and
presentation belong to M3 for ordinary frames and U10b only for conditional structural
reconstruction. Production in-process patching remains disabled until U9b, U10b, U11b, and U24b
earn the final disposition.

## M3 - Mandatory recovery, renderers, and hosts (in progress)

Units: U10a, U12, U13, U11a, U18, U19.

U10a completed on 2026-08-21. U12 completed on 2026-08-21 with the backend-neutral frame,
surface-target, presentation, target-thread, generation, timeout, quarantine, and release-ack
contract plus the concrete wgpu adapter and dependency gates. The current U13 slices add the
bounded native frame driver, exact target/lifecycle port, asynchronous bootstrap custody,
UI-plus-renderer retirement acknowledgement, lifecycle-routed origin-bearing completion ingress,
and a generation-checked native/runtime Window bijection. A real `winit::ApplicationHandler` now
retains each OS Window through exact lifecycle/renderer release and destruction, while native
target authority crosses into composition only through a lexical non-thread-transferable lease.
One event-loop-issued install identity remains single-use through Pending asynchronous bootstrap,
and Window Open requires an exact proof that the prepared target entered the same lifecycle port.
U13 still lacks the production lifecycle/frame composition using that handoff, hidden-window
first-frame and resize/rebind/device-loss proof, service producers, and dispatcher acknowledgement.
The remaining M3 units own those native gaps plus browser scheduling, first-frame/full-reload
journeys, supervised process loop, and render-class closure.

Exit when the mode-neutral recovery coordinator, backend-neutral render contracts, native and web
hosts, mandatory supervised rebuild/restart, deterministic web full reload, and render-class closure
are proven without the old host stack or hidden fallbacks. These target paths must be complete
without waiting for artifact manifests, a patch engine, or Subsecond.

## M4 - Public composition, package preflight, and migration (pending)

Units: U14a, U15a, U15b, U24a, U14b, U15c, U16, U21, U22.

U14a completed on 2026-08-17 after U8a satisfied its dependency. Its 2026-08-18 hardening pass moved
Dialog dismissal onto the same whole-batch request preflight and command-then-focus drain used by
ordinary typed activation. Exit when the remaining vNext-only facade/test harness, real native
startup/restart package preflight, native/web interaction parity, web startup/full reload, cohort
consumers, apps, scaffolds, and current documentation all use the sole vNext surface. U24a is early
packaged product evidence and records the public-path restart regression baseline; it is not final native/web
ceremony, independent-workbench, or release proof.

## M5 - Deletion, in-process adapter disposition, and V1 handoff (pending)

Units: U9b, U25, U10b, U20, U23, U11b, U24b, U17.

Exit when the generic element-state generation, old hosts, aggregate crates, old APIs,
compatibility features, remaining migration surface gates, and obsolete docs are deleted. After
U24a, U25 must prove manifest authenticity and U10b must prove the shared conditional all-Window
coordinator with fake-engine and fake-presentation coverage for patch-driven and Extension-driven
reconstruction. Only after U23 closes the destructive source topology may U11b run the final
paired restart-versus-patch campaign and record an eligible-pending-final-validation or disabled
Subsecond disposition. U24b then removes unproven
root proposals, admits every remaining journey-backed root, derives the Cargo closure, freezes both,
closes the native/web ceremony judgment, and proves the final packaged graph before release
authority exists. The coherent editor-workbench 0.2 cohort is then handed to an independent
external consumer and upgrade loop.
