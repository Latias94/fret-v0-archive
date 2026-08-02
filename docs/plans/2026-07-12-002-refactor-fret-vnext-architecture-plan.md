---
title: Fret vNext Fearless Architecture Refactor - Plan
type: refactor
date: 2026-07-12
deepened: 2026-07-12
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
product_contract_source: ce-plan-bootstrap
execution: code
---

# Fret vNext Fearless Architecture Refactor - Plan

## Goal Capsule

| Field | Value |
| --- | --- |
| Objective | Rebuild Fret around one small authoring language, typed Entity identity, scoped Resources, transactional Extensions, explicit code ownership, and runtime-native live code while preserving the proven GPU UI mechanisms that already differentiate the framework. |
| Authority | User direction in the 2026-07 architecture review; repository `AGENTS.md`; this plan's R/KTD/U contracts; accepted ADRs 0334-0344; existing mechanism ADRs only where they do not conflict with the vNext supersession map. |
| Execution profile | Deep, pre-release, deletion-biased refactor on an integration branch. Public compatibility with `0.1` is not a goal. Temporary old and new implementations may coexist only inside the unpublished migration branch; forwarding aliases, deprecated wrappers, and a released dual track are forbidden. |
| Stop conditions | Do not begin Rust implementation while strategy, active ADRs, or another implementation-ready plan still names the old authoring/plugin/hotpatch model as canonical. Stop before any patch commit unless an artifact-bound manifest proves the patch domain, the UI is at a safe point, patch-domain work is quiescent, and the old-epoch census is zero. Stop a migration wave if it weakens a behavior/performance oracle, adds a public compatibility facade, expands an old-surface allowlist, or requires kernel crates to enter the patch domain. |
| Tail ownership | This plan owns contract freeze, runtime and authoring replacement, crate cutover, ecosystem migration, old-surface deletion, a coherent registry vNext V1, mandatory supervised native recovery, the conditional in-process live-code disposition, and the formal handoff to the existing V1-to-V2 external-validation plan. Plot/chart and other peripheral feature redesign remains outside this plan. |

---

## Product Contract

### Summary

Fret has valuable, difficult-to-recreate mechanisms: GPU-first rendering, layout, focus and input routing, text, overlays, retained execution boundaries, multi-window foundations, diagnostics, and ADR discipline.
The framework is held back by its public and lifecycle architecture rather than by a missing renderer feature.
Today an application crosses two-and-a-half authoring models (`Render/RenderOnce/IntoElement`, `View/AppUi/Ui`, and `IntoUiElement<H>`), three extension models (`Global`, `Plugin`, and `InstallIntoApp`), and runtime stores that retain unowned `Any`, callbacks, futures, and drop glue.

vNext replaces those surfaces instead of wrapping them.
The target is GPUI-level authoring density with stronger scope, extension, portability, and live-code guarantees: one `IntoElement` pipeline, typed `Entity` identity, stateful `View`, stateless `RenderOnce`, scoped `Resource`, transactional `Extension`, and owner-bound `Task`/`Subscription`.
The mature layout/focus/paint/render algorithms stay; their ownership and call paths may change, but their externally observable behavior and performance gates remain authoritative.

### Problem Frame

The current `fret-app::App` stores globals as `TypeId -> Box<dyn Any>`, `PluginRegistrar` exposes `app_mut()`, and `fret-ui` is generic over the wide `UiHost` service bundle.
The default facade then adds `AppUi`, `UiChild`, `IntoUiElement<H>`, `LocalState`, builder conversion macros, and startup installers above the kernel's existing `RenderOnce` and `IntoElement` contracts.
Only a test dummy implements `RenderOnce`, so the nominal GPUI-style stateless path is not the path the ecosystem uses.

The live-code path has a harder correctness defect.
The websocket listener calls `subsecond::apply_patch` on its worker thread before the event loop reaches the old reset boundary, while retained element state and globals can still own old closures, vtables, futures, and drop glue.
The default reset leaks the old UI tree with `mem::forget`, and background dispatch has no join or quiescence acknowledgement.
This avoids some immediate drops but does not establish that old code is unreachable.

Subsecond also constrains what Fret can honestly promise.
Native patch application leaks each loaded library and jump table and cannot truly roll code back; wasm starts asynchronous patch work and returns before completion.
Fret therefore needs a runtime coordinator and a restart contract around Subsecond, not a prettier runner hook.

### Actors

- A1. Application author - builds stateful windows and editor-grade workflows through the taught `fret` surface without raw runtime or host plumbing.
- A2. Component author - writes stateless reusable components through `RenderOnce` and composes them anywhere an `IntoElement` child is accepted.
- A3. Extension author - contributes scoped services, commands, menus, panels, handlers, and other capabilities through a staged registrar without mutable access to the application container.
- A4. Framework maintainer - changes ownership, retained execution, hosts, and renderer boundaries while preserving behavior and performance oracles.
- A5. Developer using live code - edits patch-domain application code and receives either a safe epoch rebuild or an explicit supervised restart, never an ambiguous partial commit.
- A6. External evaluator - consumes coherent vNext releases from crates.io in an independent native/web workbench and measures authoring, upgrade, runtime, and hotpatch behavior without monorepo access.

### Requirements

**One public authoring language**

- R1. The taught root control-plane vocabulary is limited to `Entity`, `View`, `ViewCx`, `UpdateCx`, `RenderOnce`, `ComponentCx`, `IntoElement`, `Resource`, `Extension`, `ExtensionPoint`, `Task`, and `Subscription`; IDs, weak handles, host adapters, renderer contracts, and low-level element machinery remain namespaced or advanced.
- R2. `Entity<T>` is the only independently allocated identity-bearing mutable value handle. It provides typed strong/weak ownership, last-strong-release, per-entity observation, and mutation through `UpdateCx<T>`; Resource identity names a scoped slot rather than an independently owned value, and no typed Entity value crosses a `CodeEpoch`. Public controlled-state inputs preserve `T` through compilation and lowering; an untyped raw identity is never a substitute user-facing state contract.
- R3. Implementing `RenderOnce` is sufficient for direct `.child(...)` and `.children(...)` composition through the same `IntoElement` call-site contract, with no derive, host generic, caller-supplied element ID, or user adapter. A reserved blanket lowering is preferred; an invisible framework carrier with identical call-site ergonomics is the only pre-approved coherence fallback.
- R4. `ComponentCx` may read scoped environment and Resources and lower handlers into stable IDs, but it cannot expose mutable application access, raw `ElementContext`, renderer/platform access, task spawning, or persistent component-local state. Every Resource read is recorded against the enclosing Entity/View render transaction rather than giving the stateless component an identity.
- R5. `View` is the render contract for `Entity<V>`: it renders one `IntoElement` through `ViewCx`, stores identity-local state and child Entities in `V`, and updates through `UpdateCx<V>`. `Resource` owns scope-resolved ambient state/services; `Model`, `LocalState`, raw `Global`, and element-local user `Any` are not separate vNext doctrines.
- R6. A render returns one root; multiple siblings use an explicit fragment element and cannot be silently truncated. Low-level custom `Element`/`AnyElement` support is an advanced, frame-local escape hatch rather than a second taught component model.

**Scoped state and global extension**

- R7. App, Workspace, and Window are distinct generational Resource scopes with an explicit resolution chain; a Window may attach to or detach from a Workspace without collapsing either lifetime, and teardown is descendants-first.
- R8. Every Resource has a stable `ResourceId`, schema/version metadata, scope, owner, and revision. `TypeId` may index the active epoch only and cannot appear in retained identity, snapshots, wire data, or cross-epoch matching.
- R9. Required and optional Resource lookup are distinct, reads observe the resolved slot and revision, nearer overrides invalidate only affected consumers, mutation commits before one notification, and borrow/reentrant-update behavior is identical in debug and release.
- R10. Patch-persistent Resource state crosses epochs only as versioned kernel-owned data or bytes. The old typed value and its drop glue are destroyed before patch commit, and the new epoch reconstructs or migrates a new typed value afterward.
- R11. Extension installation, replacement, and uninstall use inert staging and complete validation before a safe-point activation boundary; the registrar cannot access mutable live application state, spawn work, touch external sources, or publish side effects.
- R12. Extension manifests declare stable identity, version, dependencies, owned contributions, and ExtensionPoints. Exclusive conflicts fail the whole staged graph and multi-provider order is deterministic. Replacement keeps the old version active through validation, then closes and quiesces it before an infallible contribution-snapshot swap opens the new owner; failure before closing preserves the old version, while failure after closing requires controlled restart rather than dishonest rollback.
- R13. Resource, handler, Task, Subscription, command, keymap, menu, panel, and registry contributions are attributable to an Extension owner and can normally be removed or replaced without restart. Fallible or external activation begins only after commit as owner-bound work; rollback claims cover the in-memory staged graph, not external side effects or a destructive owner-close boundary.

**Owned code and live-code safety**

- R14. Every runtime value capable of carrying user code or user drop glue is classified by `OwnerId` and `CodeEpoch`, including Views, handlers, callbacks, futures, Tasks, Subscriptions, extension factories, typed Resources, queued work, timers, effects, and platform completions.
- R15. Retained trees, caches, frame products, queues, and diagnostics keep only kernel-owned data and stable generational IDs. Code-bearing callbacks live in epoch-owned registries, and stale IDs fail closed after owner teardown or epoch change.
- R16. A frame-local advanced element may carry patch-domain code only while holding an epoch lease; it must be lowered or dropped and the frame arena cleared before the live-code safe point.
- R17. Patchable Tasks and Subscriptions inherit owner and epoch, support cancellation plus completion acknowledgement, and cannot detach into an unowned lifetime. A runtime-permanent task may cross epochs only when it carries no user closure, future, vtable, typed value, or drop glue.
- R18. Task outputs, inbox messages, effects, timers, and platform completions carry an origin. Work from a closed owner or stale epoch is rejected at ingress even when an underlying OS operation cannot be cancelled.
- R19. The published build tool is the sole authoritative patch-manifest producer. It binds patch ID, base epoch, build/target identity, patch-domain crate set, dependency graph, root-ABI fingerprint, static/TLS census, artifact hashes, and engine payload into one versioned candidate delivered over a supervisor-established private session channel. The runtime alone authenticates the producer session, copies or opens the verified artifact/payload into immutable runtime-owned single-use staging, revalidates the staged evidence, and constructs `PreparedPatch`. An unauthenticated, wrong-session, malformed, duplicate, stale, oversized, or unverifiable message is rejected and rate-limited while the old epoch and supervisor stay running. Only an authenticated, complete, identity-verified candidate that is unsupported by domain, ABI, static/TLS, platform, or session policy is restart-only. One main-thread runtime coordinator serializes transactions and is the only code path allowed to invoke an injected patch engine.
- R20. Patch processing follows `prepare -> UI safe point -> Closing -> cancel/quiesce -> snapshot -> reverse teardown/drop -> old-epoch census zero -> apply (irreversible code commit) -> reinstall -> restore -> full rerender -> Running`. Malformed, stale, duplicate, or wrong-build work is rejected and leaves the old epoch running. A valid but unsupported domain/ABI/static/TLS/web/session-budget change requests restart before `Closing`; any failure after entering `Closing` also requires supervised restart, and no path claims code rollback after apply.
- R21. Initial in-process patching is native-only and limited to the application/tip patch domain behind a stable kernel-owned re-entry ABI. Every accepted Rust patch performs a structural epoch rebuild; body-only reuse, workspace component-crate patching, and transactional wasm patching remain unclaimed until separately proven.
- R22. Native sessions record patch count, patch bytes or mapped-image estimate, session age, restart reason, and census diagnostics; checked-in budgets trigger a planned restart because Subsecond cannot unload old images or jump tables.

**Clean ownership and fearless cutover**

- R23. The final crate topology has one owner per hard contract: portable core/platform/runtime/UI/render crates, concrete wgpu and target host crates, a separate Subsecond adapter, focused headless/primitives/recipe crates, optional diagnostics, and one taught `fret` facade.
- R24. Portable kernel crates cannot depend on `winit`, `wgpu`, `web-sys`, platform SDKs, Subsecond, diagnostics runtime, or ecosystem policy. Target hosts depend on the backend-neutral render contract and expose a generational `SurfaceTargetLease`/presentation port, not a concrete renderer: the host retains the OS window or Canvas and grants target-thread raw-handle access, the render driver owns the GPU surface, stale generations fail closed, and target destruction waits for renderer release acknowledgement. A bounded release-ack timeout stops presentation and requests native supervised restart or web full reload; it never force-drops a target whose handle may still be in use. The web host also owns the DOM/ARIA accessibility mirror and browser focus/action ingress while the semantics mapping remains host-neutral. Only composition selects wgpu, defaults, and a target host.
- R25. Existing layout, focus, input, hit-test, semantics, text, paint, cache, scene, renderer, and docking algorithms are characterized before ownership changes and retain their behavior and performance thresholds unless a separate ADR and unit explicitly changes one.
- R26. The refactor closes inherited architectural gaps rather than carrying them forward: normal retained paths stop scanning `WindowFrame.instances` or cached subtrees for identity/membership, the 10k keyed-reorder gate exists, and normal renderer input no longer falls back to `FlatCompat` after chunk/resource closure is complete.
- R27. Migration uses an unpublished expand-migrate-delete sequence with independent old and new implementations and a monotonically shrinking old-surface allowlist. The final tree contains no forwarding implementation, deprecated alias, compatibility crate, or old-to-new public adapter.
- R28. Current docs, scaffolds, examples, tests, and CI teach only vNext. Superseded ADRs remain
  readable decision history; obsolete execution plans are deleted after their unique conclusions
  are absorbed, while Git and immutable wiki evidence preserve forensic history outside current
  surface scans.

**Proof of framework value**

- R29. The new surface freezes one native/web startup-to-root journey and proves first-hour, second-hour, stateful-child, and complex-app authoring through a starter plus workspace shell, data-table, and editor-binding probes. Public call-site fixtures compare author-owned wrappers, trait impls, generics, context arguments, conversions, and advanced imports with pinned GPUI equivalents; every additional ceremony must pay for a documented scope, transaction, portability, or live-code guarantee.
- R30. The first `0.2` V1 release cohort is the editor-workbench kernel: the taught facade, runtime/UI/render contracts and concrete backend, required native/web hosts, diagnostics, docking/workspace/editor vertical slice, and their true support dependencies. `tools/vnext/package_disposition.toml` owns the sole `v1_release_roots` ledger. A root enters that ledger only with a named packaged native, web, Extension, diagnostics, or workbench journey and an explicit evidence state; U24a admits only the early roots exercised by its TestApp/native/Extension journeys, and later units may propose additional roots only together with their journey owner. U24b performs one final ledger transition: remove every unproven proposal, admit every remaining journey-backed root, derive the exact transitive closure from Cargo metadata, and freeze roots plus closure. Package gates reject undeclared roots or closure members instead of maintaining a second handwritten package list. Every package inside that declared cohort carries the same release-wave ID/version and every published Fret-to-Fret dependency uses the exact `=<wave version>` requirement. Removed packages and deferred recipes/domain experiments receive no `0.2` wrapper or V1 publication. A deferred package that still depends on the retired generation is removed from the active source tree before U23 closes; Git and extracted behavior evidence are the archive, not an excluded broken workspace island. No supported V1 graph may contain `0.1`, two Fret wave IDs, or two Fret package versions. If an immutable partial `0.2.x` cohort publication is defective, every package in that cohort is republished in one corrected next-patch wave that becomes V1; the partial wave is rejected from official lockfiles, scaffolds, and direct-crate profiles.
- R31. Before broad consumer migration, deletion, or in-process disposition work, package-archive/local-registry cold evaluators in a separate repository must complete the TestApp authoring, real native startup/restart, and third-party Extension journeys with no unresolved Blocker/High finding. A later final-graph pre-publication gate must exercise the same packaged graph after generic-state deletion, including native restart, web full reload, the conditional in-process disposition, the exact release-root closure, and the checked-in interaction matrix. The manifest/coordinator/adapter disposition is mandatory plan evidence; publishing an enabled in-process profile remains conditional on R33/R34 and U24b. After coherent cutover, this plan freezes the first usable registry vNext release as external-consumer V1; the existing external plan owns the later real V2 upgrade and final platform/performance decision.
- R32. The editor-grade claim remains experimental until the connected workbench closes its external evidence. The broader general-purpose claim additionally requires an orthogonal non-editor external consumer; one editor/workspace workbench cannot validate both positions.
- R33. In-process patching remains on the vNext critical path only when one post-U23 commit alternates supervised-restart and in-process-patch samples with the same `Cargo.lock`, toolchain, build profile, machine, harness, and supported edit corpus, records zero censored samples, and achieves save-to-first-committed-frame p50 at most 60% and p95 at most 75% of supervised restart. Passing those relative caps makes U11b eligible for final packaged validation; it does not expose a public profile before U24b, and any published profile is explicit opt-in. U24a's earlier packaged restart campaign is a public-path regression and usability baseline, not the final R33 comparator. Until U11b records a valid paired campaign and the final graph passes, vNext ships U10a's recovery coordinator and U11a's supervised restart while deferring Subsecond activation.
- R34. The checked-in interaction matrix distinguishes ordinary Window republication, an in-process structural epoch rebuild, native supervised process restart, and web full reload. An ordinary publication preserves eligible code-free interaction state through its atomic `InteractionSnapshot`/`InteractionPatch`; an in-process rebuild also restores only explicit migratable Resource data. Uncontrolled component-local state resets across a code epoch; controlled drafts must be Resource-backed and migratable. Focus restores the same eligible target, then a valid closing-overlay trigger, then the nearest surviving active focus-scope default, then the Window default, then clear focus; it never crosses an active modal or inert boundary. Kernel text caret/range selection belongs to the interaction snapshot, controlled item selection belongs to its Entity, editor/document selection belongs to a migratable Resource, and semantics selected/checked state is derived rather than duplicated. Scroll restores only a compatible keyed target and clamps or resets deterministically. Framework-owned active-descendant/focus-proxy state may restore by stable semantics identity; platform-owned screen-reader virtual cursor state is not promised and must be re-announced. A structural rebuild never runs through active IME preedit: it waits for an explicit host commit/cancel outcome or becomes restart-only after its bounded policy, and it must never silently lose or double-commit text. Hover, press, animation, pointer capture, and transient overlays reset unless an explicit Resource contract owns durable intent. Supervised restart and web reload restore only durable/checkpointed Resource state and explicit attachment reconstruction; all other state resets with a visible recovery outcome.
- R35. An accepted in-process patch manifest certifies that the patch domain contains no undeclared mutable or destructor-bearing static/TLS storage, including unchanged values; unknown storage, dependency drift, root-ABI drift, or an unverifiable engine payload is restart-only.

### Key Flows

- F1. Stateful View update - A1 creates an `Entity<V: View>`, renders it through `ViewCx`, receives an event through an owner-bound handler, mutates Entity/Resource state through `UpdateCx`, and invalidates only recorded dependents.
- F2. Stateless component composition - A2 implements `RenderOnce`, passes the value directly to `.child(...)`, and the runtime lowers it exactly once through the same `IntoElement` pipeline without user identity or host plumbing.
- F3. Scope transition - A1 tears an editor View into a new Window attached to the same Workspace, preserving View identity while rebinding Window-scoped dependencies; detaching the Window changes only its explicit scope chain.
- F4. Extension lifecycle - A3 stages an inert dependency graph, validation leaves the old graph untouched on failure, and a safe point closes/quiesces the departing owners before an infallible snapshot swap opens the replacement. A post-close failure restarts rather than pretending the old extension is intact.
- F5. Async lifecycle - A1 starts Task/Subscription work from `UpdateCx`; owner closure cancels it, waits for quiescence, and rejects late results before code or scope teardown.
- F6. Successful native patch - A5 submits an application-domain patch, the coordinator reaches a safe point, snapshots migratable Resources, drops old Views/extensions/handlers/tasks, proves census zero, applies once, reinstalls and restores with the new epoch, then performs a full structural rerender.
- F7. Rejected or restart-only patch - unauthenticated, wrong-session, malformed, stale, duplicate, and wrong-build input is rejected and rate-limited while the old epoch and supervisor continue. An authenticated, complete candidate that is valid but unsupported by kernel/dependency/static/TLS/web/session-budget/domain policy requests supervised restart before `Closing`; timeout, drop, apply, install, migration, or first-render failure after `Closing` keeps user dispatch closed and requests restart with a specific reason.
- F8. Ecosystem cutover - A4 migrates by dependency wave, keeps each migrated wave green, shrinks the old-surface ledger, removes zero-dependent crates, and performs a coordinated final deletion with no published mixed generation.
- F9. External V1 proof - A6 builds an independent registry-only workbench, runs public diagnostics and native live-code tooling, freezes an immutable V1 baseline, and hands it to the existing plan for a later real V2 upgrade.
- F10. Stateful child composition - A1 creates and stores a child `Entity<V>`, passes a clone directly as an `IntoElement` child, updates it through `UpdateCx<V>`, moves it between containers or Windows without changing identity, and releases it when the last strong owner closes.
- F11. Cold authoring checkpoint - a maintainer packages the candidate public graph without workspace paths; a cold evaluator in a separate repository completes the canonical app and third-party Extension journeys before broad migration is allowed to continue.

### Acceptance Examples

- AE1. Given a downstream `Badge` that implements `RenderOnce`, when it is passed directly to a container child, then it compiles without a derive, host generic, ID, context argument, or `IntoUiElement` implementation and lowers once.
- AE2. Given two sibling roots from a View, when the author omits an explicit fragment, then the program fails to compile rather than mounting only the first child; adding the fragment mounts both with stable keyed identity.
- AE3. Given the same Resource type at App, Workspace, and Window scopes, when a View tears out within its Workspace and then detaches, then lookup resolves Window, Workspace, and App in the declared order and only affected observations invalidate.
- AE4. Given an Extension batch whose second contribution conflicts, when validation runs, then no Resource, command, handler, task, menu, or registry revision from the batch is visible.
- AE5. Given Extension B depends on A, when A is removed without cascade, then removal fails with B named. Explicit cascade closes and quiesces B before A, performs no registry mutation if quiescence fails, restarts after any destructive-close failure, and on success leaves the contribution fingerprint at its initial value.
- AE6. Given a running patch-owned task that ignores cancellation, when a patch reaches `Closing`, then the quiescence deadline produces `RestartRequired`, patch-engine call count remains zero, and diagnostics name the owner and task carrier.
- AE7. Given an accepted patch that changes component/View layout and an Extension contribution, when the old epoch reaches census zero, then the patch applies exactly once, migratable Resource data restores under the same `ResourceId`, old handlers are stale, Entities/Views are rebuilt, and the declared focus/selection/scroll/overlay fallback contract holds on the first new frame.
- AE8. Given a malformed patch before `Closing`, then the old handlers/tasks continue and epoch does not change; given an apply or restore failure after `Closing`, then user dispatch stays closed and the supervisor restarts without attempting old-code rollback.
- AE9. Given two prepared patches, a stale base epoch, a small configured session cap, or a wasm target, then transactions serialize, stale work is rejected, the cap requests restart before an extra apply, and wasm performs full reload without reporting transactional patch success.
- AE10. Given a warmed 10k keyed reorder and cache-hit frames, then identity resolves through explicit indexes, parent repair and retained-subtree membership scans remain zero, and the existing focus/hit/layout/paint/semantics oracles are unchanged.
- AE11. Given the final workspace metadata, then deleted crates have zero active manifest/source/CI/scaffold/release references, portable profiles contain no backend/live-code dependencies, and exactly one target host is selected.
- AE12. Given the first coherent vNext registry release, when a cold evaluator builds native/web and runs the public hotpatch/restart scenario, then all dependencies are registry-only, state/restart behavior matches this plan, evidence is archived outside Fret, and an immutable V1 tag/lockfile is ready for the existing plan's later real V2 upgrade.
- AE13. Given a parent View with two independently owned stateful children, when it embeds their `Entity<V>` handles, updates one, moves the other to a tear-out Window, drops the parent, and later drops the final child handle, then identity, targeted rerender, Window Resource rebinding, weak-handle invalidation, and last-strong-release follow R2 and F10 without hidden LocalState.
- AE14. Given the canonical starter journeys plus pinned GPUI equivalents, U24a first applies the ceremony scorecard to the packaged TestApp/native/Extension slice before broad migration, and U24b applies the same scorecard to the final native and web journeys. At each stage, a cold author counts author-owned wrapper types, trait implementations, generic parameters, explicit contexts, conversion calls, and advanced imports; Fret has no unexplained additional ceremony, and every documented addition maps to a stronger named guarantee.
- AE15. Given the same supported edit is alternated between in-process patch and supervised restart on one post-U23 source/lock/toolchain/profile/machine/harness tuple, when the R33 relative latency gates pass with zero censored samples and U24b validates the exact final packaged graph, then the explicit opt-in in-process profile may be published and the in-process R34 matrix preserves migratable data, controlled drafts, attachment, and eligible interaction state while resetting only enumerated transient state. Before U24b, the same result is eligibility evidence only. When R33 fails, the edit follows a named supervised rebuild/restart; only durable/checkpointed Resources and explicit attachment reconstruction may survive, the recovery outcome names every reset category, and Subsecond remains unavailable without blocking vNext V1. Web follows its separately declared full-reload outcome.
- AE16. Given a separately packaged third-party Extension crate, when it defines an ExtensionPoint, contributes a scoped Resource, command, menu, and panel, then installs, replaces, conflicts, and uninstalls using only public crates, diagnostics name every owner/scope/recovery action and no mutable App or private registry type is required.
- AE17. Given a bare or wrong-session Dioxus message, when the producer/runtime rejects it, then engine call count, epoch, child process, and restart count remain unchanged. Given an authenticated complete candidate with dependency/root-ABI drift, a changed or pre-existing undeclared static/TLS value, or an artifact-hash mismatch, then engine call count remains zero and the outcome is restart-only rather than an accepted patch.

### Success Criteria

| Signal | Pass threshold | Evidence |
| --- | --- | --- |
| Authoring surface | One `IntoElement` call-site contract; all 12 taught control-plane nouns compile; Entity/View/RenderOnce/startup/Extension journeys have no unexplained ceremony beyond pinned GPUI; all retired authoring/state/plugin nouns fail gates | Public compile fixtures, frozen call-site corpus, cold evaluator, facade rustdoc |
| Scoped state | Scope shadowing, move/detach, teardown, observation, reentrant update, stable ID, snapshot, and migration scenarios pass | `fret-runtime` Resource tests and diagnostics |
| Extensions | Stage/validation is reversible; close/quiesce precedes an infallible graph swap; post-close failure restarts; install/replace/uninstall/cascade are attributable and leave no contribution leaks | Extension state-machine tests, timeout/drop-panic injection, registry fingerprints |
| Code ownership | Every code-bearing carrier is classified; safe-point old-epoch census reaches zero or blocks apply with owner/category evidence | Private concrete Rust types, compile fixtures, lifecycle tests, and runtime census tests |
| Async lifecycle | Patchable Tasks/Subscriptions cannot detach and all cancellation, late-result, race, and timeout paths have deterministic outcomes | Runtime/executor tests and restart traces |
| Native live code | One mandatory recovery coordinator plus one isolated patch coordinator callsite; artifact-bound manifest; exact reject/restart/pre/post-Closing semantics; bounded-session restart; when R33 passes, a successful application/tip epoch rebuild also passes R34, otherwise the same edit uses the named supervised rebuild/restart loop and Subsecond is absent | Recovery/producer/adapter contracts, fake-engine suite, supervised restart, native Subsecond smoke, and comparative diagnostics |
| Web live code | No in-process transactional claim; web uses deterministic full reload until awaitable upstream completion exists | wasm compile/source gate and web runner smoke |
| Crate topology | Every package role matches the target matrix; all delete-ledger entries reach zero active references; no public tombstone crate remains | Layering/topology/release/consumption gates |
| Mechanism preservation | Existing behavior/perf oracles remain green; 10k identity scan gate closes; normal supported renderer frames avoid `FlatCompat` | `fret-ui`, renderer conformance, diagnostics and perf gates |
| External value | Pre-cutover packaged cold checks include real native startup/restart; coherent registry vNext V1 builds native/web and exercises mandatory restart plus the conditional in-process disposition; the frozen external plan owns the later V1-to-V2 and final positioning decision | Independent repository CI, V1 baseline tag, evidence ledger and explicit handoff |

### Absorbed Historical Decisions

| Historical lane | Current treatment |
| --- | --- |
| UI architecture phases 1-4 | R25-R26 and U9a/U9c/U9b/U12/U18 retain current-frame identity, sealed boundary products, placement-owned virtual windowing, shaping-aware text closure, renderer residency, diagnostics, the warmed 10k scan gate, and normal `FlatCompat` retirement. Their old facade and authoring targets are discarded. |
| GPUI ergonomics work | R29 and U22/U24a retain the Workspace, typed-command, DataTable, editor-binding, frame-harness, diagnostics, and authoring-friction probes. The `FretApp/View/AppUi/UiAppDriver` substrate is discarded. |
| Docking surface and viewport work | U15a/U21 retain `DockSurface`, graph/persistence, resolved-drop, route-authority, close/cleanup, multi-viewport, and diagnostics behavior. Model, manual-global, `fret-launch`, and old host assumptions are discarded. |
| IMUI heavy-component performance work | Existing virtualization, bounded-invalidation, diagnostics scripts, and measured baselines remain regression evidence. Component-specific cache experiments and progress journals do not define vNext architecture; U16 preserves behavior without reopening application-layer breadth. |
| `docs/plans/2026-07-12-001-refactor-external-workbench-validation-plan.md` | Keep registry-only independence, native/web workflow, V1-to-V2 upgrade, platform/perf, governance, and final decision evidence. Supersede its pre-vNext authoring and crate constraints and run formal workbench V1 only after vNext cutover. |

The deleted plan bodies remain recoverable from Git. Immutable wiki evidence and current tests keep
landed results discoverable without making obsolete execution documents active truth.

### Scope Boundaries

**In scope**

- Contract and ADR supersession, including state ownership, authoring, extensions, code lifetime, live patching, and crate topology.
- Runtime, UI, renderer, host, facade, diagnostics, and component-boundary changes required to reach the target architecture.
- An explicit disposition for every in-tree crate and app: migrate active V1 owners, extract required behavior evidence, and physically delete deferred old-generation packages rather than hiding uncompilable legacy islands outside the workspace.
- Removal of old public APIs, aggregate crates, compatibility paths, migration-only source gates, and outdated current documentation.
- A mandatory supervised native rebuild/restart loop with bounded recovery diagnostics, plus an explicitly conditional application/tip-crate in-process patch profile that remains absent when R33 or the final package gate fails.

**Deferred to Follow-Up Work**

- Plot/chart, Material, AI, node-graph, and other peripheral feature redesign. The editor-workbench cohort remains in scope only to prove the kernel, host, docking, command, table, text, and accessibility contracts required by V1. Useful behavior evidence is extracted before a deferred old-generation package is deleted; reintroduction starts from vNext contracts rather than reviving frozen 0.1 source.
- Body-only patch optimization after structural epoch rebuild is proven.
- In-process patching of workspace component crates and dependencies outside the application/tip patch domain.
- Awaitable transactional wasm hotpatching; web remains full reload.
- A renderer backend other than wgpu and broader mobile live-code validation.
- Out-of-tree extraction of ecosystem repositories after vNext registry validation.
- The real external V1-to-V2 upgrade, full platform/performance matrix, and final positioning decision already owned by `docs/plans/2026-07-12-001-refactor-external-workbench-validation-plan.md`.
- A second orthogonal non-editor external consumer required before promoting the general-purpose claim beyond experimental.

**Outside this plan's identity**

- Maintaining source or semantic compatibility with the `0.1` authoring, Global, Plugin, installer, driver, host-generic, or crate facade surfaces.
- Replacing proven layout/focus/input/text/paint/render algorithms merely because ownership and crates change.
- Claiming Subsecond unload/rollback guarantees it does not provide.
- Treating an in-repo gallery or path-dependent consumer as proof that the framework is externally usable.

---

## Planning Contract

### Assumptions

- **Product Contract preservation:** changed: R19 and R30-R35 now make the accepted safety, cohort, external-validation, release-authority, and interaction-recovery decisions executable. The refactor's objective and fearless-breaking scope are unchanged.
- Fret remains pre-production and may make one coherent `0.2` release-wave break, initially `0.2.0`, without a public compatibility layer.
- The refactor executes on an unpublished integration branch; temporary coexistence is tolerated only to keep migration waves buildable and cannot be released.
- The first external-workbench V1 is the first coherent vNext release, not a last-minute publication of the interface this plan deletes.
- Resource snapshots are process-local live-code data, not a general persistence format or stable Rust ABI.
- Application/tip code is the only initial patch domain. Runtime, UI, renderer, hosts, the Subsecond adapter, and kernel-owned root re-entry stay outside it.
- Existing behavior/performance baselines may expose real defects during migration; a change to their expected outcome requires explicit review rather than being folded into a topology move.

### Key Technical Decisions

| ID | Decision | Rationale |
| --- | --- | --- |
| KTD1 | Use one taught authoring language and one lowering pipeline. | GPUI proves the density of a single `IntoElement` child contract; Fret can go further by reserving a blanket lowering for `RenderOnce` and keeping raw Element machinery advanced. |
| KTD2 | Replace public Model/LocalState/Global with Entity, View, and Resource. | Dynamic editor state needs a typed identity handle with strong/weak/release semantics; hiding that need inside View or scope-owned Resource would recreate Model privately. Entity is the sole identity primitive, View makes an Entity renderable, and Resource supplies ambient scoped and explicitly migratable state. |
| KTD3 | Make contexts capability-specific. | `ViewCx`, `UpdateCx`, and `ComponentCx` make allowed operations visible in signatures and prevent a stateless component or extension registrar from escaping into the whole application. |
| KTD4 | Give Resource stable identity independent of Rust type identity. | `TypeId` is useful only inside one loaded epoch. Cross-scope observation and cross-epoch migration require stable IDs, schema metadata, and code-free snapshots. |
| KTD5 | Treat Extension as an inert contribution graph with an explicit activation boundary, not a renamed Plugin. | Staging can be reversible, but cancellation and external effects cannot. Closing/quiescing the old owner before an infallible snapshot swap makes visibility atomic and routes any destructive-boundary failure to restart instead of claiming impossible rollback. |
| KTD6 | Track every code-bearing value by owner and epoch. | Hotpatch safety cannot be inferred from resetting a tree. Explicit ownership, leases, origin envelopes, and a category census prove when old code and drop glue are unreachable. |
| KTD7 | Keep retained products code-free and code indirection generational. | Stable IDs allow retained layout/focus/cache data to survive normal frames while handler/extension/task code can be dropped before patch and stale references fail closed. |
| KTD8 | Name every point of no return. | Extension staging/validation is reversible, but owner close is destructive; code apply is additionally irreversible because Subsecond cannot unload or restore old code. Both use explicit pre/post-boundary failure semantics and neither rolls back external side effects. |
| KTD9 | Default every Rust patch to a structural epoch rebuild. | Dropping all patch-domain values before apply permits application type/layout changes without pretending body-only reuse is safe. Changes to the kernel ABI, dependency graph, statics/TLS, or unclassified domains still require restart. |
| KTD10 | Keep live-code policy in runtime, manifest production in public tooling, and Subsecond details in an adapter. | The trusted build tool classifies artifacts over a private supervisor session, the runtime authenticates candidates and owns safe points/lifetimes, `fret-live-subsecond` implements the runtime's injected `PatchEngine`, the `fret` native-live composition wires it, and hosts only deliver code-free candidate bytes/wakes and supervise restarts. |
| KTD11 | Cut crates by responsibility, target isolation, and version contract without binding hosts to wgpu. | Pure re-export crates, duplicated App ownership, and cross-target launch aggregation have no independent contract. Hosts retain native/web targets behind a generational lease and destroy-ack protocol, render drivers own surfaces/presentation, and facade composition selects `fret-render-wgpu`, preserving a real backend and lifetime boundary. |
| KTD12 | Preserve mechanism behavior before optimizing or relocating it. | The framework's existing GPU/runtime capability is the asset being productized. Characterization oracles prevent an architecture rewrite from silently trading away focus, rendering, or editor-grade performance. |
| KTD13 | Use expand-migrate-delete without a compatibility product. | Hundreds of in-tree call sites require buildable waves, but forwarding adapters would become a second public architecture. Independent temporary definitions plus a shrinking ledger make the final deletion enforceable. |
| KTD14 | Publish one coherent editor-workbench `0.2` cohort before formal external validation. | A `0.1`/`0.2` mixed graph can resolve old facades against new kernels. An exact cohort, no tombstone packages, and an immutable vNext V1 baseline let the existing external plan test a real later V2 without forcing deferred experiments into each patch wave. |

### High-Level Technical Design

#### Target ownership topology

```mermaid
flowchart TB
  Core[fret-core: stable code-free values]
  Platform[fret-platform: portable host ports]
  Runtime[fret-runtime: scopes, Resources, Extensions, epochs, work]
  Render[fret-render: backend-neutral render contract]
  UI[fret-ui: View and Element lowering plus retained engine]
  Wgpu[fret-render-wgpu]
  Native[fret-host-winit]
  Web[fret-host-web]
  Live[fret-live-subsecond]
  Tool[fretboard: public manifest producer]
  Headless[fret-ui-headless]
  Primitives[fret-ui-primitives]
  Recipes[fret-ui-shadcn and recipe crates]
  Diag[fret-diag-runtime]
  Facade[fret: taught composition root]

  Runtime --> Core
  Runtime --> Platform
  Render --> Core
  UI --> Core
  UI --> Runtime
  UI --> Render
  Wgpu --> Render
  Native --> Platform
  Native --> Runtime
  Native --> UI
  Native --> Render
  Web --> Platform
  Web --> Runtime
  Web --> UI
  Web --> Render
  Live --> Runtime
  Tool --> Runtime
  Tool --> Live
  Headless --> Core
  Primitives --> Headless
  Primitives --> UI
  Recipes --> Primitives
  Diag --> Runtime
  Diag --> UI
  Facade --> Runtime
  Facade --> UI
  Facade --> Wgpu
  Facade --> Primitives
  Facade --> Recipes
  Facade --> Native
  Facade --> Web
  Facade -->|optional native-live composition| Live
```

Kernel crates never point upward to ecosystem policy.
Target hosts own platform lifecycle but do not know component recipes or a concrete renderer.
The target hosts accept a backend-neutral render driver and expose generational surface-target leases/presentation ports; they never import wgpu. A lease retains the real window or Canvas until the renderer acknowledges surface release, and all raw-handle access, resize/rebind, presentation, and destruction occur on the declared target thread with stale generations rejected.
The `fret` facade composes the default wgpu driver and target host without becoming their implementation owner.

#### Authoring and lowering flow

```mermaid
flowchart TB
  Entity[Typed Entity identity and ownership]
  View[Stateful View implementation]
  Component[Stateless RenderOnce value]
  Primitive[Primitive or advanced element]
  ViewCx[ViewCx: observe and bind]
  ComponentCx[ComponentCx: read and lower]
  Carrier[Frame-local element carrier plus epoch lease]
  Lower[Single IntoElement lowering]
  IR[Code-free mounted IR plus stable IDs]
  Retained[Retained layout, focus, paint, semantics and cache data]
  Registry[Epoch-owned handler and code registries]

  Entity --> View
  View --> ViewCx
  ViewCx --> Carrier
  Component --> ComponentCx
  ComponentCx --> Carrier
  Primitive --> Carrier
  Carrier --> Lower
  Lower --> IR
  IR --> Retained
  IR --> Registry
  Carrier -->|drop before safe point| Registry
```

`Entity<V: View>` and `RenderOnce` output meet at the same lowering boundary.
The mounted tree retains data and generational IDs, while code remains in owner/epoch registries and frame-local carriers.

#### Resource and Extension lifecycle

```mermaid
flowchart TB
  Stage[Stage Extension manifest and contributions]
  Validate{Validate dependencies, scopes and conflicts}
  Live[Current live graph]
  Close[Close old entry gate and quiesce]
  Commit[Infallible contribution snapshot swap; open staged owner if present]
  Resolve[Window, Workspace, App Resource resolution]
  Observe[Slot and revision observation]
  Replace[Prepare replacement while old remains active]
  Teardown[Reverse-topology unregister and drop]

  Stage --> Validate
  Validate -->|fail| Live
  Validate -->|pass, install| Commit
  Commit --> Resolve
  Resolve --> Observe
  Live --> Replace
  Replace --> Validate
  Validate -->|pass, replace or uninstall| Close
  Close -->|failure| Restart[Controlled restart]
  Close -->|quiescent| Teardown
  Teardown -->|failure| Restart
  Teardown -->|old owner code dropped| Commit
  Commit --> Resolve
```

Extension stage and validation are reversible because the old graph remains active.
Owner close is the destructive boundary; after it, failure restarts rather than reviving cancelled work.
The contribution swap is prevalidated and infallible, while Subsecond code apply has the additional constraint that the old code image cannot be restored.

#### Live-code state machine

```mermaid
stateDiagram-v2
  [*] --> Running
  Running --> Prepared: candidate validates
  Running --> Running: candidate rejected
  Running --> RestartRequired: valid restart-only change
  Prepared --> Closing: UI safe point and frame code cleared
  Closing --> Quiescent: entries closed and work acknowledged
  Quiescent --> Snapshotted: Resources serialized
  Snapshotted --> OldEpochZero: reverse drop and census zero
  OldEpochZero --> Applied: irreversible patch commit
  Applied --> Installing: new epoch descriptors loaded
  Installing --> Running: Resources restored and full rerender committed
  Closing --> RestartRequired: any failure
  Quiescent --> RestartRequired: any failure
  Snapshotted --> RestartRequired: any failure
  OldEpochZero --> RestartRequired: apply failure or unknown outcome
  Applied --> RestartRequired: descriptor or install failure
  Installing --> RestartRequired: restore, migration or first-render failure
  RestartRequired --> [*]
```

The supervisor owns process restart and failed-patch quarantine.
No transition after `Closing` returns to the old Running epoch.

### Target Crate Disposition

| Current crate or group | vNext disposition | Unique target owner |
| --- | --- | --- |
| `fret-core` | Retain and narrow to stable code-free IDs, geometry, input, window, semantics, and shared scene values | `fret-core` |
| `fret-runtime` + `fret-app` | Merge; remove public host-generic/Global/Model/Plugin doctrine; own application lifecycle, scopes, Resources, Extensions, code epochs, handlers, Tasks, Subscriptions, commands | `fret-runtime` |
| `fret-ui` + `fret-ui-app` | Merge accessibility action convergence into UI; remove `UiHost` generic propagation; own authoring lowering and retained mechanisms | `fret-ui` |
| `fret-render-core` + current `fret-render` facade | Replace facade with the backend-neutral render contract and absorb render-core | `fret-render` |
| `fret-render-wgpu` | Retain as the concrete renderer, atlas/upload/interop implementation that consumes backend-neutral surface targets | `fret-render-wgpu` |
| `fret-platform` | Retain as portable event/window/wake/clipboard/IME/service ports | `fret-platform` |
| `fret-platform-native` + `fret-runner-winit` + native `fret-launch` | Merge target-specific implementation and native services | `fret-host-winit` |
| `fret-platform-web` + `fret-runner-web` + web `fret-launch` | Merge browser/RAF/DOM/service implementation | `fret-host-web` |
| Subsecond code in `fret-launch`/`fret-bootstrap` | Extract adapter only; runtime retains transaction semantics | `fret-live-subsecond` |
| `fret-ui-headless` | Retain pure interaction state machines | `fret-ui-headless` |
| `fret-ui-kit` | Move generic authoring mechanism to `fret-ui`, keep pure state in headless, move design-system-neutral interaction to primitives, recipes to recipe crates, then delete | `fret-ui-primitives` plus existing recipe/domain owners |
| `fret-bootstrap` | Extract diagnostics, defaults, config/assets/icons/i18n Extensions, and host selection, then delete | `fret-diag-runtime`, `fret`, focused service crates |
| `fret-framework` | Delete pure feature/re-export matrix | Direct owning crates for advanced consumers; `fret` for ordinary consumers |
| `fret` | Retain as the only taught facade, reduce root/preludes, compose default Extensions and one target host, and optionally inject the native-live adapter without exposing it in ordinary profiles | `fret` |
| Dock graph currently in core/host paths | Preserve algorithm, expose it through the official docking Extension, keep host aware only of generic window requests | `fret-docking` |

Support crates such as fonts, i18n, assets, AccessKit, query, DND, icons, and domain ecosystems remain separate when they have an independent data/service or policy contract.
They integrate through Resource/Extension and must satisfy the target dependency roles; this plan does not merge them merely because they have one current consumer.

### Phased Delivery

1. Contract and evidence freeze - U1-U2 establish one active truth, package roles, behavior oracles, and migration ledgers before runtime mutation.
2. Runtime ownership - U3-U6 build the concrete runtime, scoped state, extension transactions, and quiescent work lifecycle.
3. UI and retention authority - U7, U8, and U9a remove host generics, establish the sole authoring/lowering path, make the vNext publication path code-free, and force every remaining legacy retained-code path to block old-epoch zero rather than authenticate a false safe point. U9c lands placement-owned virtual windowing and closes inherited retained-tree scan and ready-queue performance debt without enlarging the immediate U9a census slice.
4. Mandatory recovery and renderer boundary - U10a establishes mode-neutral safe points, sticky recovery admission, checkpoint/shutdown coordination, and restart/full-reload outcomes. U12 establishes the backend-neutral renderer boundary. Neither waits for artifact manifests or an in-process patch engine.
5. Target hosts and native product proof - U13 lands the native host, U11a establishes the complete supervised native rebuild/restart loop, U14a lands one host-neutral Dialog/overlay/focus/inertness vertical slice, U15a isolates and freezes the vNext-only facade/test harness, and U15b composes one public native startup-to-root journey.
6. Early packaged falsification - U24a packages the vNext-only facade and native executable, then requires cold external authors and a third-party Extension to pass before broad migration or mandatory in-process-disposition work.
7. Web and interaction closure - U19 lands the independent web host with full reload, U14b closes native/web interaction-owner parity, and U15c composes the public web startup-to-root journey. These mandatory paths do not wait for Subsecond.
8. Parallel mechanism closure - U18 starts after U12, removes normal `FlatCompat` per render class alongside host work, and must finish before U23 without blocking native/web ownership cutover.
9. Consumer waves - U16 migrates shared component/recipe consumers, U21 migrates domain ecosystems, and U22 migrates apps, examples, scaffolds, gallery, and current docs. These waves wait for the packaged native startup proof and replace implicit element-local state with explicit Entity/Resource ownership instead of preserving it behind another adapter.
10. Destructive cleanup - U9b removes the generic element-state generation, retained virtual-list compatibility path, and last direct consumers after the consumer ledger reaches zero. U20 removes the old platform/runner/launch stack and its bootstrap/framework aggregate dependents; U23 deletes every other old crate/API and the remaining aggregate legacy-surface gate.
11. Optional in-process patch disposition - only after the early product proof does U25 produce artifact-bound manifests and U10b prove the in-process patch transaction with a fake engine. After U23 closes the destructive source topology, U11b may evaluate the isolated Subsecond adapter and record either an eligible-pending-final-validation or disabled disposition.
12. Final packaged falsification - U24b repeats the package proof against the final post-deletion graph, including mandatory native restart, web full reload, the exact release-root closure, and the conditional U11b adapter, before any publication authority exists.
13. Registry baseline - U17 consumes the frozen release-root manifest, publishes one coherent editor-workbench `0.2` V1 cohort, archives registry-only evidence, and hands the baseline to the existing external V1-to-V2 plan. Deferred recipes and domain experiments remain outside that first compatibility train.

### System-Wide Impact

- Author API - every app, component, scaffold, snippet, recipe, and rustdoc example changes; the final mental model is smaller, but this is a repository-wide source break.
- State lifecycle - public Model/Global/LocalState storage is replaced by Entity identity plus scoped Resource resolution. Entity/View state survives ordinary frames and moves but is rebuilt at a code epoch; patch-persistent data requires an explicit Resource snapshot contract.
- Extension ecosystem - commands, menus, panels, assets, themes, config, diagnostics, docking, and future third-party plugins become attributable contributions with deterministic teardown.
- Runtime scheduling - tasks, subscriptions, timers, effects, inboxes, and platform completions gain origin and quiescence semantics; fire-and-forget user work is no longer valid.
- UI retention - callbacks and type-erased user state move out of retained stores. Existing stable identity and cache algorithms remain, but caches invalidate at every code epoch.
- Hosts and tooling - the old platform/runner/launch stacks are replaced by focused native and web hosts, then physically deleted in U20. `fretboard` supervises restart and public dev flow but cannot bypass runtime recovery or patch policy.
- Release graph - the declared editor-workbench cohort moves together in one exact-version `0.2` wave, initially `0.2.0` or a complete recovery patch wave; deleted and deferred packages remain historical `0.1` artifacts and are not republished as forwarding facades.
- External consumers - the current external plan's authoring and crate assumptions change, but its registry independence, platform, performance, upgrade, and governance evidence remain required.

### Alternative Approaches Considered

- Keep `AppUi` and add `RenderOnce` adapters - rejected because it preserves two authoring languages, host generics, and conversion macros while still failing to solve code ownership.
- Copy GPUI's `Global` and manual `init(cx)` model - rejected because GPUI's TypeId/Any globals and module-specific registries provide no scope, transaction, uninstall, teardown, or hotpatch lifetime proof.
- Hide dynamic Model semantics inside View or Resource - rejected because editor state needs explicit strong/weak identity and last-owner release, while Resource needs a narrower ambient scope contract. One visible `Entity<T>` is smaller and safer than an undocumented private handle layer.
- Adopt Dioxus VirtualDom as Fret's runtime - rejected because Fret's proven retained GPU mechanisms and editor-grade frame products are the asset; Subsecond is used only as a patch engine behind Fret's own lifecycle.
- Support only process restart - retained as the universal fallback, but insufficient as the sole goal because scoped state, transactional extensions, and deterministic code ownership are valuable even without hotpatch and enable a materially better native loop.
- Preserve every crate and change only modules - rejected for pure re-export facades and duplicated ownership, but retained as the default for support/domain crates with real target isolation or independent contracts.
- Perform one atomic repository-wide rename - rejected because the high fan-out surface would leave a long unbuildable branch and obscure behavior regressions; unpublished independent coexistence plus monotonic deletion preserves reviewability without creating a compatibility product.

---

## Implementation Units

### Unit Index

| U-ID | Unit | Primary files | Depends on |
| --- | --- | --- | --- |
| U1 | Freeze vNext contracts and active truth | `docs/adr/0334-*.md`, `STRATEGY.md`, architecture indexes | None |
| U2 | Lock baselines, package roles, and migration gates | `tools/check_surface_policy.py`, `tools/check_layering.py`, CI | U1 |
| U3 | Establish concrete runtime and epoch ownership | `crates/fret-runtime/src/`, `crates/fret-app/` | U1-U2 |
| U4 | Implement scoped Resources | `crates/fret-runtime/src/resource/` | U3 |
| U5 | Implement transactional Extensions | `crates/fret-runtime/src/extension/` | U3-U4 |
| U6 | Make Task and Subscription quiescent | `crates/fret-runtime/src/execution/`, `ecosystem/fret-executor/` | U3-U5 |
| U7 | Remove UiHost propagation and merge UI integration | `crates/fret-ui/`, `crates/fret-ui-app/` | U3-U6 |
| U8 | Land the sole View/RenderOnce/IntoElement path | `crates/fret-ui/src/element.rs`, `ecosystem/fret/` | U4-U7 |
| U9a | Close vNext retained-code authority and fail closed on legacy retention | `crates/fret-runtime/src/census.rs`, `crates/fret-ui/src/elements/`, `crates/fret-ui/src/publication.rs` | U7-U8 |
| U9c | Land placement-owned virtual windowing and close retained scan debt | UI virtual-window, identity/cache/observation, and subscription-index modules | U9a |
| U10a | Establish mode-neutral runtime recovery coordination | runtime safe-point/recovery modules and UI epoch integration | U3-U6, U9a |
| U12 | Establish the backend-neutral render contract | `crates/fret-render/`, `crates/fret-render-wgpu/` | U2, U9a |
| U13 | Establish the native host | `crates/fret-host-winit/` | U6, U10a, U12 |
| U11a | Establish supervised native restart | `crates/fretboard/`, `crates/fret-host-winit/` | U10a, U13 |
| U18 | Close normal FlatCompat by render class | `crates/fret-render-wgpu/src/` | U9a, U12 |
| U19 | Establish the web host and full-reload truth | `crates/fret-host-web/` | U6-U7, U10a, U12 |
| U14a | Establish one host-neutral headless/primitives vertical slice | `ecosystem/fret-ui-headless/`, `ecosystem/fret-ui-primitives/` | U8, U9a |
| U15a | Isolate and freeze the minimal facade, defaults, diagnostics, and test harness | `ecosystem/fret/`, `ecosystem/fret-diag-runtime/` | U5-U6, U8, U9a, U14a |
| U15b | Compose public native startup and supervised developer journey | `ecosystem/fret/`, `crates/fretboard/` | U11a, U13, U14a, U15a |
| U24a | Run early packaged native cold-author and Extension preflight | local registry fixtures and external workbench | U15b |
| U14b | Close native/web interaction-owner parity | headless/primitives/recipe interaction suites | U13, U14a, U19 |
| U15c | Compose public web startup and full-reload journey | `ecosystem/fret/`, `crates/fretboard/` | U14b, U15a, U19 |
| U16 | Migrate shared component and recipe consumers | component and recipe crates under `ecosystem/` | U14b, U15a, U24a |
| U21 | Migrate domain ecosystem waves | state/query/router/assets/docking/workspace/editor crates | U15a, U16, U24a |
| U22 | Migrate apps, scaffolds, gallery, and current docs | `apps/`, `crates/fretboard/src/scaffold/`, `docs/` | U15b, U15c, U16, U19, U21, U24a |
| U9b | Retire the generic element-state generation | `crates/fret-ui/src/elements/`, `crates/fret-runtime/src/application/legacy_element_state.rs`, migration-only gates | U9a, U9c, U16, U21-U22 |
| U25 | Produce trustworthy patch manifests | `crates/fretboard/src/hotpatch/`, build fixtures | U1-U2, U9a, U24a |
| U10b | Add the runtime-owned in-process patch coordinator | `crates/fret-runtime/src/live_code/` | U3-U6, U9a, U10a, U25 |
| U20 | Delete the old host stack and its aggregate dependents | old platform/runner/launch crates, bootstrap, and framework | U9b, U13, U19, U22 |
| U23 | Delete the old API generation and remaining crates | old runtime/UI/facade crates and migration-only gates | U9b, U9c, U18, U20-U22, U24a |
| U11b | Adapt Subsecond behind the final safety gate | `crates/fret-live-subsecond/`, `ecosystem/fret/` native-live profile | U9b, U10b, U11a, U13, U23, U25 |
| U24b | Validate the final packaged graph before publication | local registry final-graph, restart, reload, and live-code fixtures | U9b, U11b, U15b, U15c, U20, U23 |
| U17 | Publish coherent editor-workbench `0.2` V1 and hand off | release tooling and external workbench | U24b |

The Unit Index dependency graph is the execution and merge order. Detailed unit definitions keep
related live-code contracts adjacent for review, but U25 and U10b remain unschedulable until U24a
has passed; their physical position below does not put them on the mandatory host/recovery path.

### U1. Freeze vNext contracts and establish one active truth

- **Goal:** Make the vNext authoring, state, extension, code-lifetime, patch, and crate contracts authoritative before any Rust implementation starts.
- **Requirements:** R1-R35; F8; AE11, AE15, AE17.
- **Dependencies:** None.
- **Files:** Create the vNext owner ADRs beginning at `docs/adr/0334-public-authoring-and-element-lowering-v2.md`. Modify `STRATEGY.md`, `README.md`, `docs/README.md`, `docs/architecture.md`, `docs/golden-architecture.md`, `docs/dependency-policy.md`, `docs/repo-structure.md`, `docs/crate-usage-guide.md`, `docs/ui-closure-map.md`, `docs/adr/README.md`, `docs/adr/IMPLEMENTATION_ALIGNMENT.md`, `docs/repo-ref.md`, this plan, and `docs/plans/2026-07-12-001-refactor-external-workbench-validation-plan.md`. Delete superseded execution plans after this plan absorbs their unique conclusions. Create or update the ADR supersession and downstream coherence gates under `tools/`.
- **Approach:** Record 0334-0344 as `Accepted (vNext contract freeze)` with current alignment evidence. Supersede the old Plugin, Model/Global, authoring, UiHost, runner reset, app-driver, ecosystem installer, and crate-topology decisions rather than layering amendments over contradictory doctrines. Amend retained mechanism ADRs only where their core algorithm remains valid. Rebase the external validation plan so its first formal consumer version is vNext and its old authoring/crate stop lines no longer block this plan.
- **ADR supersession set:** Supersede 0016, 0031, 0037, 0039, 0051, 0052, 0074, 0085, 0086, 0090, 0092, 0105, 0110, 0111, 0154, 0187, 0213, 0223, 0269, 0308, and 0319. Carry their still-valid invariants into 0334-0344 or the amended owner ADR rather than leaving two active truths.
- **ADR amendment set:** Amend 0001, 0004, 0005, 0013, 0028, 0034, 0065, 0066, 0077, 0106, 0109, 0112, 0132, 0141, 0159, 0160, 0165, 0176, 0177, 0178, 0184, 0212, 0224, 0312, 0326, 0327, and 0330. The amendment pass must also scan all active ADR references to retired names and classify each as current contract text, historical context, or a superseded link.
- **Patterns to follow:** ADR numbering and status conventions in `docs/adr/README.md`; alignment evidence format in `docs/adr/IMPLEMENTATION_ALIGNMENT.md`; contract maps in `docs/golden-architecture.md` and `docs/ui-closure-map.md`.
- **Test scenarios:**
  1. Every new ADR declares its unique owner boundary, `Supersedes` links, contract-freeze status, and `Not implemented` alignment without citing this plan as implementation evidence.
  2. Every superseded ADR points back to its replacement, and the active-decision check fails a missing or one-way supersession edge.
  3. Current architecture, strategy, closure map, README, and external plan cannot simultaneously teach an old and vNext canonical surface; superseded ADR/workstream evidence remains historical and is not rewritten mechanically.
  4. The ADR set distinguishes pre-close staged Extension rollback, post-close controlled restart, and post-apply irreversible patch failure, and assigns safe-point/census primitives to 0336 rather than duplicating them in 0337.
  5. `docs/repo-ref.md` records the actual pinned Zed and Dioxus SHAs or restores the checkouts to the documented pins before using them as normative research evidence.
  6. The standalone downstream coherence matrix proves RenderOnce-only composition, primitives, a custom advanced IntoElement, and intentional overlap diagnostics before ADR 0334 changes from Proposed to Accepted.
- **Verification:** ADR numbering, supersession, and downstream trait-coherence checks pass; superseded implementation plans are absent from the live plan set and remain recoverable through Git/wiki history; the alignment index has exactly one active owner for each vNext hard contract.

### U2. Lock package roles, behavior evidence, and migration gates

- **Goal:** Turn the target topology, old-surface retirement, and already-proven runtime behavior into ordinary PR gates before broad migration.
- **Requirements:** R23-R29, R33-R35; F8; AE10-AE11, AE15, AE17.
- **Dependencies:** U1.
- **Files:** Modify `tools/check_surface_policy.py`, `tools/test_legacy_surface_policy.py`, `tools/check_layering.py`, `tools/test_check_layering.py`, `tools/check_consumption_profiles.py`, `tools/pre_release.py`, `.github/workflows/consistency-checks.yml`, `.github/workflows/ci.yml`, and workspace package manifests. Create `tools/check_vnext_topology.py`, `tools/test_check_vnext_topology.py`, `tools/vnext/package_disposition.toml`, `tools/vnext/live_code_latency_baseline.toml`, and `tools/vnext/live_code_state_retention.toml`. Modify `ecosystem/fret/tests/backend_free_app_authoring_profile.rs`, `ecosystem/fret/tests/surface_policy/render_authoring_capability_surface.rs`, and `ecosystem/fret/src/authoring_surface_policy_tests.rs` as each replacement becomes available.
- **Approach:** Add a package-role matrix to package metadata and make layering validation role-driven instead of relying on a few hard-coded crate exceptions. Record every current package as retain, merge-into, rename-to, delete, app-only, or deferred ecosystem. `deferred-ecosystem` is a temporary product-scope classification, not permission to keep a broken legacy island: by U23 each such package must either have been explicitly reclassified as a vNext owner or changed to delete and removed from active source. Behavior, fixtures, pixel outcomes, and performance budgets remain owned and executed by their implementing crates through normal workspace tests; test-name sentinels, source hashes, global test counts, copied thresholds, and replay generators are not contracts. Keep comparative scorecards and live-code measurement-tool tests in a manual, scheduled, or research-path-scoped workflow, outside unrelated PR and release gates until they become supported product contracts. Add the temporary legacy-surface inventory and its focused tests to normal PR CI. During coexistence, reject aggregate `(package root, retired rule)` growth against an immutable comparison commit and require each migrated root to reach zero; historical workstreams do not participate. Do not flip final compile-fail assertions until the corresponding migration wave is complete.
- **Execution note:** Characterize and freeze existing behavior before changing ownership. Do not rewrite expected outputs to make a topology change pass.
- **Patterns to follow:** Focused negative fixtures in `tools/test_legacy_surface_policy.py`; profile dependency checks in `tools/check_consumption_profiles.py`; retained pressure gates in `crates/fret-diag/src/stats/retained_pressure_gates.rs`; identity and topology oracles in `crates/fret-ui/src/tree/tests/identity_stress.rs` and `crates/fret-ui/src/tree/tests/dispatch_snapshot_cache.rs`.
- **Test scenarios:**
  1. A fixture adding an old authoring, Global, Plugin, installer, driver, UiHost, or compatibility-crate name in a migrated root fails; the historical-doc fixture remains allowed.
  2. A package with a portable role that gains `winit`, `wgpu`, `web-sys`, a platform SDK, Subsecond, diagnostics runtime, or an ecosystem recipe fails with a dependency path.
  3. A package marked delete still referenced by a manifest, feature alias, CI package list, scaffold, current doc, release config, or live source fails the topology gate.
  4. Behavior or budget changes fail the owning crate's Rust, fixture, pixel, conformance, or performance gate and require the applicable behavior decision rather than a source-hash or test-name refresh.
  5. PR CI runs both `check_surface_policy.py` and `test_legacy_surface_policy.py`; a deliberately invalid fixture fails before pre-release.
  6. Apps excluded from `default-members` remain explicit CI targets, so a green core/ecosystem run cannot hide gallery/examples breakage.
  7. The public supervised restart loop has a same-machine save-to-first-frame baseline, and the retention matrix classifies unsaved data, drafts, Window/Workspace attachment, focus, selection, scroll, overlays, hover, press, and animation state before Subsecond work begins.
- **Verification:** Domain-owned behavior gates pass on the pre-refactor tree; every package has a role/disposition; aggregate old-surface debt cannot grow after U8 begins; CI covers migration inventory, compile, package-role, app, and mechanism evidence separately.

### U3. Merge the application container into runtime and establish epoch ownership

- **Goal:** Give Fret one concrete runtime owner for application state and introduce the identity, registry, lease, and census primitives required by every later slice.
- **Requirements:** R2, R14-R18, R23-R24, R27; F1, F5-F6, F10; AE6-AE8, AE11, AE13.
- **Dependencies:** U1-U2.
- **Files:** Create `crates/fret-runtime/src/application.rs`, `crates/fret-runtime/src/entity.rs`, `crates/fret-runtime/src/owner.rs`, `crates/fret-runtime/src/code_epoch.rs`, `crates/fret-runtime/src/code_registry.rs`, `crates/fret-runtime/src/handler.rs`, and `crates/fret-runtime/src/census.rs`. Modify `crates/fret-runtime/src/lib.rs`, `crates/fret-runtime/Cargo.toml`, `crates/fret-runtime/src/commands.rs`, and `crates/fret-runtime/src/effect.rs`. Reuse behavior from `crates/fret-app/src/app.rs`, `crates/fret-runtime/src/model/`, and current owning modules without making the new runtime depend on `fret-app`. Create `crates/fret-runtime/tests/entity_lifecycle.rs`, `crates/fret-runtime/tests/code_epoch_ownership.rs`, `crates/fret-runtime/tests/handler_registry.rs`, and `crates/fret-runtime/tests/application_lifecycle.rs`.
- **Approach:** Make `fret-runtime` the sole vNext application/runtime container while leaving the unpublished old `fret-app` implementation independent until consumer waves reach zero. Introduce `Entity<T>` strong/weak handles, last-strong-release, per-entity observation, generational owner/epoch identities, scoped owner states, leases for active code calls, an epoch-owned Handler registry, and a census by owner, epoch, and carrier category. Do not re-export, forward, or add consumers to the old Model/Global path.
- **Patterns to follow:** Generational identity in `crates/fret-ui/src/tree/identity.rs`; owner-first boundary records in `crates/fret-ui/src/tree/view_boundary.rs`; current application behavior in `crates/fret-app/src/app.rs` as characterization rather than target API.
- **Test scenarios:**
  1. Owner creation, close, generation reuse, and stale handle lookup cannot resolve a newly allocated owner occupying the same slot.
  2. Entering a user handler increments the active-code census and unwind/panic decrements it exactly once; owner/category diagnostics name any leak.
  3. A queued event carrying an old HandlerId after owner replacement resolves stale and cannot call the new handler in the reused registry slot.
  4. Closing an owner rejects new handler registration and new user-code entry while allowing ordered teardown code under the old epoch.
  5. Two Entity values of the same T retain independent identity; strong/weak upgrade, per-entity observation, targeted update, last-strong-release, and stale generation behavior preserve current Model capabilities without Model API.
  6. A canary lease intentionally left active prevents an epoch-zero result and identifies its owner and carrier rather than reporting a false zero.
  7. The old `fret-app` remains dependency-isolated and gains no new use while vNext application behavior tests pass from `fret-runtime`; physical deletion is reserved for U23.
- **Verification:** `fret-runtime` is the only vNext application container; Entity/owner/epoch/handler/census tests cover normal, stale, weak/release, unwind, close, and leak paths; no backend or old-app dependency enters runtime.

### U4. Implement scoped Resources and remove TypeId from durable identity

- **Goal:** Replace ambient Global and shared Model semantics with one scoped, observable, stable-identity Resource system that can safely migrate across code epochs.
- **Requirements:** R5, R7-R10, R14, R18; F1, F3, F6; AE3, AE7.
- **Dependencies:** U3.
- **Files:** Create `crates/fret-runtime/src/resource/mod.rs`, `crates/fret-runtime/src/resource/id.rs`, `crates/fret-runtime/src/resource/scope.rs`, `crates/fret-runtime/src/resource/store.rs`, `crates/fret-runtime/src/resource/observe.rs`, `crates/fret-runtime/src/resource/snapshot.rs`, and `crates/fret-runtime/src/resource/migration.rs`. Modify `crates/fret-runtime/src/application.rs`, `crates/fret-runtime/src/code_registry.rs`, and `crates/fret-runtime/src/lib.rs`. Create `crates/fret-runtime/tests/resource_scopes.rs`, `crates/fret-runtime/tests/resource_observation.rs`, and `crates/fret-runtime/tests/resource_epoch_migration.rs`.
- **Approach:** Model App, Workspace, and Window as distinct generational scope kinds with an explicit Window-to-Workspace attachment edge and deterministic lookup order. A scope slot owns one provider for a stable Resource key; dynamic independent object identity belongs to Entity rather than widening Resource into another Model. Required lookup never inserts `Default`; optional lookup is explicit. Snapshot output is a kernel-owned versioned envelope with no user type, vtable, callback, or drop glue. Serialize under the old epoch, drop the old typed value, prove census zero, and restore through new-epoch code.
- **Patterns to follow:** Window-scoped identity discipline in `crates/fret-ui/src/tree/view_boundary.rs`; explicit revisions/observation behavior currently spread across `crates/fret-app/src/app.rs` and `crates/fret-ui/src/tree/observation.rs`; stable wire-version practices in `crates/fret-runtime/tests/wire_fixtures.rs`.
- **Test scenarios:**
  1. App, two Workspaces, and multiple Windows provide the same Resource type without collision; exact-scope handles remain distinct and nearest-scope lookup follows the declared chain.
  2. A tear-out Window retains its Workspace provider, then explicit detach falls back to App and invalidates only consumers whose resolved slot changed.
  3. Closing a Window destroys only its Resources and subscriptions; closing a Workspace either closes or explicitly detaches every child Window before its descendants-first scope census reaches zero.
  4. A View shadowed by a Window Resource does not rebuild when the App provider changes; inserting and removing the override each produce one re-resolution notification.
  5. Reentrant update of the same Resource fails without changing value or revision in debug and release; a completed update publishes one revision and one notification.
  6. A simulated epoch changes the local TypeId while preserving ResourceId; the old value snapshots to code-free data, drops before epoch change, and the new schema restores it.
  7. Snapshot or migration failure follows the caller's phase semantics: same-epoch transaction leaves live state unchanged, while post-`Closing` live-code restoration requests restart.
- **Verification:** No retained/snapshot/wire identity depends on TypeId; all scope, observation, teardown, conflict, and migration tests pass; current runtime code has a single Resource owner and diagnostic vocabulary.

### U5. Implement transactional Extensions and ExtensionPoints

- **Goal:** Replace Plugin, installer, setup closure, and ad hoc registry initialization with an attributable contribution graph that can install, replace, and uninstall atomically.
- **Requirements:** R11-R13, R18, R23; F4, F6; AE4-AE5, AE7.
- **Dependencies:** U3-U4.
- **Files:** Create `crates/fret-runtime/src/extension/mod.rs`, `crates/fret-runtime/src/extension/id.rs`, `crates/fret-runtime/src/extension/manifest.rs`, `crates/fret-runtime/src/extension/registrar.rs`, `crates/fret-runtime/src/extension/transaction.rs`, `crates/fret-runtime/src/extension/point.rs`, and `crates/fret-runtime/src/extension/ledger.rs`. Modify `crates/fret-runtime/src/commands.rs`, `crates/fret-runtime/src/keymap/`, `crates/fret-runtime/src/menu/`, and `crates/fret-runtime/src/application.rs`. Create `crates/fret-runtime/tests/extension_transactions.rs`, `crates/fret-runtime/tests/extension_replacement.rs`, and `crates/fret-runtime/tests/extension_dependency_teardown.rs`.
- **Approach:** The registrar records inert contribution descriptions into staging storage; it cannot access the live application, spawn, subscribe, or publish callbacks. Validate identity, dependency DAG, scope, exclusive conflicts, override layers, ExtensionPoint order, and complete ownership before a safe point. Replacement keeps the old version active through validation, closes its entry gate, cancels/detaches and acknowledges old work, then performs an allocation-free/infallible contribution-snapshot swap and opens the new owner. A close/quiesce/drop failure leaves the registry snapshot unchanged but requests restart because cancelled work cannot be revived. External activation begins afterward as owner-bound Tasks; in-process live-code reinstall follows U10b's stronger post-apply policy.
- **Patterns to follow:** Typed command metadata in `crates/fret-runtime/src/commands.rs`; deterministic menu/keymap application; dependency/topology validation patterns in release tooling. Do not copy `crates/fret-app/src/plugins.rs` ordering or `app_mut()` escape hatch.
- **Test scenarios:**
  1. Installing A and B in one batch where B conflicts, lacks a dependency, or panics during staging leaves live Resources, commands, menus, handlers, tasks, and all revisions byte-for-byte equivalent to the pre-stage fingerprint.
  2. Duplicate ExtensionId returns an explicit error and does not change ledger or Resource revisions.
  3. An undeclared exclusive override fails the batch; an explicit override commits once and uninstall restores the previous provider exactly.
  4. Replacing A v1 with v2 exposes no missing interval; v2 prepare/validate failure leaves v1 intact; successful close/quiesce precedes one infallible snapshot swap and only then starts v2 external work.
  5. Removing A while B depends on it fails with B named; cascade closes and quiesces B then A before unregistering contributions and returns the registry fingerprint to its initial value.
  6. Multiple ExtensionPoint providers have stable ordering independent of HashMap iteration and remove only the departing owner's entries.
  7. Static/source gates prove the registrar exposes no mutable application, raw Global/Model store, direct registry mutation, or untracked callback installation.
  8. Replacement/uninstall quiescence timeout, external detach error, or drop panic before the swap leaves the registry fingerprint unchanged, opens no new owner, and emits a controlled restart reason rather than a rollback-success claim.
- **Verification:** Stage/validation failure is reversible; destructive owner-close failure restarts; the prevalidated snapshot swap is atomic and infallible; successful replace/uninstall leaves no owner residue and no Extension API bypasses staging.

### U6. Make Task, Subscription, and runtime completions owner-bound and quiescent

- **Goal:** Replace fire-and-forget user work with a portable lifecycle that can cancel, acknowledge completion, reject stale outputs, and prove patch-domain quiescence.
- **Requirements:** R14, R17-R20; F5-F7; AE6, AE8-AE9.
- **Dependencies:** U3-U5.
- **Files:** Modify `crates/fret-runtime/src/execution.rs` and create `crates/fret-runtime/src/task.rs`, `crates/fret-runtime/src/subscription.rs`, `crates/fret-runtime/src/origin.rs`, and `crates/fret-runtime/src/task_group.rs`. Modify `ecosystem/fret-executor/src/lib.rs`, `ecosystem/fret-query/src/lib.rs`, and portable effect/timer/completion envelopes. Create `crates/fret-runtime/tests/task_lifecycle.rs`, `crates/fret-runtime/tests/subscription_lifecycle.rs`, `crates/fret-runtime/tests/stale_completion.rs`, and `ecosystem/fret-executor/tests/quiescence.rs`.
- **Approach:** Task and Subscription handles register under an owner TaskGroup, inherit epoch, expose cancellation, and report an acknowledged terminal state. Closing first rejects spawn and callback entry, then cancels, detaches external sources, drains or discards origin-tagged output, and waits without blocking the UI on work that requires UI progress. Remove patchable-owner `detach`; reserve runtime-permanent execution for data/code entirely outside the patch domain. Target hosts implement join/wake mechanics later in U13 against this portable contract.
- **Execution note:** Add cancellation/race characterization before replacing executor internals. A cancel token alone is not proof of quiescence.
- **Patterns to follow:** Generation rejection in `crates/fret-launch/src/runner/desktop/runner/dispatcher.rs` as a partial guard; inbox main-thread apply discipline in `crates/fret-runtime/src/execution.rs`; strengthen both with owned handles and acknowledgements.
- **Test scenarios:**
  1. Queued but not started work is cancelled without invocation and acknowledges terminal state.
  2. A running cooperative task observes cancellation, runs its old-epoch destructor before closure completes, joins, and leaves task census zero.
  3. Completion racing cancellation cannot enqueue a callback after the owner closes; an already queued result is rejected by origin at ingress.
  4. A non-cooperative task exceeds the configured deadline, patch-engine call count remains zero, and the restart reason identifies owner/task rather than hanging the UI thread.
  5. A Subscription closes while its external source is invoking; teardown waits for the callback lease, unregisters the source, and a later wake cannot enter old code.
  6. An uncancellable clipboard/file operation may finish in the OS, but its stale completion cannot reach a new-epoch handler with a reused token.
  7. Downstream compile fixtures reject `detach()` for patchable owners, while runtime/executor behavior tests prove that submitted work retains its join/quiescence accounting through every terminal path.
- **Verification:** TaskGroup counts reach zero or produce a bounded restart outcome; all ingress paths enforce origin; executor/query behavior remains portable; no patchable user work can escape ownership.

### U7. Remove UiHost generic propagation and merge the integrated UI boundary

- **Goal:** Make `fret-ui` depend on one concrete portable runtime with narrow platform/render ports, and delete the old bridge package as soon as its complete reverse-dependency ledger reaches zero.
- **Requirements:** R1-R2, R14-R16, R23-R25; F1, F8; AE10-AE11.
- **Dependencies:** U3-U6.
- **Files:** Remove `UiHost` from the vNext path after migrating its remaining capabilities into concrete runtime services. Modify `crates/fret-ui/Cargo.toml`, `crates/fret-ui/src/lib.rs`, `crates/fret-ui/src/tree/mod.rs`, `crates/fret-ui/src/elements/mod.rs`, `crates/fret-ui/src/elements/cx.rs`, `crates/fret-ui/src/element.rs`, and host-generic retained/declarative modules. Move the vNext accessibility action behavior from `crates/fret-ui-app/src/accessibility_actions.rs` into `crates/fret-ui/src/accessibility/actions.rs` without forwarding it back. Create `crates/fret-ui/tests/runtime_integration.rs`, `crates/fret-ui/tests/portable_boundary.rs`, and `crates/fret-ui/tests/accessibility_action_convergence.rs`; remove `fret-ui-app` once the complete reverse-dependency ledger reaches zero rather than preserving an empty bridge for U23.
- **Approach:** Remove `UiTree<H>`, `ElementContext<H>`, and service-trait propagation from UI types. `fret-runtime` owns application/services; `fret-platform` and `fret-render` expose narrow ports consumed at explicit integration points. This chooses a coherent runtime instead of asking every embedder to reimplement globals, models, commands, effects, time, and drag. Preserve embedding through host/renderer ports and explicit event/frame entry points, not a replaceable application container.
- **Execution note:** Change ownership and generic shape under characterization coverage; do not combine this unit with new interaction policy or layout behavior.
- **Patterns to follow:** Portable value boundaries already in `fret-runtime`; mechanism/policy rule in ADR 0066; accessibility convergence behavior from `crates/fret-ui-app/src/accessibility_actions.rs`.
- **Test scenarios:**
  1. Native-free and renderer-free compile profiles instantiate the UI/runtime boundary without `winit`, `wgpu`, `web-sys`, platform SDK, recipe, diagnostics, or Subsecond dependencies.
  2. Event, command, effect, timer, drag, and observation paths preserve their existing output while using concrete runtime services.
  3. Accessibility actions converge through the moved owner with the same focus, value, invoke, and stale-node outcomes as before.
  4. Downstream compile fixtures cannot import `UiHost` or its retired action-host surface; concrete runtime integration and Cargo metadata/layering gates reject host-generic or platform-specific ownership returning to `fret-ui`.
  5. The vNext graph has zero `fret-ui-app` dependencies, the removed package has no workspace path or consumer, and no accessibility action behavior or semantics path disappears.
  6. Existing layout, focus, dispatch, semantics, transform, paint-cache, and view-cache suites pass without expected-output changes.
- **Verification:** vNext UI/runtime compilation no longer multiplies over a host generic; portable profiles remain backend-free; the bridge package is absent after zero-consumer proof; behavior oracles are unchanged.

### U8. Land the sole Entity/View, RenderOnce, and IntoElement authoring path

- **Goal:** Make the 12 taught control-plane nouns a complete, ergonomic API and prove that stateful Entity/Views and stateless components lower through one child contract.
- **Requirements:** R1-R6, R17, R29; F1-F3, F5, F10; AE1-AE3, AE13.
- **Dependencies:** U4-U7.
- **Execution note:** U8 owns the compiler-backed authoring and lowering contract, not the cold-author verdict or the final exact root export set. Its fixtures make the Entity/View, RenderOnce, capability, publication, twelve-noun availability, and representative raw-integration exclusion evidence reproducible inputs to R29. U15a removes the frozen 0.1 root aliases and dependencies, then freezes the exact vNext-only facade/test corpus; U24a evaluates the packaged TestApp/native/Extension slice, and U24b closes AE14 against the final native/web graph. U8 completion therefore cannot depend on facade deletion or either package gate and cannot claim AE14.
- **Files:** Create `crates/fret-ui/src/view.rs`, `crates/fret-ui/src/component.rs`, `crates/fret-ui/src/authoring.rs`, `crates/fret-ui/src/window_subscription.rs`, and an internal frame-local lowering carrier module. Modify `crates/fret-ui/src/element.rs`, `crates/fret-ui/src/elements/cx.rs`, `crates/fret-ui/src/elements/runtime.rs`, `crates/fret-ui/src/lib.rs`, `crates/fret-runtime/src/{application,execution,owner,window_publication}.rs`, private Window-publication modules, `crates/fret-runtime/src/resource/application.rs`, `ecosystem/fret-executor/src/lib.rs`, `ecosystem/fret/src/lib.rs`, `ecosystem/fret/src/app/prelude.rs`, `ecosystem/fret/src/component/prelude.rs`, and `ecosystem/fret/src/view/`. Create `crates/fret-ui/tests/render_once_into_element.rs`, `crates/fret-ui/tests/view_authoring.rs`, `crates/fret-ui/tests/component_capabilities.rs`, `crates/fret-ui/tests/component_resource_observation.rs`, `crates/fret-ui/tests/fragment_roots.rs`, `crates/fret-ui/tests/view_subscription_publication.rs`, and `ecosystem/fret/tests/vnext_authoring_profile.rs`; extend crate-internal Window-publication lifecycle tests rather than exposing raw placement origins for an external fixture. Create only narrow native-focus and web-document-visibility source tracers in `crates/fret-host-winit/` and `crates/fret-host-web/` to prove the U8 adapter contract against the future U13/U19 owners; do not treat those tracers as completion of either host.
- **Approach:** Prefer the U1-proven blanket `IntoElement` implementation for every `RenderOnce` type and use an internal carrier until frame lowering; if coherence disproves the literal blanket, use only the pre-approved invisible carrier while preserving identical direct child call sites. Direct primitive/advanced types use the advanced lane without author IDs. `Entity<V: View>` is cloneable child input and owns stable normal-lifetime identity; View fields store child Entities explicitly. `ViewCx` records Entity/Resource observations, builds owner-bound listeners, and declares stable-keyed placement-local Window subscriptions without registering an external source during render; later callbacks and post-commit subscription activation receive fixed-scope `UpdateCx<V>`. Each pending listener reserves an opaque compact site coordinate from a counter shared by every render attempt in the detached Window candidate. Runtime installation is canonicalized by site, and preparation plus UI sealing join callbacks to advertisements by that exact coordinate and fail closed on duplicate, missing, or extra sites; handler kind, declaration order, vector position, registry slot, and traversal order are never association keys. Sealing strips the coordinate before publication, so retained bindings do not carry it. The coordinate is private transaction metadata, not another author-facing noun or a stable identity across Window publications; pending handlers validate render-attempt ownership separately. Ordinary work started imperatively from `UpdateCx` remains Entity-owned and survives a Window move until its handle or Entity owner closes. A declaration's identity is exactly `(placement, key)`; reuse separately requires exact equality of the complete code-free source descriptor, including its `Send` or thread-affine `Local` driver lane. The descriptor fingerprint is diagnostic only. The same identity and equal descriptor reuse the external registration while atomically replacing the publication-local callback binding; a changed descriptor replaces the source, and a new placement always creates a new binding. Retirement makes old ingress stale before cancellation/unregister quiescence. The post-commit swap retains the exclusive `Application` borrow until activation and retirement finish, preventing a competing publication from overtaking prepared sources. Every new source reserves its declared executor lane before any activator runs; partial mixed-lane reservation abandons all acquired permits. Activation follows one prepared `(placement stable rank, stable key)` order independent of declaration/container iteration. Post-commit activation failure never rolls the head back: source state and its reverse index become cancellation-reachable before owner reaping, the binding stays unreachable, every unstarted source is removed, and a sticky restart is requested. Platform-Window lookup failure aborts all prepared sources first, while a source-free publication completes without that lookup. The UI result explicitly distinguishes pre-commit failure from a committed publication whose activation requires restart. The unsafe adapter protocol remains namespaced and owns descriptor completeness, canonical payload decoding, submit-driver-before-ingress ordering, cancellation fencing against synchronous driver drop, and descriptor-identity retention through physical unregister; ordinary View authors consume safe source values and never receive raw receivers, permits, scope, origin, or publication coordinates. Nested `ComponentCx` Resource reads aggregate into the enclosing Entity render transaction. Multiple roots require an explicit fragment constructor.
- **Execution note:** Start with compile tests that prove the blanket implementation and orphan/coherence behavior before migrating hundreds of component call sites. If the blanket cannot satisfy the declared downstream cases, stop and revise ADR 0334 rather than silently requiring a derive.
- **Patterns to follow:** GPUI's single `IntoElement` child surface in `repo-ref/zed/crates/gpui/src/element.rs`, but not its raw `Window/App` context or dyn retained carrier; current concrete `AnyElement` IR and stable identity rules in `fret-ui`.
- **Test scenarios:**
  1. Covers AE1. A downstream crate implements only `RenderOnce` and passes the value to `.child` and `.children`; it lowers once with no derive, user adapter trait, host generic, ID, or raw context under the U1-approved strategy.
  2. A direct advanced element still implements `IntoElement`; attempts to implement both authoring lanes produce the documented coherence error rather than ambiguous lowering.
  3. Covers AE2. A View with two roots fails without a fragment and mounts both with explicit keyed fragment children; no code path selects only the first element.
  4. `ComponentCx` compile-fail fixtures reject mutable application access, persistent local state, Task/Subscription spawn, Extension mutation, renderer/platform access, and raw ElementContext.
  5. A View listener mutates Entity/View fields and a scoped Resource only through `UpdateCx<V>`, coalesces invalidation, and never exposes a borrow across the callback. Two same-kind listeners remain attached to their exact UI sites when runtime installation order is reversed; distinct placement-local Subscription callbacks likewise cannot cross when keys or kinds match.
  6. Covers AE13. A parent stores two child Entities, embeds clones directly, updates one, tears one out to another Window, drops strong owners, and observes exact weak/release and Window Resource rebinding behavior.
  7. Direct and nested RenderOnce components reading available App/Workspace/Window Resources record against the enclosing Entity transaction; slot/revision changes target that Entity, while stale-owner reads cannot resurrect it. Create `crates/fret-ui/tests/component_resource_observation.rs` for this matrix. Required-missing candidate interest and retry are owned solely by U9a under R9.
  8. In one code epoch, moving an Entity/View between Windows preserves normal identity/state and re-resolves Window Resources. Each Window placement has an independent stable-keyed Subscription binding: the target creates a new binding, the source binding becomes unreachable at the source head swap, and retirement cancels/unregisters it without changing the target binding. A candidate never activates an external source; the same `(placement, key)` identity plus an exactly equal complete descriptor reuses one registration with the new callback binding; the same key/descriptor on another placement creates a distinct source; a changed descriptor replaces it; duplicate keys fail prepare. A compile-fail case proves a live post-commit swap prevents a competing publication. Reversed placement/attempt/declaration input still activates in stable placement/key order. Partial executor reservation activates zero sources and abandons acquired permits; a middle activation failure cleans every unstarted source and permit. Activation, platform-Window resolution, or owner-reap failure keeps the committed head, returns its publication coordinate, rejects ingress, leaves every started source cancellation-reachable, removes every prepared source that never started, and requests sticky restart. A source-free unbound Window does not request restart. Window Resource teardown waits for unregister/callback acknowledgement. Structural epoch rebuild is not an U8 acceptance claim; U10b recreates every typed Entity and restores only explicit Resource data plus the R34 code-free interaction snapshot.
  9. A downstream crate can import all twelve taught control-plane nouns from the root while representative weak handles, low-level Element contracts, raw source machinery, and Window UI integration stay outside that ordinary vNext vocabulary. U15a alone owns removal of the frozen 0.1 root aliases and the exact final root/export profile.
- **Verification:** The positive downstream authoring profile uses only vNext; RenderOnce has real production implementations; no default example needs conversion macros or raw runtime; the context capability matrix and representative ordinary-vocabulary exclusions are enforced by compile tests. Exact vNext-only facade closure remains U15a acceptance evidence.

### U9a. Close vNext retained-code authority and fail closed on legacy retention

- **Goal:** Make the vNext publication path code-free across frames and ensure that every remaining legacy retained-code path blocks old-epoch zero instead of allowing a false live-code safe point.
- **Requirements:** R9-R13, R14-R16, R34; F4, F6-F7; AE4-AE9, AE15. U9b owns the final repository-wide removal needed to complete R15 for the old authoring generation; U9c owns retained-tree scan and ready-queue performance closure.
- **Dependencies:** U7-U8.
- **Files:** Modify `crates/fret-runtime/src/census.rs`, `crates/fret-runtime/src/application.rs`, `crates/fret-runtime/src/resource/{application,snapshot}.rs`, `crates/fret-runtime/src/extension/{activation,manifest}.rs`, sibling UI integration hooks, `crates/fret-ui/src/action.rs`, `crates/fret-ui/src/elements/runtime.rs`, `crates/fret-ui/src/elements/cx.rs`, `crates/fret-ui/src/declarative/mount.rs`, `crates/fret-ui/src/publication.rs`, `crates/fret-ui/src/tree/view_boundary.rs`, and frame-product modules. Create a kernel-owned interaction snapshot module for stable focus/selection/scroll/window-attachment and semantics-proxy IDs. Define a sealed `fret-ui` epoch participant driven only by runtime-issued single-use phase capabilities; it captures the code-free interaction snapshot, prepares all Window teardown, acknowledges reverse destruction/blockers, and reconstructs/publishes one new head after apply without becoming a public noun. Keep `tools/check_u9_retained_state_debt.py` only as a shrinking migration counter until U9b deletes it. Create `crates/fret-ui/src/declarative/tests/code_free_retention.rs` and `crates/fret-ui/tests/interaction_epoch_snapshot.rs`; extend focused dispatch, Window-publication, Resource, and Extension activation tests.
- **Approach:** Replace vNext retained callbacks with generational HandlerIds in the runtime registry and exact Window/publication/placement membership. Move advanced element code into counted frame-local carriers, and let retained caches and boundary products accept only sealed DTOs, stable IDs, and exhaustive kernel membership. Every current-head layout, dispatch, accessibility, semantics, and command-snapshot path receives one stack-borrowed, runtime-issued phase capability for the exact Window publication product. The capability is never boxed, stored, or implemented by installing/swapping a product through `Application` global state; nested phases are ordinary reborrows. Until U9b reaches consumer zero, legacy `UiTree` wrappers are migration-only entrypoints and may not become normal vNext ingress or gain new callers; U9b deletes that adapter boundary and the fallback phase variant together. A missing required Resource records a code-free candidate interest so a later provider installation invalidates only the failed placement and retries it without replacing the current Window head. Patch-time Resource snapshots are non-Clone, single-consumption, batch-owned tokens rather than replayable slot values. A public Extension subscription contribution either has its production activation path or is removed from the public vocabulary; replacement declares migrate, reset, or reject before it crosses the destructive owner-close boundary. Any still-live `LegacyTypedValue`, legacy callback hook, external `WindowUiPublication` state, or frozen `ElementRuntime` Window must have an explicit runtime-visible blocker until successful teardown; Window close must remove its retained state. The sealed epoch participant performs reversible snapshot/prepare before `Closing`, all-Window reverse teardown and acknowledgement during `Closing`, blocker retention on failure, and post-apply reconstruction plus atomic head publication. Do not convert the old `(element, TypeId) -> Any` doctrine into `(element, TypeId) -> EntityId`: that would preserve a second implicit component lifecycle and is prohibited.
- **Execution note:** U9a is the prerequisite for U10a recovery coordination and later U10b patch testing, not permission to enable production in-process patching. While U9b remains open, the supported native developer path is supervised restart and any legacy-retention blocker makes a patch candidate restart-only or prevents apply. The former retention parser, type graph, policy ledger, and synthetic Rust-language tests remain deleted. The temporary debt check recognizes no Rust syntax and proves neither ownership nor safety; correctness belongs to visibility, sealed types, exhaustive enums, typed IDs, behavior tests, and runtime accounting.
- **Patterns to follow:** Runtime Window handler publication and stale-generation rejection; live topology index in `crates/fret-ui/src/tree/identity.rs`; boundary epoch freshness in `crates/fret-ui/src/tree/view_boundary.rs`; existing retained-pressure counters in `crates/fret-diag/src/stats/retained_pressure_gates.rs`.
- **Test scenarios:**
  1. Real pointer dispatch resolves exactly one handler from the current Window publication. Replacing the publication with the same element identity makes the old binding stale, keeps one current `CodeRegistry` carrier, and removing or closing the publication returns to baseline.
  2. A cache-hit accessibility action reuses a code-free handler binding ID, invokes only the current publication handler, and rejects an old semantics request after replacement without retaining the old closure.
  3. A live legacy generic state, callback hook, queued work item, external publication, or frozen Window state prevents `check_epoch_empty` from returning zero. Successful Window/publication close releases its blocker; destructor or accounting failure leaves a named blocker, poisons the owner, and requests supervised restart.
  4. General Entity, Resource, handler, and frame-carrier teardown unregisters active execution without running an owner reaper while a captured primary panic is live; first-fault arbitration is consistent across carrier categories.
  5. Frame-local advanced elements are dropped after paint/present and arena clear; a patch arriving during render waits until every carrier lease releases.
  6. An ordinary Entity update and a Resource-driven republication preserve eligible focus, kernel text selection, nested scroll, attachment, and framework-owned semantics proxy through the same atomic interaction patch; hover/press/capture/animation follow the declared reset policy.
  7. The interaction snapshot contains only stable kernel data; it applies the ordered focus fallback without crossing modal/inert boundaries, classifies selection by its final owner, never serializes overlay callbacks or typed View state, and makes active IME preedit defer the candidate until an explicit host commit/cancel outcome.
  8. A structural epoch rebuild drives every Window through the sealed participant: it captures a snapshot, performs all-Window teardown/acknowledgement, retains a named blocker on any failure, rebuilds new-epoch products, and atomically publishes each new head without exposing mixed generations.
  9. A missing required Resource records one candidate interest; installing, replacing, or removing its provider retries only the affected placement while preserving the current head until the candidate succeeds. A snapshot token cannot clone, replay, or restore outside its teardown batch, and public Extension subscription activation follows the declared replacement policy.
  10. Current-head layout—including recursive measurement and post-layout runtime-snapshot refinement—pointer/keyboard/timer dispatch, and accessibility dispatch all read the exact publication through one borrowed phase. Holding the legacy global runtime lease cannot redirect them. A panic records the first exact Window/publication/phase fault, closes ordinary admission, preserves the product only for shutdown, resumes the original payload, and never claims rollback.
- **Verification:** The vNext Window publication exposes only private code-free products, stable IDs, and counted frame carriers; no uncounted UI code can authenticate old-epoch zero; real pointer and cached accessibility dispatch use current-publication handlers; ordinary and structural publication interactions satisfy R34. The two generic state maps remain frozen migration debt owned by U9b and cannot be used by the supported live-patch accept path.

### U9c. Land placement-owned virtual windowing and close retained scan debt

- **Goal:** Make ordinary placement rendering the sole vNext row-construction authority, replace retained virtual-list mini-reconciliation with code-free publication products, and remove inherited retained-tree scans and all-source subscription polling without delaying U9a's immediate fail-closed census boundary.
- **Requirements:** R15, R25-R26, R34; F4; AE8, AE10.
- **Dependencies:** U9a.
- **Files:** Modify `crates/fret-ui/src/declarative/mount.rs`, `crates/fret-ui/src/elements/runtime.rs`, virtual-list/windowed-surface modules, `crates/fret-ui/src/tree/identity.rs`, cache/observation/layout-query/environment/scroll membership modules, `crates/fret-ui/src/tree/debug/frame_stats.rs`, Window subscription inbox modules, and focused virtual-window/identity/cache/dispatch tests.
- **Approach:** Preflight range, key, and duplicate-key validity before executing row code. Execute row builders only frame-locally through normal placement View rendering and retain only a code-free `VirtualWindowProduct`. Make active, detached, and bounded keep-alive membership facets of the exact placement/list binding inside `WindowBuildDraft`; a host target does not own UI row retention. Commit row membership, tree changes, cache adoption, and visible-range state through the same detached Window publication transaction. Build exact indexes during detached publication construction for identity, observation, layout query, environment, handler, and scroll membership, replacing `WindowFrame.instances` and cache-hit subtree scans. Maintain a kernel-owned empty-to-ready queue for Window Subscription sources so an idle drain visits no source records and concurrent transitions enqueue each current source exactly once in prepared placement/key order. Until U9b removes legacy consumers, the old retained callback/mini-reconcile path is migration-only and must remain a runtime-visible old-epoch blocker; it cannot be used by the vNext publication path. This unit adds no new public noun and no parser-based proof.
- **Test scenarios:**
  1. Duplicate keys fail before any row builder runs; a row panic leaves the current publication, pending range, membership, cache, and keep-alive budget unchanged.
  2. The same Entity rendered in two placements has independent virtual ranges, membership, and teardown while preserving Entity identity.
  3. Removing a list host clears its active and keep-alive bucket exactly; rollback, panic, expiry, and budget eviction cannot leave detached rows as ownerless GC roots.
  4. The vNext path retains no row/range/key callback, prepaint element, HandlerId factory, or post-mount mini-reconcile; only `VirtualWindowProduct` and exact placement membership cross the frame.
  5. A warmed 10k keyed insert/remove/reorder resolves through seeded/index hits with zero fallback/repair/membership scans and bounded identity counters.
  6. Cache-hit frames reuse explicit observation, layout-query, environment, handler, and scroll membership without traversing the retained subtree.
  7. An idle Window Subscription drain visits zero source records; concurrent empty-to-ready transitions enqueue each current source once and preserve prepared placement/key delivery order.
- **Verification:** ADR 0343's vNext path, AE10, and the explicit scan/ready-queue counters pass independently of U10a/U12/U14a. U9b cannot close until the retained callbacks, pending mini-reconcile, and ownerless keep-alive roots are physically absent, and U23 cannot close while normal retained paths still rely on scans or polling.

### U10a. Establish mode-neutral runtime recovery coordination

- **Goal:** Give native restart and web full reload one runtime-owned safe-point, admission, checkpoint, shutdown, and first-fault contract without requiring an artifact manifest, `PreparedPatch`, or patch engine.
- **Requirements:** R14-R18, R23-R24, R34; F4-F5; AE15 (supervised-recovery and web-reload branches only).
- **Dependencies:** U3-U6, U9a.
- **Files:** Create focused recovery/safe-point modules under `crates/fret-runtime/src/recovery/`, modify `crates/fret-runtime/src/application.rs`, Window/publication lifecycle integration, and host-neutral recovery ports. Add runtime and UI tests for admission, checkpoint, shutdown, restart/full-reload outcomes, and first-fault arbitration.
- **Approach:** Define one runtime recovery coordinator that reaches a safe point after event dispatch, draw/present, and frame-local carrier destruction; closes ordinary admission once; captures only the R34 durable/checkpointed data; requests exact Window/UI shutdown through U9a's sealed participant; and emits a typed `Continue`, `SupervisedRestart`, or `FullReload` outcome. Recovery requests carry code-free reasons and target/session correlation but no patch artifact authority. The first failure remains sticky, cleanup authority stays usable after ordinary admission closes, and no timeout or teardown error resumes user dispatch. Native and web hosts translate the outcome into process supervision or page reload; they cannot bypass it. In-process patch preparation and engine apply belong only to U10b.
- **Test scenarios:**
  1. A recovery request arriving during dispatch, inbox drain, render, paint, or present waits for the exact safe point and then closes ordinary admission once.
  2. Checkpoint, Window teardown, carrier destruction, or owner cleanup failure preserves the first typed reason, leaves named blockers, and still allows authority-driven shutdown.
  3. Concurrent or repeated requests coalesce deterministically; native restart and web reload receive the same durable checkpoint contract but distinct typed outcomes.
  4. A timeout never reopens user dispatch or claims rollback; the host receives a bounded supervised-restart/full-reload request.
  5. Runtime and ordinary host/facade profiles compile without U25 manifest types, `PreparedPatch`, `PatchEngine`, Subsecond, or raw engine payloads.
- **Verification:** Native and web recovery ports can consume the coordinator without any in-process patch dependency; safe-point ordering, sticky first fault, bounded shutdown, and R34 checkpoint/reset classifications are compiler- and behavior-backed.

### U25. Produce trustworthy, artifact-bound patch manifests

- **Goal:** Give the runtime an authoritative, fail-closed description of the code artifact before any engine payload can become a patch candidate.
- **Requirements:** R19-R21, R33, R35; F6-F7; AE9, AE15, AE17.
- **Dependencies:** U1-U2, U9a, U24a.
- **Files:** Create the versioned code-free manifest and root re-entry contracts in `crates/fret-runtime/src/live_code/mod.rs`, `crates/fret-runtime/src/live_code/manifest.rs`, and `crates/fret-runtime/src/live_code/abi.rs`, and expose only those contracts from `crates/fret-runtime/src/lib.rs` without adding coordinator behavior. Create `crates/fretboard/src/hotpatch/mod.rs`, `crates/fretboard/src/hotpatch/build.rs`, `crates/fretboard/src/hotpatch/artifact.rs`, `crates/fretboard/src/hotpatch/classifier.rs`, `crates/fretboard/src/hotpatch/manifest.rs`, and `crates/fretboard/src/hotpatch/session.rs`; modify the root `Cargo.toml`, `crates/fretboard/Cargo.toml`, `crates/fretboard/src/dev/native.rs`, `crates/fretboard/src/cli/contracts.rs`, and `crates/fretboard/src/lib.rs`. Create `crates/fretboard/tests/hotpatch_manifest.rs`, `crates/fretboard/tests/hotpatch_manifest_negative.rs`, `crates/fretboard/tests/hotpatch_supported_tip.rs`, `crates/fretboard/tests/hotpatch_session_auth.rs`, platform object fixtures under `crates/fretboard/tests/fixtures/hotpatch-artifacts/`, and a standalone producer/consumer fixture under `tools/fixtures/vnext-hotpatch-manifest/`.
- **Approach:** Freeze the actual root re-entry boundary before fingerprinting it: a versioned C ABI descriptor uses fixed-width POD fields, explicit size/version/capability words, kernel-owned IDs and byte spans, and no Rust-layout value, generic, trait object, allocator ownership, patch-domain pointer lifetime, or drop glue across the boundary. U10b implements this contract and U11b adapts Subsecond to it; neither may invent a wider root symbol. Make the published `fretboard` supervisor wrap the supported build flow, open a private inherited local IPC channel before the app starts, and emit one session-bound evidence candidate containing the manifest schema version, unpredictable session nonce, patch ID, base epoch, target triple/profile, compiler and build identity, changed patch-domain crate set, full dependency graph digest, the compiled root-ABI fingerprint, complete mutable/destructor-bearing static and TLS census, produced artifact hashes, and opaque engine payload hash. Only the trusted producer retains the write end; transport relays and bare engine messages cannot mint a valid session candidate. Derive dependency and domain classification from Cargo/rustc build evidence and use the workspace-pinned `object` crate for Mach-O, ELF, and PE static/TLS evidence; a source scan is supplementary and never sufficient. After authentication, the runtime copies or moves every artifact and engine payload into content-addressed, immutable, single-use supervisor/runtime staging and hashes that staged object; `PreparedPatch` owns the staged bytes or non-replaceable open handle, and a patch engine may not reopen an externally mutable path. The trust boundary includes the published producer, Cargo/rustc, and current-user OS process isolation; a malicious compiler, producer, or same-user process with memory/handle access is outside this correctness contract and must not be described as prevented by hashing. A bare, malformed, wrong-session, duplicate, stale, or oversized message is rejected and rate-limited with no restart request. An authenticated complete candidate with unknown object format, unclassified symbol, artifact drift, or unsupported policy becomes restart-only but can never produce an accepted `PreparedPatch`.
- **Execution note:** This optional unit starts only after U24a proves the packaged native product. Prove negative classification fixtures before U10b consumes the schema. Do not connect a real patch engine in this unit.
- **Patterns to follow:** Public CLI ownership in `crates/fretboard/src/cli/` and `crates/fretboard/src/dev/`; pinned Subsecond build and payload evidence under `repo-ref/dioxus/`; release artifact identity checks in existing pre-release tooling.
- **Test scenarios:**
  1. An unchanged application/tip build produces a deterministic manifest whose dependency digest, root ABI fingerprint, static/TLS census, artifact hashes, and payload hash reproduce on the same toolchain and inputs.
  2. A changed dependency edge or kernel-owned crate changes the domain/dependency classification and is restart-only even when the engine payload itself appears valid.
  3. A root symbol/signature/layout change changes the ABI fingerprint; swapping, replacing, renaming, or re-pointing a payload/dynamic artifact after staging fails identity verification before `Closing` and leaves the old process running.
  4. Mutable or destructor-bearing static and TLS fixtures are detected on supported Mach-O, ELF, and PE object formats whether the storage changed in the edit or merely pre-existed in the patch domain.
  5. An unsupported object format, stripped evidence needed for classification, an unknown symbol class, or incomplete compiler/build metadata fails closed as restart-only with a specific diagnostic.
  6. A bare Dioxus message, candidate injected outside the private producer session, malformed/wrong-session/duplicate/stale envelope, field or staged artifact mutated after production, or wrong target/profile/compiler identity cannot be upgraded into runtime `PreparedPatch`. Invalid-session flooding leaves engine count, epoch, child PID, and restart count unchanged; tests do not claim defense against a compromised trusted producer/toolchain or same-user process.
  7. The standalone fixture invokes only the published `fretboard` surface and proves that the emitted manifest is independent of workspace paths or private `apps/fretboard` code.
  8. The representative supported-tip corpus for RenderOnce/View/handler/Extension edits produces an accepted domain/storage classification on every native target where Subsecond is proposed; unavoidable compiler-generated static/TLS ambiguity makes that target restart-only rather than weakening the census.
- **Verification:** The compiled root ABI, private producer session, public producer, positive supported-tip and negative artifact fixtures, all supported object formats, tamper checks, and standalone consumption pass before U10b can expose an accept path; no other tool, transport, or host may fabricate a trusted candidate.

### U10b. Add the runtime-owned in-process patch coordinator

- **Goal:** Implement and exhaustively test the mandatory safety disposition for the optional in-process patch state machine independently of Subsecond, hosts, transport, and real dynamic loading while reusing U10a's mandatory recovery substrate.
- **Requirements:** R14-R22, R34-R35; F5-F7; AE6-AE9, AE15, AE17.
- **Dependencies:** U3-U6, U9a, U10a, U25.
- **Files:** Extend U25's `crates/fret-runtime/src/live_code/mod.rs` and create `crates/fret-runtime/src/live_code/candidate.rs`, `crates/fret-runtime/src/live_code/session.rs`, `crates/fret-runtime/src/live_code/domain.rs`, `crates/fret-runtime/src/live_code/coordinator.rs`, `crates/fret-runtime/src/live_code/state.rs`, `crates/fret-runtime/src/live_code/engine.rs`, `crates/fret-runtime/src/live_code/restart.rs`, and `crates/fret-runtime/src/live_code/trace.rs`. Modify `crates/fret-runtime/src/application.rs`, `crates/fret-ui/src/tree/mod.rs`, and frame-lifecycle integration only to consume and extend U10a's existing safe-point/recovery phases for patch-specific `prepare`/`Closing`/commit states; do not create a second safe point or recovery owner. Reuse U9a's sealed UI epoch participant with runtime-issued one-shot patch-phase capabilities. Create `crates/fret-runtime/tests/live_code_state_machine.rs`, `crates/fret-runtime/tests/live_code_failures.rs`, `crates/fret-runtime/tests/live_code_concurrency.rs`, `crates/fret-runtime/tests/live_code_session_auth.rs`, and `crates/fret-ui/tests/live_code_safe_point.rs`.
- **Approach:** Accept only U25's session-bound artifact candidate/evidence envelope, authenticate its producer session, verify the staged immutable artifacts and payload, verify every schema/domain/dependency/root-ABI/static/TLS field, and only then construct the private `PreparedPatch` state that owns the single-use staged payload. No producer, transport, host, or adapter can construct or mark that state, and an engine receives only the staged payload rather than an external path. The initial accepted class is an application-domain epoch rebuild: all patch-domain values are torn down and recreated, even for a body edit. Malformed/stale/duplicate/wrong-build input is rejected without changing epoch, child process, or restart count; an authenticated valid-but-unsupported kernel/root-ABI/dependency/static/TLS/web/session-budget/unclassified change requests restart before `Closing`. The sealed UI participant captures the interaction snapshot, prepares reversible Window closure, acknowledges all-Window teardown or retains named blockers, then rebuilds and atomically publishes new heads after apply. Use a fake patch engine with call tracing and injected failures to prove every transition. Quarantine failed patch IDs and serialize candidates; the coordinator owns the single patch-engine invocation path through an injected `PatchEngine` contract.
- **Execution note:** U10b may prove the state machine and one successful fake-engine rebuild only in a vNext-only fixture whose retained census is closed by U9a. It must not make the repository's production native accept path reachable while U9b remains open. Any legacy-retention blocker is restart-only or prevents transition into `Closing`; U9b and the R33 disposition decide whether U17 can enable in-process patching. Failure always delegates to U10a's already-proven supervised recovery outcome; the mandatory host and restart paths do not depend on this unit.
- **Patterns to follow:** Frame Pipeline v2 ordering in ADR 0327 and `crates/fret-launch/src/runner/common/fixed_point.rs`; do not follow the worker-thread apply order in `crates/fret-launch/src/runner/desktop/runner/hotpatch.rs`.
- **Test scenarios:**
  1. A malformed payload, wrong producer session, wrong build/target, duplicate PatchId, or stale base epoch is rejected while Running; old handlers/tasks continue and epoch, child PID, and restart count remain unchanged under a repeated invalid-session flood.
  2. A valid kernel/root-ABI/dependency/static/TLS/web/session-budget/unsupported-domain manifest requests supervised restart from Running; it never enters Closing or calls the engine.
  3. A candidate arriving during an event handler, inbox drain, render, paint, or present waits until the current user-code lease and frame arena reach zero.
  4. Two candidates serialize; after the first commits, a second prepared for the old base epoch is rejected and never reaches `Closing`.
  5. Cancellation timeout, snapshot error, drop panic, or nonzero census after `Closing` yields `RestartRequired`, invokes the engine zero times, and never resumes old user dispatch.
  6. Engine error or unknown commit outcome, reinstall failure, Resource migration failure, or first-rerender panic yields `RestartRequired`; no old-code rollback callback is invoked.
  7. A successful epoch rebuild drives each Window through the sealed UI participant, calls the engine exactly once after all teardown acknowledgements and census zero, advances epoch once, reinstalls Extensions, restores Resource and interaction snapshots, recreates every typed Entity/View and placement Subscription from new-epoch code rather than preserving their IDs or values, rebuilds handlers, and atomically publishes one full rerender commit per Window.
  8. Task/effect/timer/platform completions from the old epoch are rejected throughout Closing and after the new epoch enters Running.
  9. The state trace has the exact declared ordering and diagnostics capture elapsed time, census by category, failure phase, restart reason, and PatchId quarantine.
- **Verification:** Fake-engine coverage exercises every transition and failure injection; only the coordinator can reach a patch-engine commit; there is no post-`Closing` edge back to the old Running state; production composition still cannot accept an in-process patch while U9b is open.

### U12. Rebuild the backend-neutral render contract

- **Goal:** Turn `fret-render` from a wgpu re-export facade into the backend-neutral render, surface-target, and presentation contract needed by both hosts without coupling their cutover to renderer debt closure.
- **Requirements:** R23-R25; F8; AE11.
- **Dependencies:** U2, U9a.
- **Files:** Rewrite `crates/fret-render/Cargo.toml` and `crates/fret-render/src/lib.rs`; move vNext owning contracts from `crates/fret-render-core/src/` and appropriate stable scene/render services into focused `crates/fret-render/src/` modules, including `crates/fret-render/src/surface_target.rs` and `crates/fret-render/src/presentation.rs`. Modify `crates/fret-render-wgpu/Cargo.toml` and its public integration boundary to implement the new contracts without importing winit. Create `crates/fret-render/tests/backend_neutral_contract.rs`, `crates/fret-render/tests/surface_target_contract.rs`, `crates/fret-render/tests/surface_target_lifetime.rs`, and focused adapter tests under `crates/fret-render-wgpu/tests/`. Keep the isolated old `fret-render-core` until U23.
- **Approach:** `fret-render` owns backend-neutral frame consumption, resource/service contracts, renderer capabilities/results, and a `SurfaceTargetId + generation` protocol. A `SurfaceTargetLease` retains an opaque host-owned target, exposes only `raw-window-handle` access under a target-thread token, and sends create/resize/rebind/destroy events; the renderer owns the GPU surface and presentation token and must acknowledge release before the host drops or replaces the window/Canvas. Stale target or binding generations fail closed. A release-ack deadline is explicit: timeout marks the target unavailable, prevents further presentation/handle access, and escalates to native supervised restart or web full reload without force-dropping the lease. ADR 0338 fixes owned-versus-borrowed handle rules, thread affinity, resize/recreation, drop ordering, acknowledgement timeout, presentation ownership, and device-loss recovery before U13/U19 start. `fret-render-wgpu` owns devices, surfaces, atlases, GPU buffers, pipelines, and generic media/engine interop. Preserve the existing FlatCompat behavior only as an explicit, measured temporary adapter while U18 closes it; the host API never exposes or selects that fallback.
- **Execution note:** Freeze the contract and mock backend first. Do not combine crate ownership with U18's stream-by-stream closure or visual changes.
- **Patterns to follow:** Existing source truthfulness in `crates/fret-render-wgpu/src/renderer/render_scene/frame_assembler.rs`; stream eligibility tests in `crates/fret-render-wgpu/src/renderer/geometry_upload.rs`; text cluster/fallback/cache tests in `crates/fret-render-wgpu/src/text/tests.rs`.
- **Test scenarios:**
  1. `fret-render` compiles with no wgpu/platform dependency and an alternate mock renderer can consume the complete backend-neutral frame contract.
  2. Native and web mock hosts pass only backend-neutral target/presentation handles and cannot name wgpu types or FlatCompat policy.
  3. The wgpu implementation consumes the same contract without a winit dependency, and a facade composition fixture can select it without adding backend knowledge to either host.
  4. Existing command-stream, pixel, text, atlas/cache, upload, and wasm-memory baselines remain unchanged through the contract move.
  5. The vNext graph has zero direct `fret-render-core` dependencies; the old crate gains no new consumer and is deleted only in U23 after all waves reach zero.
  6. A target cannot be dropped or replaced before the renderer's release acknowledgement; stale resize/present/destroy generations fail closed, device-loss recreation cannot reuse a released raw handle, and acknowledgement timeout stops presentation and selects the declared restart/reload outcome without unsafe drop.
- **Verification:** Backend-neutral mock, surface/presentation, wgpu adapter, dependency-profile, and existing conformance suites pass; host work may proceed without waiting for U18, and no renderer behavior expectation changes.

### U13. Establish the backend-neutral native host

- **Goal:** Give winit/native lifecycle one focused owner with quiescent scheduling, safe points, and an injected renderer while leaving old launch paths isolated for unmigrated consumers.
- **Requirements:** R17-R18, R23-R24, R27, R34; F5, F8; AE11.
- **Dependencies:** U6, U10a, U12.
- **Files:** Create `crates/fret-host-winit/Cargo.toml` and focused modules under `crates/fret-host-winit/src/` for event loop, windows/surface targets, dispatcher, platform services, effects/completions, timers, frame lifecycle, render-driver injection, and supervisor ports. Reuse characterized behavior from `crates/fret-platform-native/`, `crates/fret-runner-winit/`, and native `crates/fret-launch/src/` without forwarding through them. Create `crates/fret-host-winit/tests/frame_contract.rs`, `crates/fret-host-winit/tests/task_quiescence.rs`, `crates/fret-host-winit/tests/multi_window.rs`, `crates/fret-host-winit/tests/render_driver_boundary.rs`, and `crates/fret-host-winit/tests/surface_target_lifetime.rs`; retain old packages until U20.
- **Approach:** Shared scheduling/fixed-point/frame semantics belong to runtime/platform contracts; the host owns winit translation, the window-retaining side of U12's `SurfaceTargetLease`, OS services, executor mechanics, and presentation ordering. Raw handles are borrowed only under the event-loop thread token; close/recreate sends a generational destroy request, waits for render-driver release acknowledgement, then drops the winit Window. The dispatcher retains join handles and reports U6 acknowledgements. It requests U10a's mode-neutral safe point after dispatch and presentation and accepts a `fret-render` driver supplied by composition; it cannot import wgpu, patch manifests, Subsecond, or component policy.
- **Execution note:** Land the native host and smoke it as a parallel vNext path. Do not add Subsecond here; U11a establishes restart only after this host is stable.
- **Patterns to follow:** Fixed-point and scheduling logic in `crates/fret-launch/src/runner/common/fixed_point.rs` and `crates/fret-launch/src/runner/common/scheduling.rs`; portable platform contracts in `crates/fret-platform`; current native behavior as characterization.
- **Test scenarios:**
  1. A native frame processes input, runtime fixed point, layout/paint, injected render/present, completion ingress, and safe-point polling in the declared order.
  2. Native queued/running Tasks and Subscriptions cancel and acknowledge; a non-cooperative worker requests bounded external supervision rather than crossing epoch.
  3. Multi-window close destroys Window scope and target resources without type-by-type global cleanup; Workspace attachment/detachment remains runtime-owned.
  4. A mock renderer and wgpu composition both consume the same target/presentation contract; the host manifest and source contain no wgpu dependency or type.
  5. Clipboard/file/IME/timer/effect completions carry origin and stale results cannot enter a replaced Entity or epoch.
  6. `fret-host-winit` cannot compile on unsupported wasm paths, and portable profiles contain no native host.
  7. The old native platform/runner/launch path gains no new dependency or behavior and remains only for old-generation consumers until U20.
  8. A real hidden winit Window proves create/resize/rebind/device-loss/close ordering: the window outlives raw-handle use and GPU-surface release, duplicate or stale acknowledgements fail closed, all operations stay on the event-loop thread, and release timeout retains the target while requesting supervised restart.
- **Verification:** Native compile/smoke, scheduling, safe-point, task-quiescence, multi-window, renderer-injection, and dependency-profile gates pass independently of web and Subsecond.

### U11a. Establish supervised native restart

- **Goal:** Make supervised rebuild/restart the complete, bounded native developer loop without depending on Subsecond or making production in-process patching reachable.
- **Requirements:** R23-R24, R31, R33-R34; F11; AE15 (supervised-restart branch only).
- **Dependencies:** U10a, U13.
- **Files:** Create focused build-watch, supervisor, checkpoint, and recovery modules under `crates/fretboard/src/dev/native/`; create `crates/fretboard/tests/native_restart_supervision.rs` plus `crates/fretboard/tests/live_code_latency.rs`; and extend `crates/fret-host-winit/src/` only for event-loop wake, child exit signalling, bounded recovery acknowledgement, and durable checkpoint handoff through U13's existing ports. Keep `apps/fretboard/` as the repo-only wrapper. Do not add new behavior to `fret-launch` or `fret-bootstrap`, which remain isolated until U20 deletion.
- **Approach:** The public supervisor builds a replacement executable while the current child remains active. Build failure leaves that child running and reports the compiler result. After a successful build, the supervisor asks U10a for one durable checkpoint and bounded shutdown outcome, applies the checked-in restart budget and grace period, force-terminates a non-cooperative child when required, starts the exact built artifact, and waits for its first committed frame before declaring success. Checkpoint failure, graceful-shutdown timeout, spawn failure, first-frame timeout, early child crash, and crash-loop exhaustion have distinct evidence-bearing outcomes; none are reported as an in-process patch result. The restart path restores only the durable/checkpointed Resource data and explicit attachment reconstruction promised by R34 and reports every reset interaction category instead of implying in-process continuity. On wasm there is no native supervisor and U19 performs full reload.
- **Execution note:** This is a mandatory V1 unit. It has one unambiguous done state: the public native developer path works through supervised restart whether or not Subsecond is ever enabled.
- **Test scenarios:**
  1. The file watcher and build process cannot call a patch engine or run user code on their worker threads; a failed build leaves the existing child PID and Window usable.
  2. A successful build performs one checkpoint/shutdown handoff, starts the exact produced executable, and reports success only after the replacement's first committed frame.
  3. Checkpoint failure, graceful-shutdown timeout, spawn failure, first-frame timeout, early crash, and crash-loop exhaustion preserve distinct first-fault evidence and never claim continuity they did not restore.
  4. A non-cooperative old-code thread cannot keep a poisoned child alive beyond the supervisor grace deadline; the external supervisor force-terminates and restarts it with an evidence-bearing reason.
  5. Repeated same-machine edits run the checked-in corpus through the supervisor/host mechanism and produce a provisional p50/p95 distribution plus the raw evidence format needed by R33. The 2026-07-13 U2 campaign remains a historical pre-vNext proxy; U24a later records an early packaged-public restart regression baseline, while U11b owns the final post-U23 paired restart-versus-patch comparison.
  6. A controlled draft/attachment recovery probe distinguishes durable restoration from every declared reset category and proves restart does not depend on U25, `PreparedPatch`, `PatchEngine`, or Subsecond.
- **Verification:** Native rebuild/restart, build-failure continuity, forced termination, spawn/first-frame failure, crash-loop protection, recovery, and provisional mechanism latency evidence pass through public `fretboard`; no patch-manifest, Subsecond, or patch-engine dependency exists in the ordinary facade/host graph. Final R33 comparison ownership remains with U11b.

### U18. Close normal FlatCompat by render class

- **Goal:** Remove the normal renderer fallback one independently verified resource/stream class at a time without coupling that debt closure to host ownership.
- **Requirements:** R25-R26; F8; AE10-AE11.
- **Dependencies:** U9a, U12.
- **Files:** Modify the authoritative scene assembly, geometry upload, resource residency, text, image, path, mask, clip, material, and effect modules under `crates/fret-render-wgpu/src/`. Add a crate-owned typed render-class closure ledger under `crates/fret-render-wgpu/src/renderer/` and consume it from `crates/fret-render-wgpu/tests/authoritative_stream_classes.rs`; create or extend `crates/fret-render-wgpu/tests/unsupported_streams.rs` and `crates/fret-render-wgpu/tests/resource_residency.rs`; update renderer diagnostics counters under `crates/fret-diag/src/stats/`. Add a source/runtime gate that distinguishes explicitly unsupported frames from forbidden normal `FlatCompat` entry.
- **Approach:** Maintain a per-class closure ledger with owner, accepted input form, resource dependencies, unsupported conditions, pixel oracle, and performance budget. Close quad/vertex-only frames first, then text/images, paths/masks/clips, materials, and effects. A supported class must assemble through the authoritative chunk/resource path; an unsupported combination must fail validation before GPU execution with a typed reason. Do not hide an incomplete class behind a renamed fallback, and do not delete `fret-render-core` until U23 proves all reverse dependencies are zero.
- **Execution note:** Land each class as a green, reviewable slice with its own diagnostics counter and characterization fixtures. Pixel or budget changes require a separate accepted behavior decision.
- **Patterns to follow:** Eligibility and fallback accounting in `crates/fret-render-wgpu/src/renderer/geometry_upload.rs`; frame assembly in `crates/fret-render-wgpu/src/renderer/render_scene/frame_assembler.rs`; existing renderer conformance, residency, and text fixtures.
- **Test scenarios:**
  1. Resource-free quad and vertex frames use only the authoritative stream and record zero normal fallback.
  2. Text and image frames resolve atlas/cache/resource references through the declared ownership path and preserve shaping, fallback-font, color, clipping, and residency outcomes.
  3. Paths, masks, clips, materials, and effects each pass their pixel/conformance fixtures through complete chunk/resource closure.
  4. A deliberately unsupported combination fails before command encoding with the exact class/resource reason and does not enter `FlatCompat` or partially mutate GPU residency.
  5. Cache-hit, eviction, device-loss/rebuild, multi-window, and wasm-memory scenarios preserve existing counters and thresholds for every closed class.
  6. The closure ledger and runtime counters agree: any normal fallback, unclassified stream, or class marked closed without its required tests fails CI.
- **Verification:** Every supported render class is closed in the ledger, normal frames record zero `FlatCompat`, explicit unsupported behavior is deterministic, and existing pixel/performance oracles remain green independently of host migration.

### U19. Establish the web host and deterministic full-reload path

- **Goal:** Give browser lifecycle one focused owner and close the real wasm frame, IME, accessibility, and development-reload loop without claiming in-process Rust patching.
- **Requirements:** R18, R23-R24, R31, R34; F5; AE11, AE15 (web-reload branch only).
- **Dependencies:** U6-U7, U10a, U12.
- **Files:** Create `crates/fret-host-web/Cargo.toml` and focused modules under `crates/fret-host-web/src/` for browser event translation, RAF scheduling, Canvas/surface targets, resize/scale, clipboard/file/IME services, timers, origin-tagged completions, a DOM/ARIA accessibility mirror, render-driver injection, and reload signalling. Reuse characterized behavior from `crates/fret-platform-web/`, `crates/fret-runner-web/`, and web `crates/fret-launch/src/` without forwarding through them. Extend `crates/fret-a11y-accesskit/` only for host-neutral mapping/action fixtures and extend `crates/fretboard/src/dev/web.rs`; create `crates/fret-host-web/tests/frame_contract.rs`, `crates/fret-host-web/tests/ime_contract.rs`, `crates/fret-host-web/tests/accessibility_roundtrip.rs`, `crates/fret-host-web/tests/browser_accessibility_tree.rs`, `crates/fret-host-web/tests/render_driver_boundary.rs`, `crates/fret-host-web/tests/surface_target_lifetime.rs`, and `crates/fretboard/tests/web_full_reload.rs`; retain old web packages until U20.
- **Approach:** Keep runtime scheduling and semantics snapshots portable. The web host owns DOM/browser translation, the Canvas-retaining side of U12's target lease, and an adjacent host-owned DOM/ARIA mirror; it injects a backend-neutral render driver and cannot depend on wgpu, Subsecond, patch manifests, recipes, or diagnostics policy. The mirror maps stable semantics IDs to browser-observable roles, names, values, relationships, geometry, hidden/inert state, and focus proxies without becoming the visual UI. Browser focus plus invoke/value/scroll/text-selection actions resolve back to the stable semantics ID and enter U7's convergence owner; stale IDs fail closed, and teardown/full reload removes the whole mirror before rebuilding it. Rust artifact changes use U10a's full-reload outcome after successful output publication, while a failed build leaves the current page running and data-only theme/asset updates use their separate Resource revision path. ADR 0338 freezes this bridge rather than assuming AccessKit core types are themselves a browser adapter.
- **Execution note:** Land browser compile and deterministic smoke evidence as an independent target slice. Do not make U19 wait for U18 or disguise page reload as transactional hotpatch.
- **Patterns to follow:** RAF/event translation in `crates/fret-runner-web/src/`; web platform/IME behavior in `crates/fret-platform-web/src/`; semantics mapping and action conversion in `crates/fret-a11y-accesskit/`; public web dev flow in `crates/fretboard/src/dev/web.rs`.
- **Test scenarios:**
  1. A browser frame processes DOM input, runtime fixed point, layout/paint, injected render/present, RAF scheduling, and origin-tagged completion ingress in the declared order.
  2. Canvas resize, device-pixel ratio, pointer/keyboard/wheel, clipboard/file, timer, and IME composition scenarios preserve current browser outcomes.
  3. A semantics snapshot creates a real DOM/ARIA mirror whose roles, names, states, relationships, inertness, focus, and geometry are visible in the browser accessibility tree; invoke/value/scroll/text-selection actions return through the shared convergence owner, and removed or stale nodes fail closed.
  4. Rebuilding Rust/wasm triggers exactly one full runtime/page reload after successful output publication and never invokes or reports a Subsecond commit; a failed build leaves the current page running with an actionable error.
  5. Theme/asset data refresh updates Resource revisions without a `CodeEpoch` transition or full reload when the existing data-only contract supports it.
  6. A mock renderer and default wgpu composition use the same backend-neutral target/presentation contract; the web host contains no wgpu type or selection logic.
  7. `fret-host-web` is wasm-only, portable profiles contain no `web-sys`, and old web platform/runner/launch packages gain no new behavior or consumers.
  8. A real Canvas target outlives every raw-handle use and GPU-surface binding; Canvas replacement/full reload waits for release acknowledgement, stale generations cannot resize or present, release timeout stops presentation and requests page reload without early target drop, and DOM plus surface teardown stays on the browser main thread.
- **Verification:** wasm compile, browser frame/IME/accessibility/action smoke, deterministic full reload, data-only reload, renderer injection, and dependency-profile gates pass independently of native; web makes no transactional Rust-patch claim.

### U14a. Establish one host-neutral headless/primitives vertical slice

- **Goal:** Prove the final component-policy boundaries with one complete Dialog vertical slice before the facade and cold-author contracts freeze, without waiting for native/web hosts or migrating the broad component catalog.
- **Requirements:** R1-R6, R23, R27-R29; F2, F8; AE1-AE2, AE11.
- **Dependencies:** U8, U9a.
- **Files:** Create `ecosystem/fret-ui-primitives/Cargo.toml` and focused modules under `ecosystem/fret-ui-primitives/src/` for overlay stack, focus scope, Dialog composition, topmost dismissal, and modal inertness. Move the corresponding pure state machines into `ecosystem/fret-ui-headless/src/`, universal authoring capability into `crates/fret-ui/src/`, and one minimal visual recipe into `ecosystem/fret-ui-shadcn/src/`. Create focused tests for nested overlay order, modal inertness, focus trap/restore, missing-trigger fallback, and vNext authoring. Keep `ecosystem/fret-ui-kit/` independent and frozen for unmigrated consumers only until U9b.
- **Approach:** Prove one deep vertical slice in the order state machine, design-system-neutral composition, then recipe. The vNext Dialog path contains no old conversion trait, builder macro, raw `ElementContext`, or retained action-hook closure; it implements `RenderOnce` or returns the single `IntoElement` path and retains only HandlerIds. Never add a raw capability to `ComponentCx` to make the slice easier. Menu/select/popover/typeahead, DataTable, broad recipe migration, and browser parity belong to U14b/U16 rather than this early contract unit.
- **Execution note:** Preserve stable selectors, focus, semantics, and visual behavior for the chosen Dialog slice. This unit proves module ownership and authoring composition, not catalog completeness or target-host parity.
- **Patterns to follow:** Pure state ownership in `ecosystem/fret-ui-headless`; APG/Radix/Floating UI outcome boundary in `docs/reference-stack-ui-behavior.md`; current Dialog diagnostics and conformance tests.
- **Test scenarios:**
  1. The Dialog recipe compiles through `RenderOnce`/`IntoElement` with no host generic, conversion macro, AppUi, or raw ElementContext.
  2. Escape and outside press dismiss only the topmost eligible layer; modal ancestors remain active and no lower layer receives the same event.
  3. A modal makes background content pointer-, keyboard-, focus-, and accessibility-inert until the final modal closes.
  4. Nested focus scopes form one trap stack; closing a child restores to its trigger, and a missing/removed/disabled trigger follows a deterministic nearest-scope fallback.
  5. Handler-bearing primitives retain only HandlerIds; owner close or epoch change makes queued interaction stale without retaining callback code.
  6. Headless crates compile without `fret-ui`, renderer, target host, or recipe dependencies; primitives do not depend on shadcn; the recipe does not enter kernel/host layers.
  7. The new owner roots contain zero old conversion names; `fret-ui-kit` debt does not grow and no new crate may depend on it.
- **Verification:** The Dialog/overlay/focus/inertness slice has one final owner per responsibility, dependency direction is enforced, and the vNext facade can consume it without waiting for native or web host implementation.

### U15a. Isolate and freeze the minimal facade, defaults, diagnostics, and test harness

- **Goal:** Make `fret` a genuinely vNext-only ordinary-user composition root, model every default as a Resource/Extension, extract optional diagnostics, and freeze one public `TestApp`/`TestWindow` journey before native startup and in-process disposition work make API correction expensive.
- **Requirements:** R1, R7-R13, R23, R27-R31; F1, F4, F8; AE4-AE5, AE11.
- **Dependencies:** U5-U6, U8, U9a, U14a.
- **Files:** Refactor `ecosystem/fret/Cargo.toml`, `ecosystem/fret/src/lib.rs`, builders, component modules, and preludes into a small facade over owning crates. Before removing its old modules, retarget every unmigrated in-tree consumer that still imports the legacy `fret` generation to the existing legacy owner crates; do not add a forwarding crate or compatibility feature. Remove the legacy `app`, `AppUi`, old `View`, raw `ElementContext` aliases, and unconditional legacy manifest edges from the packaged facade in this unit. Create `fret::testing::{TestApp, TestWindow}` as the only public test harness over the same authoring/runtime contracts, with no raw application escape. Create default Extension modules for settings/config, assets, themes, icons, fonts, i18n, and commands in their owning crates or focused `ecosystem/fret/src/defaults/`. Modify `ecosystem/fret-docking/Cargo.toml` and `ecosystem/fret-docking/src/lib.rs` to add a permanent dependency-light `extension-contract` feature, create the official code-free panel contribution contract in `ecosystem/fret-docking/src/extension.rs`, and create `ecosystem/fret-docking/tests/extension_point_contract.rs`; gate the current graph behind a tracked temporary `legacy-runtime` feature that U21 must delete. Create `ecosystem/fret-diag-runtime/Cargo.toml` and migrate the vNext app-side diagnostics/script service from `ecosystem/fret-bootstrap/src/ui_diagnostics/`. Create the standalone public corpus under `tools/fixtures/vnext-public-api/` with a TestApp/TestWindow root, stateful Entity/View, stateless RenderOnce child, Resource read/update, Task/Subscription, and third-party Extension cases. Create `ecosystem/fret/tests/vnext_testing_corpus.rs` and `ecosystem/fret/tests/vnext_export_surface.rs`. Establish the single `v1_release_roots` ledger schema in `tools/vnext/package_disposition.toml`; register early root candidates with a current or future journey owner and explicit evidence state, but let U24a admit only the package-proven early set. Cargo metadata, not a handwritten closure, determines supporting packages. Keep `ecosystem/fret-bootstrap/` and `crates/fret-framework/` frozen and independent until U20.
- **Approach:** Isolate the facade first: legacy consumers may temporarily depend directly on already-existing old owner crates, but `fret` itself exposes and depends on only the vNext generation before U24a packages it. Keep the default experience concise through functions/builders, not new state doctrines or public facade types. The test harness exercises the same Entity/View, RenderOnce, Resource, Task, Subscription, Extension, and Dialog paths that native/web startup later owns; it is not a second runtime. Defaults and the official panel contribution descriptor install through the same Extension transaction third parties use. A downstream `default-features = false, features = ["extension-contract"]` dependency compiles only stable IDs/descriptors plus the Extension contract; it cannot compile Model/UiHost, UI, a target host, a renderer, or the legacy docking graph. Existing old docking consumers remain temporarily behind the explicit `legacy-runtime` allowance, which cannot be enabled by the contract feature and is removed when U21 lands the final docking runtime. Diagnostics is an opt-in Extension and cannot enter portable/default dependency graphs. An early root remains proposed until its public journey exists and U24a proves the packaged archive; a later web, recipe, docking, workspace, editor, diagnostics, or workbench root may be proposed in the same ledger only with a named owner and remains unadmitted until that journey passes. Advanced users depend directly on owning crates and do not receive a second framework facade. No vNext code may forward through bootstrap/framework or add a new facade-only concept.
- **Patterns to follow:** Current facade compile/profile tests as gates rather than target APIs; default-service ownership already present in assets/fonts/i18n crates; diagnostics protocol remains separate from app-side runtime implementation.
- **Test scenarios:**
  1. A minimal no-default-features consumer imports the taught control-plane nouns without host, wgpu, winit, web-sys, Subsecond, diagnostics, or recipe dependencies.
  2. A TestApp/TestWindow opens a root View, creates an Entity, updates it, provides/reads a scoped Resource, starts/cancels a Task, and drains a Subscription without raw runtime access.
  3. Failure in a default Extension leaves no partial settings/assets/icons/i18n/commands contribution and reports the owning extension.
  4. Diagnostics can be installed/uninstalled without changing core runtime behavior, and script selectors/bundles preserve current schemas or explicit version migration.
  5. Config/theme/asset data reload changes data revisions without bumping CodeEpoch or cancelling unrelated Tasks.
  6. Advanced direct-crate assembly compiles without `fret-framework`; ordinary startup compiles without `fret-bootstrap`.
  7. The public test fixture reaches a root View through the taught facade and contains no raw runtime, host, or renderer wiring in user code.
  8. The checked-in corpus shows the complete author-owned code for TestApp/TestWindow, Entity/View, RenderOnce, Resource, Task/Subscription, Extension, and the U14a Dialog slice; R29 surface metrics are reproducible against pinned GPUI fixtures but do not claim the AE14 cold-author verdict.
  9. Package rustdoc and public modules expose no legacy `View`, `AppUi`, raw context alias, second prelude, or unconditional old-generation dependency; unmigrated in-tree consumers compile only through their existing legacy owners.
  10. Bootstrap/framework aggregate debt does not grow, no vNext root depends on them, and a new forwarding export or facade-only concept fails the surface gate.
  11. A third-party Extension can register the official code-free panel descriptor before U21 through `fret-docking`'s `extension-contract`-only profile; it is visible through the typed ExtensionPoint, conflicts atomically, and its dependency graph contains no legacy docking module or mutable application access.
  12. Every proposed V1 root names its current or future public journey owner and evidence state; no proposal is treated as admitted closure input before U24a package proof. Cargo metadata computes support closure without a second package inventory.
- **Verification:** `fret` is vNext-only and is the sole taught facade with a bounded export/dependency profile; `fret::testing` provides the only public test harness; defaults are transactional Extensions; diagnostics is optional; the authoring corpus and proposed-root ownership are reproducible before native startup and in-process disposition work while old owner crates remain isolated for later migration/deletion.

### U15b. Compose public native startup and supervised developer journey

- **Goal:** Give the mature native host one public startup-to-root journey and one mandatory supervised developer loop without exposing raw host, renderer, or conditional in-process machinery.
- **Requirements:** R1, R23-R24, R29, R31, R34; F1; AE14 (native input only), AE15 (supervised-restart branch only).
- **Dependencies:** U11a, U13, U14a, U15a.
- **Files:** Modify the public native builder and host/backend selection in `ecosystem/fret/`, `crates/fret-host-winit/`, and `crates/fretboard/`. Extend `tools/fixtures/vnext-public-api/`, `ecosystem/fret/tests/vnext_export_surface.rs`, the public native startup corpus, and the native journey evidence in `tools/vnext/package_disposition.toml`. Create a package-ready native workbench fixture with a root View, stateful child Entity, scoped Resource, owned Task, Dialog, and Window-close path.
- **Approach:** One root construction flow selects the native host and backend through public `fret` composition. Native development always has U11a's supervised rebuild/restart outcome and never presents in-process patching as enabled until U11b and U24b both pass. The flow uses the same View, Resource, Extension, Task, Subscription, Dialog, diagnostics, and test-harness contracts from U15a; it introduces no second runtime or target-specific authoring vocabulary. Attach the native journey owner/evidence to the relevant proposed release roots, but leave admission to U24a's package proof.
- **Patterns to follow:** U13 host contracts, U11a recovery contract, U14a Dialog ownership, U15a public corpus, and current teaching-surface gates.
- **Test scenarios:**
  1. A native executable reaches one root View from `fret` without raw renderer, host, Application, bootstrap, or runner construction in application code.
  2. The executable creates a stateful child Entity, reads/updates a scoped Resource, runs and cancels an owned Task, opens/closes the U14a Dialog, and closes its Window through public APIs.
  3. A source edit rebuilds and restarts through U11a while preserving only the R34 durable checkpoint contract; build failure leaves the old executable running.
  4. No public profile, rustdoc, CLI output, or starter claims enabled Subsecond before U11b/U24b.
  5. Native starter, diagnostics, and public corpus reject removed legacy entrypoints and use the same facade/test state model.
- **Verification:** The packaged-ready native starter exercises the vNext-only facade and mandatory supervised recovery path before broad consumer migration or in-process disposition work.

### U24a. Run early packaged native cold-author and third-party Extension preflight

- **Goal:** Falsify the public authoring, native startup, and Extension contract from outside the workspace before broad consumer migration or in-process disposition work makes interface correction expensive.
- **Requirements:** R29-R31, R33; F11; AE14 (early TestApp/native/Extension stage), AE15 (public supervised-restart baseline only).
- **Dependencies:** U15b.
- **Files:** Create local-registry/package-archive orchestration under `tools/vnext/external_preflight/`, standalone consumers under `tools/fixtures/vnext-cold-author/`, `tools/fixtures/vnext-native-startup/`, and `tools/fixtures/vnext-third-party-extension/`, `crates/fretboard/tests/external_package_preflight.rs`, and `docs/validation/external-workbench/README.md`. Modify `tools/vnext/package_disposition.toml`, `tools/vnext/live_code_latency_baseline.toml`, and `docs/plans/2026-07-12-001-refactor-external-workbench-validation-plan.md`; archive the early packaged-public restart regression campaign beside the external preflight evidence. Paths named for evaluator execution in this unit are relative to the separate `fret-workbench-validation` repository and live outside the Fret workspace.
- **Approach:** Stage the proposed early public roots, derive their dependency closure, and package that candidate graph with unmodified `cargo package` archives in a clean local registry that preserves real package names, features, checksums, and dependency edges. A root becomes U24a-admitted only after its packaged journey passes. Because pre-publication package manifests still name crates.io, U24a alone may use a harness-scoped `.cargo/config.toml` with `[source.crates-io] replace-with = "fret-local"`. That registry mirrors the complete locked dependency closure: unmodified Fret package archives plus byte-identical/checksum-verified crates.io archives and index metadata for every third-party dependency selected by the lockfile. Path/Git dependencies, `[patch]`, workspace inheritance, copied source, manifest rewriting, private tools, and consumer shims remain forbidden. A cold author uses only `fret` and `fret::testing` for the TestApp journey and builds/runs the U15b native executable with a root View, stateful child, Resource, Task, Dialog, Window close, and supervised rebuild/restart. The same packaged executable runs the checked-in corpus and records an early public-path restart p50/p95/raw regression baseline for startup and recovery usability. It is not the final R33 comparator because U11b must measure restart and patch against one post-U9b source, lockfile, toolchain, profile, machine, and harness. A separately packaged crate defines one custom `ExtensionPoint`, contributes a Resource, command, menu, and U15a's official panel descriptor through `fret-docking`'s `extension-contract`-only profile, and exercises conflict, replace, and uninstall through public APIs. The evaluator receives public docs and corpus but no authoring help, private type names, repository checkout, or framework source. Validate every root admitted to the early closure against one of those journeys and remove an unneeded root; future web, recipe, docking, workspace, editor, diagnostics, or workbench roots remain proposed/unadmitted until their owning unit supplies evidence, and U24b alone validates every final root. Block U16/U21/U22 and U25 on zero unresolved Blocker/High findings; architecture findings revise the contract rather than become migration workarounds.
- **Execution note:** This is real packaged native startup and product/API evidence, but not web, in-process patch, crates.io publication, or future-version upgrade proof. It owns AE14's early TestApp/native/Extension judgment and the early packaged-public restart regression baseline; U11b owns the final R33 paired comparison, and U24b closes AE14 only after the final native and web starter journeys both exist.
- **Patterns to follow:** Registry isolation, evaluator scoring, and evidence ledger in `docs/plans/2026-07-12-001-refactor-external-workbench-validation-plan.md`; U15a's frozen public corpus; U15b's native startup; current `cargo package` release closure tooling.
- **Test scenarios:**
  1. Every consumed Fret package comes from an unmodified archive in the designated local registry; exactly one harness-scoped crates.io replacement points to a full locked mirror whose third-party archives and index checksums match crates.io. A missing/mutated mirror entry, path, Git, `[patch]`, workspace inheritance, manifest rewriting, copied source, extra source replacement, or unpublished dependency fails the gate.
  2. A cold evaluator completes the TestApp/TestWindow root, Entity/View update, direct RenderOnce child composition, scoped Resource read/update, owned Task cancellation, and Subscription drain journeys from published rustdoc and the public corpus only.
  3. The evaluator builds and runs the native executable, opens/closes a Dialog, closes the Window, makes one controlled source edit, and observes either build-failure continuity or one named supervised restart to the first committed frame.
  4. The third-party Extension installs a scoped Resource, command, menu, custom ExtensionPoint value, and official panel descriptor through the `extension-contract`-only profile; its resolved graph contains no `legacy-runtime`, Model/UiHost, UI, host, or renderer dependency. A staged conflict leaves the live graph unchanged, replacement swaps one contribution snapshot, and uninstall leaves no owner residue.
  5. The evaluator can diagnose missing Resource, invalid scope, Extension conflict, stale Entity, task cancellation, stale Subscription, build failure, and restart failure without importing private registry/runtime types.
  6. The TestApp/native/Extension call-site corpus satisfies AE14's early scorecard, and any unexplained wrapper, derive, generic, context, conversion, or advanced import is recorded as Blocker/High rather than normalized as documentation debt.
  7. Every root admitted to U24a's early closure maps to a demonstrated journey; Cargo metadata computes that closure, while a future root without its later journey remains proposed/unadmitted rather than weakening this gate.
  8. The packaged public native executable reruns every checked-in restart corpus on the same machine, archives raw samples, and replaces the historical proxy with an early public-path regression baseline. U11b must not use it as the final R33 comparator; that unit records a new paired restart-versus-patch campaign on one post-U9b graph.
  9. A no-assistance evaluator record captures elapsed time, searches, detours, needed clarifications, and every ceremony difference from the pinned GPUI counterpart; an unexplained Blocker/High blocks migration.
- **Verification:** TestApp, native executable, and third-party Extension consumers build and run from packaged artifacts; every early admitted root is journey-backed; the early packaged-public restart regression baseline is archived; the evidence ledger has no unresolved Blocker/High finding; and only then may broad migration or in-process disposition work begin.

### U14b. Close native/web interaction-owner parity

- **Goal:** Complete the shared interaction-owner boundaries across native and web after both hosts exist, without turning the early Dialog slice into a monolithic component abstraction.
- **Requirements:** R1-R6, R23-R29; F2, F8; AE1-AE2, AE10-AE11.
- **Dependencies:** U13, U14a, U19.
- **Files:** Extend `ecosystem/fret-ui-headless/`, `ecosystem/fret-ui-primitives/`, and focused recipe tests for menu, select, popover, roving focus, typeahead, dismissal, placement, focus restoration, inertness, and browser accessibility action parity. Keep DataTable and broad recipe migration in U16. Keep `ecosystem/fret-ui-kit/` frozen for unmigrated consumers only until U9b.
- **Approach:** Reuse the U14a owner boundaries rather than building a super-menu or all-purpose overlay abstraction. Extract only state machines and design-system-neutral composition proven common by multiple families; keep family semantics in recipes. Native and web execute the same headless/primitives contracts through their host-neutral event and semantics ports. No new dependency may enter `fret-ui-kit`, and no old API forwards into the new owners.
- **Test scenarios:**
  1. Dialog, menu, select, and popover preserve topmost dismissal, modal inertness, focus trap/restore, roving/typeahead, keyboard activation, placement, and semantics outcomes on native and web.
  2. Browser accessibility invoke/value/scroll/text-selection actions enter the same UI-owned coordinator as native interaction and stale identities fail closed.
  3. Headless crates remain UI/host/recipe-free; primitives remain recipe-free; recipes do not enter kernel or host layers.
  4. Stable selectors and bounded diagnostics bundles prove parity without a source parser or a single super-abstraction.
- **Verification:** Each shared interaction mechanism has one final owner, native/web parity is closed for the supported primitive families, and U16 can migrate recipes without changing kernel or context capabilities.

### U15c. Compose public web startup and full-reload journey

- **Goal:** Give the mature web host one public startup-to-root and deterministic full-reload journey without exposing raw host, renderer, or in-process Rust patch machinery.
- **Requirements:** R1, R23-R24, R29, R31, R34; F1, F3; AE3, AE14 (web input only), AE15 (web-reload branch only).
- **Dependencies:** U14b, U15a, U19.
- **Files:** Modify the public web builder and host/backend selection in `ecosystem/fret/`, `crates/fret-host-web/`, and `crates/fretboard/`. Extend the public web startup corpus, browser accessibility fixtures, and current teaching surfaces.
- **Approach:** The web flow uses the same facade, root View, Resources, Extensions, Tasks, Subscriptions, interaction owners, and diagnostics as native. Rust changes use U19's deterministic full reload and restore only the R34 durable recovery state. Data-only Resource refresh remains independent. Web never presents a Subsecond apply or `PreparedPatch` claim.
- **Test scenarios:**
  1. A web application reaches the same root View from `fret` without raw renderer, host, Application, bootstrap, or runner construction in application code.
  2. A successful Rust rebuild produces exactly one full reload; a failed build leaves the current page running with an actionable error.
  3. Focus, selection, scroll, IME, overlay, DOM/ARIA, and accessibility-action outcomes follow the R34 web continuity contract.
  4. Starter, rustdoc, diagnostics, and CLI output teach the same authoring language as native and reject removed legacy entrypoints.
- **Verification:** The public web starter exercises the vNext-only facade, interaction owners, browser host, and deterministic full reload before U22 migrates current apps and docs.

### U16. Migrate shared component and recipe consumers

- **Goal:** Move shared component-policy and recipe crates onto the U14a/U14b owners without redesigning their public behavior or deleting the frozen old crate before its final consumers reach zero.
- **Requirements:** R1-R6, R23-R29; F2, F8; AE1-AE2, AE10-AE11.
- **Dependencies:** U14b, U15a, U24a.
- **Files:** Migrate manifests and source in `ecosystem/fret-ui-headless/`, `ecosystem/fret-ui-primitives/`, and the editor-workbench recipe surface in `ecosystem/fret-ui-shadcn/`, plus shared component-policy modules still rooted in `ecosystem/fret-ui-kit/`. Create or extend vNext authoring and interaction tests in each migrated crate, including `ecosystem/fret-ui-shadcn/tests/vnext_authoring.rs`. Keep `ecosystem/fret-ui-material3/`, `ecosystem/fret-genui-shadcn/`, and `ecosystem/fret-ui-magic/` classified as deferred-ecosystem/non-V1 while extracting any behavior oracle still required by the active cohort; U23 must reclassify any remaining old-generation package to delete before removal. Drive each migrated root to zero retired-rule debt.
- **Approach:** Migrate by dependency-ordered family: headless state, design-system-neutral primitives, then the editor-workbench shadcn recipes. Each family lands only after its behavior fixtures pass and its root has zero old conversion/AppUi/ui-kit imports. Preserve APG/Radix/Floating UI semantics and visual baselines; do not merge recipes or redesign components to make the migration shorter. Keep `fret-ui-kit` isolated only until U9b deletes it with the final direct state-API consumers; no new dependency may enter it. Material, generated, and magic recipes are not mechanically ported or retained as active legacy islands; U23 removes any deferred package source that still depends on the retired generation.
- **Execution note:** Keep each family independently buildable and reach zero retired-rule debt in the same change. Do not create old-to-new forwarding traits or re-exports.
- **Patterns to follow:** Source-alignment and diagnostics fixtures already owned by the recipe crates; interaction boundaries in `docs/reference-stack-ui-behavior.md`; the U14a/U14b overlay, focus, inertness, and target-parity suites.
- **Test scenarios:**
  1. Every migrated family accepts direct RenderOnce/IntoElement children and contains no host generic, AppUi, conversion macro, raw ElementContext, or ui-kit dependency.
  2. Dialog, menu, select, popover, tooltip, form, table, and navigation families preserve keyboard, focus, dismissal, semantics, placement, and stable selector outcomes.
  3. Native and browser recipe fixtures exercise nested topmost dismissal, modal inertness, composed focus scopes, and missing-trigger fallback through the shared primitives.
  4. The shadcn editor-workbench recipes preserve their existing screenshots and performance budgets without moving visual policy into kernel or primitives; Material, generated, and magic packages are absent from the V1 cohort and are marked for U23 reclassification/deletion if they still depend on the retired generation.
  5. Each completed crate has zero retired-name uses; adding a new ui-kit edge or compatibility re-export fails CI.
- **Verification:** Shared component/recipe roots are vNext-only and green, dependency direction remains headless -> primitives -> recipes, and the remaining ui-kit reverse-dependency ledger contains only later U21/U22 roots.

### U21. Migrate state, service, workspace, docking, and editor ecosystems

- **Goal:** Move domain ecosystems to Entity/Resource/Extension/Task in explicit dependency waves while preserving editor-grade behavior and avoiding peripheral feature redesign.
- **Requirements:** R1-R18, R23-R30, R32; F1, F3-F5, F8, F10; AE3-AE6, AE10-AE13, AE16.
- **Dependencies:** U15a, U16, U24a.
- **Files:** Migrate manifests, source, and focused tests in the editor-workbench cohort: `ecosystem/fret-executor/`, `ecosystem/fret-interaction/`, `ecosystem/fret-authoring/`, `ecosystem/fret-query/`, `ecosystem/fret-mutation/`, `ecosystem/fret-router/`, `ecosystem/fret-router-ui/`, `ecosystem/fret-ui-assets/`, `ecosystem/fret-icons/`, `ecosystem/fret-icons-lucide/`, `ecosystem/fret-icons-radix/`, `ecosystem/fret-dnd/`, `ecosystem/fret-undo/`, `ecosystem/fret-viewport-tooling/`, `ecosystem/fret-docking/`, `ecosystem/fret-workspace/`, `ecosystem/fret-code-editor-buffer/`, `ecosystem/fret-code-editor-view/`, and `ecosystem/fret-ui-editor/`. Add cross-crate vNext probes under `ecosystem/fret-workspace/tests/vnext_lifecycle.rs`, `ecosystem/fret-docking/tests/vnext_extension.rs`, and `ecosystem/fret-ui-editor/tests/vnext_binding.rs`. Keep Plot, chart, AI, node, and other peripheral experiments classified as deferred-ecosystem/non-V1 rather than porting them here; extract only behavior evidence required by the active cohort, and require U23 to reclassify/delete any package still tied to the retired generation.
- **Approach:** Use waves: execution/interaction; query/mutation/router; assets/icons/config-like services; DND/undo/viewport; docking/workspace; editor buffers/views/bindings. Replace independent Model handles with `Entity<T>` when dynamic identity, weak ownership, or last-strong-release is required; use scoped Resource only for ambient/shared state and services. Public controlled controls and recipes accept a typed Entity-derived input, normally borrowing the strong `Entity<T>` when the author must retain ownership, and lower to a code-free ID only inside the frame transaction. Do not introduce a raw untyped identity bridge for the U9b migration: that would erase type inference and turn a wrong state type into a runtime stale-binding failure. Install commands, panels, docking factories, asset providers, and editor services through attributable Extensions. The docking wave implements the final runtime above U15a's permanent `extension-contract` profile, makes that implementation the normal feature path, and deletes the temporary `legacy-runtime` feature and allowance. Peripheral domain experiments are neither migrated nor released in the first V1 cohort.
- **Execution note:** Characterize each wave before changing ownership. A wave is complete only when behavior evidence and old-name count both close.
- **Patterns to follow:** Workspace, DataTable, and editor-binding probes in `docs/audits/gpui-ergonomics-boundary-audit-2026-07.md`; current docking graph semantics; query/mutation behavior matrices and editor buffer/view tests.
- **Test scenarios:**
  1. Query/mutation pending, success, empty, refetch, failure, retry, cancellation, toast, keyboard retry, and focus restore run through Resource/Task without AppUi or detached work.
  2. Multiple same-type editor buffers/views retain independent Entity identity, weak handles invalidate at last release, and observations rerender only dependents.
  3. Workspace tear-out and reattach preserve Entity state, re-resolve Window Resources, cancel old Window subscriptions, and retain the docking graph without host-specific state.
  4. Extension install/replace/uninstall attributes commands, menus, panels, docking factories, assets, icons, and services; conflicts and cascade teardown match U5.
  5. Router, DND, undo, viewport, editor input/IME, selection, diagnostics, and persistence outcomes preserve existing selectors and domain-owned behavior and performance gates.
  6. Each named ecosystem root reaches zero Model/Global/Plugin/AppUi/ui-kit/installer uses before it is declared migrated; a cross-wave stale result cannot mutate a closed scope or Entity.
  7. Package disposition rejects Plot, chart, AI, node, and other peripheral experiments from the V1 cohort; no `0.2` wrapper or forwarding package is emitted, and any package still tied to the retired generation is scheduled for U23 deletion rather than exclusion as broken source.
  8. Controlled component compile fixtures infer the expected `Entity<T>` value type through the public constructor, reject a wrong `T`, and prove that no public raw-ID seam can compile a mismatched state value that fails only at runtime.
- **Verification:** Every named and U2-ledger-classified ecosystem wave is vNext-only, editor/workspace/docking probes preserve behavior, public controlled-state seams remain typed through lowering, and the remaining old-crate consumers are limited to U22 app/doc roots.

### U22. Migrate apps, examples, scaffolds, gallery, and current documentation

- **Goal:** Make every executable teaching surface and public workflow use the frozen vNext corpus, including apps excluded from default members and both target hosts.
- **Requirements:** R1-R6, R23-R35; F1-F11; AE1-AE5, AE10-AE17.
- **Dependencies:** U15b, U15c, U16, U19, U21, U24a.
- **Files:** Migrate all manifests and source under `apps/`, with explicit coverage for `apps/fret-examples/`, `apps/fret-cookbook/`, `apps/fret-demo/`, `apps/fret-demo-web/`, `apps/fret-editor/`, `apps/fret-ui-gallery/`, `apps/fret-ui-gallery-web/`, and `apps/fretboard/`. Modify `crates/fretboard/src/scaffold/`, `crates/fretboard/src/cli/help.rs`, `README.md`, `docs/README.md`, `docs/examples/README.md`, `docs/crate-usage-guide.md`, `docs/ui-closure-map.md`, `docs/adr/README.md`, ADRs 0334-0344, `docs/workspace-shell.md`, `docs/shadcn-declarative-progress.md`, crate rustdocs, current diagnostics scripts, and snippet/source-policy gates. Move scaffold sources out of Rust string literals into normal template files. Add `crates/fretboard/tests/vnext_scaffolds.rs` and reuse the downstream vNext facade fixture for public authoring compilation.
- **Approach:** Generate every taught example from or validate it against U15b's native and U15c's web startup-to-root corpora. Migrate apps in waves: minimal first contact; examples/cookbook; demo/editor/devtools; stress/diagnostic apps; gallery native/web/mobile; scaffolds and current docs. Preserve stable `test_id`, behavior bundles, screenshots, and CLI semantics. Validate public examples by compiling them, generated scaffolds by compiling their real output, and navigation with a small link/path checker; do not add another keyword parser or `contains(...)` policy suite. Superseded ADRs remain readable; obsolete execution plans are deleted after absorption, with Git/wiki retained for forensic lookup.
- **Execution note:** Apps outside `default-members` are first-class gates. Do not accept a green workspace default set as evidence that the migration is complete.
- **Patterns to follow:** Public scripts under `tools/diag-scripts/public-app/`; gallery campaigns and source-tree policy tooling; existing scaffold compile validation in `crates/fretboard`.
- **Test scenarios:**
  1. First-hour starter, settings/dialog second-hour flow, Workspace shell, DataTable, and editor binding compile using only the taught surface and preserve focus, keyboard, command, state, semantics, persistence, and selectors.
  2. Every public scaffold builds native and web in a clean temporary directory, reaches one root through the frozen startup path, and contains no private workspace path or old API.
  3. Every app crate, including those outside default members, compiles explicitly; representative native/web diagnostics, accessibility traces, screenshots, and performance bundles remain stable.
  4. Public web development performs U19 full reload for Rust changes and data-only reload where supported; public native development performs the U11a named supervised restart until U11b and U24b enable the in-process disposition.
  5. Current docs, rustdoc, snippets, CLI help, diagnostics scripts, and generated templates contain no canonical old path or second authoring language; historical files are correctly classified.
  6. Each app/doc wave reaches zero old-name/old-crate uses, leaving the reverse-dependency graph ready for U20/U23.
- **Verification:** All executable and teaching roots are vNext-only, public native/web/scaffold workflows pass from clean directories, diagnostics selectors remain stable, and old crate reverse dependencies are zero outside the packages scheduled for deletion.

### U9b. Retire the generic element-state generation

- **Goal:** Physically remove the implicit element-local state doctrine after every retained consumer has either moved to its final owner or been deleted.
- **Requirements:** R1-R6, R14-R16, R25, R27-R30, R34; F8; AE1-AE5, AE7, AE10-AE11, AE15.
- **Dependencies:** U9a, U9c, U16, U21-U22.
- **Files:** Delete `LegacyTypedValue`, `WindowElementState.rendered_state`, `WindowElementState.next_state`, `ElementStateKey`, generic state-access/cache-membership products, `ElementContext::{root_state,slot_state,keyed_slot_state,state_for,local_model,local_model_keyed,model_for,inherited_state}`, the legacy element-state type registry in `crates/fret-runtime/src/application/legacy_element_state.rs`, generic state teardown helpers, retained virtual-list row/range/key callbacks, pending post-mount mini-reconcile queues, ownerless keep-alive roots, and tests that assert the retired two-frame `Any` or mini-reconcile implementation. Delete `ecosystem/fret-ui-kit/` and the remaining legacy-owner manifest edges identified by the zero-consumer ledger; U15a has already removed the legacy modules from packaged `fret`. Delete `tools/check_u9_retained_state_debt.py` and every reference to it in the same change. Modify retained behavior tests to prove Entity identity, HandlerId generation, `VirtualWindowProduct`, exact placement/list membership, sealed kernel membership, interaction continuity, and exact teardown instead of the deleted containers.
- **Approach:** Treat U14a/U14b/U16/U21/U22 as the migration waves for this unit. After U22 proves every remaining current teaching surface is migrated, U9b deletes the last direct state-API and retained virtual-list compatibility consumers in the same atomic cut rather than leaving `fret-ui-kit`, generic callbacks, or mini-reconcile for U23. Stateful user and component data moves to explicitly owned `Entity<View>` state; shared ambient or cross-epoch data moves to an exact scoped Resource; callback code moves to publication-owned handlers; lexical context uses the counted provider path; virtualized rows use U9c's frame-local placement rendering and code-free product; headless policy owns component state machines; focus/selection/scroll continuity uses the sealed interaction snapshot. Extract the behavior worth keeping from frozen `fret-ui-kit`, old gallery examples, and deferred ecosystem packages, then delete or defer those consumers rather than mechanically translating every hidden slot. No retained `Any`, universal `TypeMap`, raw state ID, inferred owner, compatibility adapter, retained row builder, or implicit Entity creation may replace the old API.
- **Execution note:** The consumer ledger is a migration inventory, not a source-language safety proof. Use direct `rg` during the wave, rustc compile failures for the removed public surface, and real behavior tests for retained contracts. Do not add another parser, call graph, receiver inference engine, or duplicated fixture matrix. U9b must finish before any production Subsecond accept path can be enabled, even if U10b's fake-engine coordinator and U11a's supervised restart path are already implemented.
- **Patterns to follow:** Explicit Entity ownership in ADR 0334; code ownership and old-epoch zero in ADR 0336; sealed phase products in ADR 0342; placement-owned virtual windowing in ADR 0343; atomic publication and interaction patching in ADR 0344.
- **Test scenarios:**
  1. Every retained shared component, recipe, domain crate, app, scaffold, snippet, and current doc compiles without the removed element-state and Model-rooting APIs; removed APIs fail to import from downstream Rust code.
  2. Stateful children preserve identity and controlled behavior through explicit Entity ownership; Window/Workspace shared values resolve through scoped Resources; no wrong state type can survive until a runtime downcast.
  3. Real pointer, keyboard, text input, command, timer, accessibility, drag, layer, roving, Canvas, and virtual-row paths contain no generic state lookup, retained row factory, or post-mount mini-reconcile and preserve their existing user-visible outcomes through their final owners.
  4. View-cache and retained-subtree reuse preserve only exhaustive kernel membership, code-free handler IDs, and identity/layout/environment products; no generic state key can be recorded, adopted, touched, or resurrected.
  5. The full retained workspace and explicit app profiles pass after the legacy type registry, both maps, generic access functions, retained callbacks, pending mini-reconcile, ownerless keep-alive roots, obsolete implementation tests, temporary debt checker, `fret-ui-kit`, and direct legacy-owner consumers are absent.
- **Verification:** The source tree contains no generic retained element-state generation, retained virtual-list compatibility lifecycle, direct legacy state consumer, or migration-only checker; the twelve-noun public control plane is the only taught state doctrine; retained products are code-free or generational; old-epoch zero has no legacy UI exception; U23 can remove only the remaining old API crates without discovering another state owner.

### U11b. Adapt Subsecond behind the final safety gate

- **Goal:** Keep the Subsecond adapter isolated and prove its contract only after the generic retained-state generation is gone, with an explicit eligible-pending-final-validation or disabled production disposition.
- **Requirements:** R19-R24, R33-R35; F6-F7; AE7-AE9, AE15, AE17.
- **Dependencies:** U9b, U10b, U11a, U13, U23, U25.
- **Files:** Create `crates/fret-live-subsecond/Cargo.toml`, `crates/fret-live-subsecond/src/lib.rs`, `crates/fret-live-subsecond/src/adapter.rs`, `crates/fret-live-subsecond/src/protocol.rs`, `crates/fret-live-subsecond/src/session_budget.rs`, and `crates/fret-live-subsecond/tests/adapter_contract.rs`. Create `crates/fretboard/tests/native_hotpatch.rs`, update the hotpatch smoke fixture, add a focused internal `fret` native-live test composition module, and update `tools/vnext/live_code_latency_baseline.toml` with the final paired disposition evidence. Ordinary `fret` and `fret-host-winit` profiles must not depend on or name this crate.
- **Approach:** `fret-live-subsecond` implements U10b's `PatchEngine` contract, owns the repository's only raw `subsecond::apply_patch` call, consumes only the immutable staged payload from `PreparedPatch`, and returns an explicit commit outcome. It never registers patch-domain handlers in Subsecond's permanent handler vector and may not reopen a mutable artifact path. After U23, the isolated test composition may inject the engine to measure R33 and the R34 matrix against the destructive final source topology. The final R33 campaign pins one source commit, `Cargo.lock`, toolchain, build profile, machine, and harness, then alternates supervised-restart and in-process-patch samples for every corpus entry so both distributions observe the same final code and dependency graph. Zero censored samples and both relative thresholds are mandatory. U24a's earlier packaged restart campaign is retained as a public-path regression baseline but is not substituted into this paired comparison. Passing R33 records `EligiblePendingFinalValidation`; failing either threshold, any safety cap, or the final retained-state contract records `DisabledByDisposition` and routes public development to U11a. Neither result exposes production in-process composition: U24b must still validate the exact final packaged graph before U17 may publish an explicit opt-in profile. Record patch count, bytes/mapped estimate, session age, resident-memory characterization, and R33 latency. On wasm there is no adapter composition.
- **Test scenarios:**
  1. Source policy finds one raw apply callsite, no default `mem::forget` of UI state, no patch-domain Subsecond handler registration, and no adapter dependency in ordinary host/facade profiles.
  2. A vNext-only final-state fixture with no legacy blocker consumes the staged tip payload, completes one rebuild, preserves only the in-process R34 matrix, stales old handlers, and leaves old owner/task/subscription census zero.
  3. Missing library, invalid jump table, engine error, or unknown commit outcome follows U10b's post-`Closing` restart semantics and quarantines the failed PatchId through U10a's supervised recovery outcome.
  4. With a configured limit of N, N accepted patches report accumulated non-reclaimable growth and patch N+1 triggers planned restart before apply.
  5. Repeated edits alternate supervised restart and in-process patch on the same post-U23 source commit, lockfile, toolchain, profile, machine, and harness. They record `EligiblePendingFinalValidation` only when both R33 thresholds pass with zero censored samples and every safety cap passes; otherwise the adapter records `DisabledByDisposition` and U11a remains the public developer loop. No public profile exists before U24b.
- **Verification:** Adapter isolation, staged-payload identity, failure/restart, session-cap, and disposition tests pass. U11b is complete with either `EligiblePendingFinalValidation` or `DisabledByDisposition`; only the former permits U24b to exercise an opt-in in-process package path, and only U24b plus U17 may authorize its publication.

### U20. Delete the old host stack and its aggregate dependents

- **Goal:** Remove the obsolete target aggregation and the two legacy aggregate crates that depend on it only after native and web hosts are independently green and every consumer has moved.
- **Requirements:** R1, R23-R30; F8; AE11.
- **Dependencies:** U9b, U13, U19, U22.
- **Files:** Delete `crates/fret-platform-native/`, `crates/fret-platform-web/`, `crates/fret-runner-winit/`, `crates/fret-runner-web/`, `crates/fret-launch/`, `ecosystem/fret-bootstrap/`, and `crates/fret-framework/`. Remove their workspace members, dependency aliases, features, CI/release lists, scaffolds, and current-doc references. Update `tools/vnext/package_disposition.toml`, `tools/check_vnext_topology.py`, `tools/test_check_vnext_topology.py`, `tools/check_layering.py`, `tools/test_check_layering.py`, release closure tooling, and native/web host profile tests.
- **Approach:** Require a zero external reverse-dependency ledger for all seven packages across manifests, source, features, build scripts, CI, release configuration, scaffolds, and current docs, then delete bootstrap/framework before the host packages they reference. Move no behavior during deletion; any discovered live host capability returns to U13 or U19, while a bootstrap/framework capability returns to U15a/U15b/U15c, and either blocks this unit. Keep portable `fret-platform`, both new hosts, direct advanced-crate assembly, and the `fret` facade as the only final entry boundaries.
- **Execution note:** This is a destructive topology unit. Start only after U22 evidence proves all consumers use the new hosts.
- **Patterns to follow:** U2 package-disposition and topology gates; release closure tooling; target profile tests established by U13/U19.
- **Test scenarios:**
  1. The seven-package deletion set has zero reverse dependencies from outside the set and zero active feature, CI, scaffold, release, source, or current-doc references; bootstrap/framework are deleted first, after which each host package has literal zero reverse dependencies before its filesystem deletion.
  2. Native and web public fixtures compile and run through `fret-host-winit` and `fret-host-web` after the old packages are absent.
  3. Portable profiles still contain no winit/web-sys/wgpu/Subsecond dependencies, and exactly one compatible target host is selected by facade composition.
  4. The public topology validator rejects an old aggregate/host package or launch/runner symbol with vNext migration guidance; a direct Cargo `^0.2` dependency on a deleted package has no matching release and cannot resolve a forwarding crate.
  5. Release closure contains no `0.2` package entry for a deleted crate and no active tooling assumes its directory exists.
- **Verification:** All seven old aggregate/host packages are physically absent, both target workflows and direct advanced-crate assembly remain green, and topology/release gates prevent their resurrection.

### U23. Delete the old API generation and remaining compatibility owners

- **Goal:** Perform the final coordinated removal after every consumer and renderer class is closed, leaving one implementation and no temporary compatibility surface.
- **Requirements:** R1-R30; F8; AE10-AE11.
- **Dependencies:** U9b, U9c, U18, U20-U22, U24a.
- **Files:** Delete `crates/fret-app/` and `crates/fret-render-core/`. Verify `crates/fret-ui-app/` is already absent from U7 and `ecosystem/fret-ui-kit/` is already absent from U9b. Reclassify to delete and remove every deferred-ecosystem package that still depends on the retired generation, including the Material/generated/magic and Plot/chart/AI/node families named by U16/U21's final disposition ledger. Delete remaining retired definitions and modules from `crates/fret-runtime/`, `crates/fret-ui/`, and `ecosystem/fret/`; remove `Ui`, `AppUi`, `UiChild`, `IntoUiElement`, `IntoUiElementInExt`, `UiBuilder`, `UiPatchTarget`, public Model/Global, Plugin/PluginRegistrar, InstallIntoApp, FnDriver/UiAppDriver, UiHost, compatibility features, and every temporary dependency allowance. Delete the remaining aggregate legacy-surface gate and its synthetic tests once migration debt reaches zero; the retention checker must already have retired with U9b. Finalize small public compile-fail fixtures, `tools/test_check_vnext_topology.py`, workspace manifests, release metadata, and current architecture indexes.
- **Approach:** Run the zero-consumer/deletion ledger before each remaining package removal, then remove old definitions in one coordinated final generation cut. U23 verifies, rather than re-deletes, the U7/U9b package removals. Extract required behavior fixtures before deleting a deferred experiment, but use Git and immutable evidence as its archive; do not keep a non-workspace 0.1 source island. Do not publish tombstone packages, deprecated aliases, forwarding traits, compatibility crates, or old-to-new adapters. Preserve historical `0.1` registry artifacts and historical documents; current code and documentation recognize only vNext.
- **Execution note:** Any nonzero consumer, renderer fallback, missing behavior oracle, or required capability blocks deletion and returns work to its owning unit. Do not weaken the ledger to complete this unit.
- **Patterns to follow:** U2 source/topology policies, U18 render closure ledger, U20 destructive package removal, and the bidirectional ADR supersession map from U1.
- **Test scenarios:**
  1. Every deleted package and retired symbol has zero manifest, feature, source, CI, scaffold, release, current-doc, and generated-code references before removal; the disposition ledger names no deferred old-generation source island.
  2. Downstream compile-fail fixtures cannot import or implement any retired authoring, state, extension, driver, host, facade, or renderer symbol and point to the owning vNext concept.
  3. No compatibility feature, forwarding alias/trait, public adapter, tombstone crate, expanded allowlist, or abandoned migration module remains.
  4. The full active workspace and every explicit app/target profile compile and pass after old package directories, deferred old-generation experiments, and API modules are absent.
  5. `cargo metadata` for every supported public profile contains one coherent generation and no deleted package; historical `0.1` packages cannot enter a supported `0.2` graph.
  6. ADR alignment and current architecture indexes cite final code owners, while superseded ADRs and Git/wiki history are not mistaken for active surface evidence.
- **Verification:** The active source tree contains only vNext owners, all temporary allowances are zero and removed, no excluded legacy package remains as hidden build debt, full behavior/performance gates remain green, and no old surface can be reintroduced without failing ordinary CI.

### U24b. Validate the final packaged graph before publication

- **Goal:** Prove the destructive final graph, including its restart and conditional in-process-patch outcomes, from packaged artifacts before any registry credential or publication workflow exists.
- **Requirements:** R30-R35; F6-F7, F11; AE12, AE14-AE17.
- **Dependencies:** U9b, U11b, U15b, U15c, U20, U23.
- **Files:** Extend `tools/vnext/external_preflight/`, `tools/fixtures/vnext-cold-author/`, `tools/fixtures/vnext-native-startup/`, `tools/fixtures/vnext-third-party-extension/`, and `crates/fretboard/tests/external_package_preflight.rs` with final-graph profiles. Create final-graph evidence and restart/reload/live-code fixtures under `docs/validation/external-workbench/`. Freeze the final `v1_release_roots` and release-wave input in `tools/vnext/package_disposition.toml`; update release-closure inputs used to reject every removed, deferred, undeclared, or journey-less root.
- **Approach:** Perform one final package-disposition transition: remove every unproven proposed root, admit every remaining root whose native, web, Extension, diagnostics, or workbench journey passed, derive the exact support closure from Cargo metadata, and freeze both roots and closure. No sidecar root list or second handwritten closure is permitted. Repackage only that cohort into the clean local registry with no source rewriting outside the harness; an unexpected closure member must be explicitly classified or removed before retry. Exercise the native supervised restart path unconditionally and the web full-reload path through U15c. Exercise the native in-process adapter only if U11b has a valid paired R33 campaign and all caps pass, then validate that eligibility against this final packaged graph without recomputing the comparison from a different source graph. In all modes prove R34's recovery contract, old-epoch census closure where applicable, stale-handler rejection, Window close, and failure recovery. This gate is the last point to correct a final-graph lifecycle, authoring, package, or accessibility failure; it has no registry credentials and cannot publish.
- **Patterns to follow:** U24a archive isolation and candidate-root evidence, U9b deletion evidence, U11a/U11b live-code disposition, U15b/U15c startup corpora, and U23 final topology gate.
- **Test scenarios:**
  1. One ledger transition removes unproven proposals, admits every remaining journey-backed root, derives the Cargo support closure, and freezes both sets. The local registry contains only that frozen state; journey-less roots, undeclared closure members, deleted or deferred package names, legacy dependencies, duplicate Fret versions, cross-wave metadata, and any sidecar root list fail resolution.
  2. A final native application updates a View, handler, Resource, Extension, and Window placement; supervised restart preserves only the R34 durable recovery state and rejects stale old-epoch work after relaunch.
  3. If R33 passes, the same packaged final graph performs the supported native in-process structural rebuild, reaches old-epoch zero, restores the allowed R34 interaction patch, and rejects a stale HandlerId after publication replacement. If R33 does not pass, the adapter remains unavailable and the fixture asserts the named restart disposition.
  4. A Window close, owner drop panic, unsupported authenticated patch candidate, and invalid/wrong-session candidate leave the correct mode-specific recovery outcome. Invalid input never changes epoch, child PID, or restart count.
  5. The final third-party Extension, accessibility action path, IME path, and current scaffold use only public packages and preserve their final expected outcomes without a workspace checkout.
- **Verification:** A clean final package graph passes the native restart path, conditional native in-process path, web full-reload path, Extension, interaction, accessibility, IME, and deletion gates before U17 can create or receive release authority.

<a id="u17-vnext-v1-handoff"></a>

### U17. Publish coherent editor-workbench `0.2` V1 and hand off external validation

- **Goal:** Publish the declared editor-workbench vNext cohort, prove its registry-only cold start and public developer loop, freeze it as external V1, and hand later upgrade/positioning work to the existing external plan.
- **Requirements:** R29-R35; F9; AE12, AE15-AE17.
- **Dependencies:** U24b.
- **Files:** Consume the U24b-frozen `v1_release_roots` in `tools/vnext/package_disposition.toml`; modify `release-plz.toml`, workspace package versions/manifests, `tools/release_closure_check.py`, `tools/release_wave_registry_status.py`, public scaffold registry checks, release workflows, `docs/validation/external-workbench/`, and `docs/plans/2026-07-12-001-refactor-external-workbench-validation-plan.md`; create `tools/test_release_closure_check.py` and `tools/test_release_wave_registry_status.py`. External workbench paths in this unit are relative to the separate `fret-workbench-validation` repository: `Cargo.toml`, `Cargo.lock`, `.github/workflows/ci.yml`, application source, diagnostics scripts, hotpatch/restart fixtures, V1 baseline tag, and evidence ledger.
- **Approach:** Consume the immutable release roots frozen by U24b and derive their exact package DAG through Cargo metadata; U17 cannot add a root, widen the cohort, or infer publication scope from generic `publish = true` flags. Create one immutable release-wave manifest that binds those roots and closure to the shared wave ID/exact version, archive checksums, features, docs/scaffold evidence, protected source commit/tag, clean-tree proof, `Cargo.lock` and source checksums, toolchain identity, package file lists, and build-workflow identity. Build each archive once on an isolated release runner and publish that exact archive; preserve a signed or platform-verifiable provenance attestation. Before packaging, rewrite every published Fret-to-Fret edge to exact `=<wave version>` and verify `package.metadata.fret.release-wave` agrees across the cohort closure, then publish only that cohort in dependency order. The registry-status ledger reconciles before each publish: an identical already-published checksum is idempotently recorded, a transient failure resumes only unpublished nodes, and no retry overwrites or yanks an artifact. If a semantic or metadata defect is found in an immutable published node, abort that candidate baseline, advance the patch version/wave ID, update every exact internal edge, and publish the entire declared cohort as one corrected wave; only the first fully coherent cohort may become V1. The public validator rejects any lock graph containing a partial-wave package, duplicate Fret versions, or mismatched wave metadata, including when a consumer directly pins an old partial version. Do not publish removed or deferred packages, replacement versions of deleted packages, or yanks of historical `0.1` artifacts. Publication uses crates.io trusted publishing/OIDC or an equivalent short-lived single-release credential from a protected environment. Only an explicit release event for the protected source tag can request it; pull requests, forks, `pull_request_target`, and non-release jobs never receive a registry credential. Pin workflow actions to immutable revisions, grant minimum permissions, record crate owners, and maintain credential revocation plus release-incident procedures. Build the independent workbench from registry sources only, verify provenance against the source tag, and tag its immutable lockfile/evidence as vNext V1. Exercise public native restart, conditional in-process patch, and web full-reload flows. Rebase and formally hand the V1 baseline to `docs/plans/2026-07-12-001-refactor-external-workbench-validation-plan.md`, which remains authoritative for a later real V2 upgrade, the full platform/performance matrix, evaluator governance, and final editor/general-purpose positioning decision.
- **Execution note:** U24a and U24b package evidence are necessary preflight but not a substitute for crates.io V1. Before U24b passes, the repository has no automated release or release-PR workflow and no CI job receives registry credentials; `release-plz.toml` is migration inventory only. U17 introduces publication authority only after the final closure, final packaged graph, and provenance gates pass. This unit ends at a coherent, archived V1 and explicit handoff; it does not wait for a future V2 release.
- **Patterns to follow:** Registry-source and independent-repository rules in the external validation plan; release closure and wave tooling; public rather than workspace diagnostics/dev commands.
- **Test scenarios:**
  1. Every Fret package in the external locked dependency graph belongs to the U24b-frozen root closure, has a registry source, the same exact `0.2.x` wave version/metadata, and exact Fret-to-Fret requirements; a new root, journey-less root, undeclared closure member, path, Git, workspace, source replacement, `[patch]`, `0.1`, duplicate version, or cross-wave package fails CI.
  2. The public `fretboard`/release-closure validator rejects deleted package names or a mixed `0.1`/`0.2` graph with migration guidance; separately, a direct Cargo `^0.2` dependency on a deleted package has no matching release and cannot resolve a forwarding crate.
  3. Every public scaffold builds native and web in a clean temporary directory from the released version and matches published rustdoc/API.
  4. Fresh-clone V1 runs the connected workbench workflow, third-party Extension, and public diagnostics without a Fret checkout, `fretboard-dev`, or copied framework source.
  5. The public native loop changes a RenderOnce/View/handler/Extension in the supported tip domain. When R33 passes, it patches in process, preserves the R34 Resource/interaction matrix, and reports old-epoch census zero; when R33 fails, the same edit performs a named supervised rebuild/restart and Subsecond is not exposed as enabled. Unsupported and timeout cases restart in either mode.
  6. Public web development rebuilds and full-reloads deterministically without a Subsecond apply claim, and browser accessibility/action smoke uses the released graph.
  7. The V1 tag, lockfile, API corpus, diagnostics schema, unresolved friction, and handoff revision are immutable inputs for the existing plan's later V1-to-V2 execution.
  8. A simulated mid-wave registry failure resumes from reconciled checksums without republishing completed nodes; a simulated defect in a published node forces a complete next-patch wave, and neither partial wave can satisfy registry closure or enter the V1 lockfile.
  9. An old lockfile or direct dependency pin that tries to combine a partial-wave crate with corrected-wave roots is rejected with both wave IDs and the recovery action, even when Cargo can resolve both versions.
  10. A pull request, fork, `pull_request_target`, manually altered workflow, or non-release job has no registry credential and cannot invoke publication; only the protected release environment can request the short-lived release identity.
  11. A dirty tree, mismatched tag/commit, changed `Cargo.lock`, altered archive file list/checksum, toolchain mismatch, or missing provenance attestation fails before publication and fails independent workbench admission.
- **Verification:** Registry closure, publication authorization, source/build provenance, resumable publication ledger, docs.rs, scaffolds, independent native/web CI, Extension consumption, patch/restart/full-reload evidence, and the archived V1 baseline all use one coherent public editor-workbench wave; the external plan explicitly owns everything after V1.

---

## Verification Contract

Verification is cumulative. A later phase cannot waive an earlier contract gate, and a topology-only change cannot update a behavioral or performance expectation without the ADR named by R25.

Evidence must stay with the system that can actually prove it:

- `rustc` and downstream compile fixtures own visibility, coherence, trait, lifetime, and type facts.
- Rust tests own runtime behavior, unwind, cancellation, ordering, and state-machine facts.
- Cargo metadata owns package identity, feature/target resolution, and dependency-graph facts.
- Repository scripts may orchestrate commands, validate data schemas, compare deterministic artifacts,
  or report an exact temporary migration inventory. They must not infer Rust name resolution, receiver
  types, call graphs, Drop glue, ABI/provenance, or label an approximation as `Safe`.
- A migration-only script names its deletion unit, has no copied semantic oracle, and disappears when
  its exact debt reaches zero. A script is not made trustworthy by adding a parser or more synthetic
  tests for the parser itself.

| Gate | Applies after | Required evidence | Pass condition |
| --- | --- | --- | --- |
| Contract consistency | U1 and every ADR-affecting unit | ADR index/alignment checks, supersession graph, current-doc surface scan | Exactly one active contract exists for authoring, state, extension, code lifetime, live patching, and crate topology; every superseded ADR points both ways and no implementation plan still teaches the old generation. |
| Rust coherence proof | U1, before U8 implementation | Small downstream compile fixtures for `RenderOnce`, primitives, custom advanced elements, and conflicting impl attempts | A downstream `RenderOnce` value composes directly through `.child`/`.children` with no derive or user adapter; the preferred blanket lowering or sole pre-approved invisible carrier preserves that call-site contract; primitive/custom routes and intentional overlap diagnostics remain coherent. |
| Boundary and package roles | U2 and every crate move | `python3 tools/check_layering.py`, `python3 tools/check_vnext_topology.py`, portable/facade dependency profiles, `cargo metadata` comparison | Kernel, backend-neutral render, concrete renderer, native/web host, adapter, diagnostics, policy, and facade edges match ADR 0338; hosts contain no wgpu dependency or type, and deleted-crate references are zero after U9b/U20/U23. |
| Source surface | U2 and every migration wave | `python3 tools/check_surface_policy.py --compare-ref <immutable-checkpoint>` plus compile-pass/fail fixtures | Aggregate retired-rule debt never grows, each completed root reaches zero, and final fixtures cannot import or reintroduce any retired public doctrine. |
| Runtime semantics | U3-U6 | `cargo nextest run -p fret-runtime -p fret-executor` and focused Miri/loom-style model checks where the implementation uses unsafe lifetime or race-sensitive coordination | Entity strong/weak/release, scope teardown, Resource observation/migration, Extension stage/validate/close/swap semantics, owner cancellation, quiescence, late-result rejection, unwind handling, and census accounting match R2 and R7-R18 in debug and release behavior. |
| UI authoring and retention | U7, U8, U9a, U9c, U9b, U14a, U14b, U15a, U15b, U15c, U16, U21-U23 | `cargo nextest run -p fret-ui -p fret-ui-headless -p fret-ui-primitives -p fret-ui-shadcn`, downstream compile fixtures, frame diagnostics, stable screenshot/selector/accessibility probes | All 12 nouns form the sole taught control plane; Entity/View and RenderOnce share one child contract; explicit fragments preserve all roots; component Resource observations target the owning View. At U9a, the vNext publication is code-free and every remaining legacy retained-code path has a runtime-visible blocker. U9c proves code-free virtual-window products plus warmed 10k scan/ready-queue gates. After U9b, no generic retained patch-domain code, callback factory, mini-reconcile, or compatibility exception remains. Nested overlay/focus behavior passes through U14a/U14b. |
| Mode-neutral recovery | U10a, before native/web host recovery | Runtime safe-point, checkpoint, shutdown, first-fault, restart/full-reload outcome, and no-patch-dependency suites | Dispatch/present reaches one bounded safe point; first failure is sticky; cleanup authority remains usable; native restart and web reload consume typed outcomes; ordinary runtime/host/facade profiles contain no manifest, `PreparedPatch`, `PatchEngine`, or Subsecond dependency. |
| Patch manifest trust | U25, before U10b candidate acceptance | Private producer-session tests, public `fretboard` producer tests, Mach-O/ELF/PE fixtures, dependency/root-ABI/static/TLS negative cases, artifact/payload tamper checks | Only a candidate from the current supervisor-established producer session whose build/target/domain/dependency/root-ABI/static/TLS evidence and artifacts revalidate can become runtime-private `PreparedPatch`; bare Dioxus, wrong-session input, unknown storage/object format, and unverifiable payloads are restart-only. |
| Fake-engine live-code model | U10b, before Subsecond integration | Exhaustive state-transition and failure-injection suites in concrete `crates/fret-runtime/tests/live_code_*.rs` files | Every transition and race in F6-F7 is deterministic; patch commit has one callsite; no post-`Closing` transition resumes the old epoch; a false zero census or unacknowledged worker prevents apply; every failure delegates to the already-proven U10a recovery outcome. |
| Native supervised restart | U11a and U13 | Published `fretboard` native fixture, repeated rebuild/restart session, build-failure continuity, recovery bundles, first-frame acknowledgement, crash-loop protection, and external supervisor kill test | A failed build leaves the old child running. A successful build checkpoints and replaces it, reports success only after the first committed frame, and preserves only the declared durable state. Shutdown timeout, spawn/first-frame failure, early crash, and non-cooperative code have bounded typed outcomes; no patch manifest or engine is required. |
| Native Subsecond disposition | U11b and U24b | Staged-payload identity fixture, repeated conditional in-process session, paired R33 awake-display latency campaign, owner/category census and R34 retention bundles | U11b records eligibility only when U23 is complete and one pinned source/lock/toolchain/profile/machine/harness campaign alternates restart and patch samples, records zero censored samples, and passes both relative R33 caps; otherwise it is testably disabled and public development uses U11a. U24b must then validate that disposition on the exact final packaged graph before any opt-in profile is exposed. An eligible/enabled run preserves only R34's permitted in-process state and treats unsupported, timeout, unknown apply, restore, and session-budget outcomes as restart-only. |
| Web target truth | U19, U15c, and U22 | wasm target compile, real browser startup/frame/IME/accessibility/action smoke, reload fixture, source/dependency scan | Web Rust changes publish a successful build then perform one full reload, never invoke or claim Subsecond commit, data-only reload remains independent of `CodeEpoch`, and public startup plus AccessKit semantics/actions round-trip with stable identity. |
| Render and host preservation | U12-U13 and U18-U20 | backend-neutral mock, renderer residency/interop/conformance/pixel suites, native/web smoke, dependency profiles, diagnostics performance comparison | Hosts depend only on render ports and select no backend; every supported resource/stream class avoids normal `FlatCompat`; scene/resource residency, multi-window, text, hit-test, accessibility, and host ordering preserve baselines within thresholds. |
| Early packaged cold API and native startup | U24a, before U16/U21/U22/U25 | Package-archive/local-registry TestApp and native-executable consumers, no-assistance cold-author scorecard, independently packaged Extension, public rustdoc/corpus, and an early packaged-public restart regression campaign | TestApp/TestWindow, real native startup-to-root, Dialog/Task/Window-close, supervised rebuild/restart, and third-party Extension journeys complete with no path/private tooling or unresolved Blocker/High finding. Every root admitted to the early closure has a demonstrated journey, the public restart regression baseline is archived, and unexplained ceremony blocks broad migration and in-process disposition work. U11b owns the later final R33 paired comparison. |
| Final packaged graph | U24b, before U17 | Atomically frozen release roots plus Cargo-derived closure, final local-registry cohort, native restart plus conditional in-process fixtures, web reload, Extension, interaction, accessibility, and IME evidence | One ledger transition removes unproven proposals, admits all remaining journey-backed roots, derives the closure, and freezes both sets without a sidecar list. The post-U9b graph contains no journey-less root, undeclared closure member, deleted/deferred package, or legacy state path. Native restart and web reload are always proven; U24b exercises the in-process path only when U11b is eligible, then authorizes or rejects the opt-in package disposition. U17 cannot widen the cohort or receive publication authority first. |
| Workspace completeness | U9b, U16, U21-U23 | `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo nextest run --workspace`, explicit builds/tests for apps excluded from default members, old-surface/topology zero ledgers | All active workspace crates, cohort ecosystem packages, apps, examples, scaffolds, docs snippets, and target profiles are vNext-only and green; deferred old-generation experiments are physically absent rather than excluded broken islands; old packages/APIs and all allowances are absent; no abandoned migration implementation remains. |
| Registry V1 and handoff | U17 | frozen-root closure/wave checks, protected-release authorization test, source/build provenance verification, clean registry scaffold builds, docs.rs, independent native/web workbench CI, Extension and patch/restart evidence, immutable V1 tag/lockfile | The U24b-frozen editor-workbench roots and Cargo-derived closure contain one exact `0.2.x` release-wave ID/version with exact internal Fret edges. Removed, deferred, journey-less, or newly added roots have no release. Partial/cross-wave graphs, unauthorized publishing, and unprovenanced archives are rejected. Public V1 evidence is archived, and the existing external plan explicitly accepts ownership of the later real V2 and final positioning matrix. |

Behavioral validation must use the existing public diagnostics workflow rather than private test hooks where a user-visible path exists. Representative native and web bundles must keep stable `test_id` selectors, event/focus traces, frame timing, renderer counters, and owner/epoch census data so regressions can be attributed instead of inferred from screenshots alone.

Performance gates are preservation gates unless a unit states a stronger target. The warmed 10k keyed reorder must perform zero parent-repair or retained-subtree membership scans, and supported renderer frames must perform zero normal `FlatCompat` fallbacks. Native patching must meet R33 through one post-U23 paired same-source/lock/toolchain/profile/machine/harness campaign and preserve the R34 state matrix; otherwise Subsecond remains unavailable while supervised restart remains supported. Teardown/restart deadlines, patch-session count/bytes/age limits, and external startup/frame thresholds are checked in and reported by diagnostics rather than left as developer-local constants.

## Risks And Dependencies

| Risk or dependency | Failure mode | Mitigation and decision gate |
| --- | --- | --- |
| `RenderOnce -> IntoElement` coherence | Rust overlap rules force a derive, user wrapper, or loss of the advanced Element path after the public contract is frozen. | U1 proves the downstream trait matrix before ADR 0334 is accepted. R3 freezes direct child call-site ergonomics; the preferred blanket or sole invisible framework carrier must satisfy the same fixtures before U8. |
| Entity and Resource collapse back into one state doctrine | Dynamic editor objects become scope-long Resources, or ambient services become ad hoc Entities, recreating Model/Global ambiguity and leaks. | ADR 0334/0335 and U3-U4 freeze the split: Entity owns dynamic strong/weak identity and last-owner release; Resource owns scoped environment/shared/migratable state. U21's editor/workspace probes test both together. |
| Code-free classification is unsound or incomplete | A closure, trait object, typed `Any`, vtable, future, static, TLS value, or drop glue survives an epoch while the runtime reports census zero. | ADR 0336 defines a closed carrier taxonomy and retained-zone allowlist. U9a makes all remaining legacy UI retention fail closed; U9b physically removes that generation; U25 inventories patch-domain static/TLS storage, including unchanged values. Unknown carriers fail closed and force restart. |
| Task cancellation is mistaken for quiescence | A running worker crosses apply and later executes or drops old code. | U6 requires completion acknowledgement and bounded join semantics before U10b can call an engine. A non-cooperative worker is a U10a restart outcome with engine call count zero, not a reason to weaken the deadline. |
| Subsecond commit is irreversible or ambiguous | The engine swaps code and then reports an error, leaks images indefinitely, or invokes a post-commit handler that fails. | `fret-live-subsecond` exposes prepare/commit/release outcomes but never promises rollback. Any success-or-unknown outcome after apply poisons user dispatch and restarts; patch IDs are quarantined; checked-in session budgets bound leak accumulation. |
| Manifest evidence is incomplete or forged in transit | A bare engine payload, stale dependency graph, root ABI drift, omitted static/TLS carrier, or non-producer transport message reaches unsafe apply under a trusted label. | U25 is the sole public producer on a supervisor-established private session and binds compiler/build/target, graph, ABI, full storage census, artifact hashes, and engine payload. U10b authenticates the session and revalidates artifacts/evidence; unknown formats, wrong sessions, or mismatches are restart-only and engine call count stays zero. The plan explicitly trusts the producer/toolchain and does not claim hashes defend against their compromise. |
| Patch-domain ABI is wider than intended | Runtime/UI/renderer or a workspace component crate changes layout or registration shape that the stable re-entry boundary cannot reconstruct safely. | U25 classifies and U10b validates an explicit application/tip domain. Kernel, host, adapter, dependency-graph, static/TLS, and unclassified changes are `RestartRequired`; expanding the domain requires a separate ADR and evidence plan. |
| Resource snapshots become an accidental persistence ABI | Arbitrary Rust values or type names cross epochs, making migrations layout-dependent and coupling public compatibility to compiler details. | Only stable `ResourceId`, schema/version, kernel-owned data, or bytes cross the boundary. Reconstruction is new-epoch code; persistent application storage remains a separate contract. Snapshot fixtures cover old/new schema success and rejection. |
| Extension side effects escape staging or destructive close is mislabeled rollback | An installer mutates live state before commit, or replacement cancels old work and then claims the old Extension was restored after failure. | The registrar cannot expose mutable app state, spawn, or host services. Stage/validate alone is reversible; close/quiesce/drop precedes an infallible snapshot swap, and any destructive-boundary failure requests restart. External activation begins afterward as owner-bound Tasks. |
| Expand-migrate-delete becomes a permanent dual architecture | Temporary old and new surfaces accumulate adapters while hundreds of call sites migrate. | No coexistence build is published. U16/U21/U22 drive each root's retired-rule debt to zero with no forwarding; U20/U23 perform physical deletion after reverse dependencies reach zero. |
| Crate deletion breaks hidden consumers or release closure | CI lists, feature aliases, scaffolds, docs, workflows, or historical `0.1` packages keep a removed crate live or form a mixed graph. | The topology ledger covers manifests, features, source, CI, release tooling, scaffolds, and current docs. Historical `0.1` remains available but no deleted package gets `0.2`; registry fixtures reject mixed generations. |
| A target host becomes an implicit wgpu owner | Surface creation convenience leaks wgpu types into winit/web hosts and makes an alternate renderer reopen the topology ADR. | U12 defines backend-neutral target/presentation ports; U13/U19 compile against mock drivers and source/dependency gates reject wgpu. Only `fret` composition selects `fret-render-wgpu`. |
| Restart waits on non-cooperative old code | A patch timeout poisons the process but an old-code thread prevents graceful shutdown indefinitely. | U11a's public supervisor owns the child process, applies a bounded grace period, force-terminates when required, quarantines the patch ID, and records the owner/task/restart reason. In-process code never waits forever to prove recovery. |
| Mechanism regressions hide inside ownership moves | Focus, text, layout, hit testing, accessibility, docking, rendering, or frame performance changes while compile migration remains green. | U2 freezes characterization evidence. Each owning move carries those oracles; expected-result changes require a separate behavior ADR and cannot be approved as mechanical refactor fallout. |
| Integration branch becomes too long to review | Cross-cutting runtime and ecosystem work diverges, blocks rebases, and makes failures hard to attribute. | Land dependency-ordered units and consumer waves that are independently green, keep contract gates active from U1, and use the unit dependency graph as the merge order. Do not combine peripheral redesign with cutover commits. |
| External proof begins too late or proves the wrong graph | Monorepo-only success hides packaging, rustdoc, feature, startup, or platform defects until after irreversible migration. | U24a blocks broad migration and in-process disposition work on archive/local-registry cold authors, a real native startup/restart journey, and a third-party Extension. U24b repeats the proof against the post-deletion graph and frozen release roots before release authority exists. U17 then validates that exact cohort on crates.io and hands later V2/platform/positioning work to the existing external plan. Path/Git overrides and private tooling invalidate both package gates. |
| Release authority publishes an unreviewed or unprovenanced archive | An irreversible registry release can be triggered from an untrusted event, a compromised workflow, a dirty tree, or a build that does not correspond to the reviewed source. | U17 keeps credentials absent until U24b, uses protected-tag trusted publishing or a short-lived equivalent, denies credentials to PR/fork/non-release jobs, pins actions, minimizes permissions, binds archives to source/build provenance, and rehearses owner revocation plus incident response. |
| A crates.io wave fails after partial publication | Published archives are immutable, and caret-compatible `0.2.x` requirements could silently mix a defective partial wave into its replacement. | U17 freezes checksums/DAG, stamps one wave ID, exact-pins every internal Fret edge, reconciles registry state, and promotes only a complete same-wave graph. A defect in a published node forces every declared cohort crate into a complete next-patch wave; validators reject partial, duplicate-version, direct-pin, and cross-wave locks. |
| Upstream reference behavior drifts | GPUI or Dioxus changes after the pinned snapshots and silently invalidates copied assumptions. | ADRs cite the pinned repository evidence and local semantics, not moving `main`. `docs/repo-ref.md` records both Zed/GPUI and Dioxus pins; adopting newer behavior is a deliberate reference update with renewed contract tests. |

Critical external dependencies are the Rust trait/coherence model, target-specific winit/web integration, wgpu and AccessKit behavior already covered by existing mechanism tests, Subsecond's native jump-table contract, crates.io/docs.rs publication, and the independent `fret-workbench-validation` repository. None may be replaced with a workspace-only approximation for its final gate.

## Documentation And Operational Notes

- U1 writes the vNext owner ADRs in English and updates `docs/adr/README.md`, `docs/adr/IMPLEMENTATION_ALIGNMENT.md`, `docs/golden-architecture.md`, `docs/architecture.md`, `docs/ui-closure-map.md`, `docs/dependency-policy.md`, `docs/repo-structure.md`, and `STRATEGY.md`. New ADRs start `Not implemented`; plan text is never implementation evidence.
- Superseded ADRs remain readable and point to their replacement. Amended mechanism ADRs preserve proven invariants while replacing old `AppUi`, `Global`, `Model`, `UiHost`, retained callback, task detach, bootstrap, runner, and compatibility language.
- Current user documentation, crate rustdocs, examples, scaffolds, CLI help, and diagnostics schemas move in the same unit as the interface they teach. Superseded ADRs retain explicit replacement links; obsolete plans are deleted after absorption rather than kept as a second execution corpus.
- Documentation has three ownership layers: current public truth, stable ADR contracts, and execution memory. Public indexes never enumerate closed workstreams or immutable memory shards. `WORKSTREAM.json` and wiki registrations expose active execution; closed lanes are searched on demand.
- Volatile counts and migration progress have one machine source and are never copied into narrative architecture docs. ADRs contain decisions and acceptance gates, not append-only implementation journals; alignment rows contain at most one current gap and one to three evidence anchors.
- Generated rollups and catalogs may be replaced or deleted because they are reproducible. Unique decisions, canonical closeouts, and failure evidence remain immutable until an explicit replacement captures the same information. Temporary TODOs, handoffs, backport plans, journals, and human directory inventories are deletable after closeout and backlink review.
- `docs/repo-ref.md` must reconcile the documented Zed pin with the local checkout used for evidence and add the Dioxus/Subsecond pin. Reference repositories remain evidence only and never become build dependencies.
- Live-code diagnostics expose coordinator state, patch ID/class/domain, base and target epoch, owner/category census, quiescence duration, snapshot/migration outcome, engine outcome, image/session budget, quarantine, and restart reason without serializing application secrets or arbitrary Resource payloads.
- Release notes for the selected vNext V1 wave, initially `0.2.0`, state that this is a source-breaking architecture generation, list removed packages and canonical owners, and make no compatibility or wasm transactional-hotpatch claim. A migration guide teaches concepts and representative transformations, not a permanent adapter layer.
- Operational rollback means process restart to the last coherent published binary and persisted application data. It never means restoring an in-process old code image after Subsecond apply. Release rollback and live-code restart are documented as separate procedures.

## Sources And Research

**Repository contracts and evidence**

- `README.md`, `docs/README.md`, `docs/architecture.md`, `docs/golden-architecture.md`, `docs/ui-closure-map.md`, and `docs/dependency-policy.md` establish the current product claim and mechanism/policy boundaries.
- `docs/audits/gpui-ergonomics-boundary-audit-2026-07.md` provides the first-contact, Workspace, DataTable, editor binding, diagnostics, and authoring-friction evidence carried into R29.
- R25-R26 and the existing mechanism tests, diagnostics bundles, and immutable wiki evidence absorb the identity, retained-boundary, text, renderer-residency, and performance conclusions from the deleted phase plans.
- `docs/plans/2026-07-12-001-refactor-external-workbench-validation-plan.md` supplies registry independence, V1/V2 upgrade, platform, performance, governance, and evaluator gates rebased by U17.
- `crates/fret-app/src/app.rs`, `crates/fret-app/src/plugins.rs`, `crates/fret-ui/src/element.rs`, `crates/fret-ui/src/elements/runtime.rs`, `crates/fret-runtime/src/execution.rs`, `ecosystem/fret-executor/src/lib.rs`, and `crates/fret-launch/src/runner/desktop/runner/hotpatch.rs` are the current ownership and lifecycle evidence behind R3-R20.

**Pinned prior art**

- `repo-ref/zed/crates/gpui/src/element.rs`, `repo-ref/zed/crates/gpui/src/view.rs`, `repo-ref/zed/crates/gpui/src/app.rs`, and `repo-ref/zed/crates/gpui_macros/src/derive_into_element.rs` demonstrate GPUI's dense child pipeline, consuming `RenderOnce`, frame-local element arena, broad contexts, TypeId globals, manual initialization, and derive-based lowering. Fret adopts the density but rejects raw global/app access and derive as taught requirements.
- `repo-ref/dioxus/packages/subsecond/subsecond/src/lib.rs`, `repo-ref/dioxus/packages/devtools-types/src/lib.rs`, and `repo-ref/dioxus/packages/cli/src/serve/runner.rs` establish native image/jump-table leakage, irreversible apply behavior, wasm asynchronous limitations, protocol outcomes, and the practical tip-crate patch domain. These constraints drive KTD8-KTD10 and the restart-first failure model.
- APG, Radix, Floating UI, cmdk, shadcn, and Material references remain behavioral sources through `docs/reference-stack-ui-behavior.md`; this architecture plan does not move their interaction policy into kernel crates.

## Definition of Done

The refactor is complete only when all of the following are true:

- ADRs 0334-0344 are accepted, their supersession/amendment graph is bidirectional, current architecture/strategy docs agree with them, and `IMPLEMENTATION_ALIGNMENT.md` contains current code evidence rather than plan assertions.
- The taught public language is exactly the 12-name R1 vocabulary at the control plane; Entity/View, RenderOnce, and the single `IntoElement` call-site contract cover first-hour, stateful-child, and complex authoring probes without host generics, derives, caller IDs, `AppUi`, conversion macros, or raw context escape hatches.
- App/Workspace/Window Resource scopes, stable IDs, observation, typed reconstruction, Extension transaction/replace/uninstall, and reverse-topology teardown satisfy every R7-R13 and AE3-AE5 scenario.
- Dynamic Entities satisfy strong/weak ownership, per-instance observation, Window move/rebinding, and last-strong-release without hiding state inside Resource; scoped Resources remain ambient/shared/migratable rather than a second Model API.
- Every code-bearing carrier is owned and epoch-classified; retained zones are code-free; Tasks and Subscriptions quiesce; stale-origin work fails closed; the public artifact-bound manifest proves dependency/root-ABI/static/TLS/payload identity; a fake engine proves all pre/post-`Closing` paths.
- Native supervised rebuild/restart is complete and bounded regardless of Subsecond, and a non-cooperative process is force-terminated by the external supervisor. The optional Subsecond profile either completes one safe structural epoch rebuild that meets R33/R34 and passes U24b, or is absent with `DisabledByDisposition`; either outcome satisfies V1. Web performs deterministic full reload and completes the browser frame/IME/AccessKit action loop without an in-process patch claim.
- The target crate disposition is the actual workspace and release topology. `fret-app`, `fret-ui-app`, `fret-framework`, `fret-launch`, `fret-render-core`, `fret-platform-native`, `fret-platform-web`, `fret-runner-winit`, `fret-runner-web`, `fret-bootstrap`, and `fret-ui-kit` have no active package, feature, source, CI, scaffold, current-doc, or release references and no `0.2` wrapper. Every deferred-ecosystem package is either reclassified as a vNext owner or physically absent when it still depends on the retired generation.
- All in-tree consumers, apps outside default members, public scaffolds, rustdoc snippets, diagnostics scripts, and current user docs are vNext-only. Retired-rule debt is zero, temporary topology allowances are removed, and abandoned experiments, migration shims, dead modules, and unused feature forwarding are gone.
- Public docs, ADR contracts, and execution memory have distinct indexes; no closed workstream or legacy shard appears in default first-open navigation; generated rollups validate; hand-copied migration counters, obsolete catalog gates, and migration-only parsers/allowances are absent from the final tree.
- Existing layout/focus/input/text/paint/semantics/docking/render behavior and performance oracles remain green; nested overlay/focus contracts pass; the 10k identity scan and per-class normal `FlatCompat` gates meet R26; native/web hosts depend only on backend-neutral render ports and remain isolated and usable.
- Package-archive/local-registry cold authors, a real native startup/restart executable, and an independently packaged third-party Extension pass U24a with no unresolved Blocker/High finding before broad migration or in-process disposition evidence is accepted. The post-U9b final graph and frozen release-root closure pass U24b before any release credential or publication workflow exists.
- All Verification Contract gates pass, including formatting, clippy, workspace nextest, target smoke, diagnostics, release closure, docs.rs, and clean registry scaffold validation. Any skipped platform or environment gate is an explicit failure of completion, not a soft pass.
- A coherent exact-version `0.2.x` editor-workbench release cohort is consumed from crates.io by the independent workbench without path/Git/workspace overrides, cross-wave Fret packages, or consumer shims. Its archives bind to a protected source tag and verified build provenance; native/web build, Extension, diagnostics, hotpatch/restart/full-reload evidence and the immutable V1 tag/lockfile are archived.
- `docs/plans/2026-07-12-001-refactor-external-workbench-validation-plan.md` is rebased onto that V1 and explicitly owns the later real V2 upgrade, full platform/performance matrix, evaluator governance, and final editor-grade/general-purpose positioning decision. Those future results are not completion conditions for this refactor plan.
