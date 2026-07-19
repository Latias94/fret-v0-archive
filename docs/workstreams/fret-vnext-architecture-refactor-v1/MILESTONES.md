# Fret vNext Architecture Refactor v1 - Milestones

Status: Active

Last updated: 2026-07-19

## M0 - Contract freeze (complete 2026-07-12)

Units: U1.

Exit when ADRs 0334-0338, current architecture truth, bidirectional supersession, plan
supersession, pinned-reference evidence, and the downstream Rust coherence matrix agree.

## M1 - Kernel ownership (complete 2026-07-14)

Units: U2-U6.

Exit when mechanism baselines are frozen and the runtime owns Entity identity, scoped Resources,
transactional Extensions, owner/epoch classification, and quiescent Task/Subscription lifecycles.

Current evidence: U2 through U6 are complete. The immutable manifests bind to foundation commit
`ed8bb2934c`, their dedicated binding commit is `357e06e29e`, and both first-introduction and
ordinary comparison paths pass. The formal native campaign from clean commit `a4364c4ef4` recorded
all 132 attempts as committed with zero censorship. `fret-runtime` now owns the concrete vNext
Application, generational Entity/Owner identity, checked CodeEpoch origins, handler and queue
fencing, core carrier census, and panic-aware descendants-first teardown. It also owns generational
App/Workspace/Window Resource scopes, stable declarations and weak slots, nearest observation and
targeted invalidation, caller-owned provision rejection, owner-attributed teardown, and code-free
schema migration mechanisms. U5 now adds inert manifests, typed ExtensionPoints, deterministic
staged contribution graphs, owner-attributed registry contributions, synchronous
replace/uninstall/cascade teardown, and sticky restart fencing. U6 adds generational owner-bound
Task, Subscription, TaskGroup, driver-exit, and platform-completion lifecycles; bounded quiescence
and restart outcomes; opaque executor drivers with unsafe process-lifetime Dispatcher/FutureSpawner
trust boundaries; and stale-result rejection across runtime, Tokio, wasm admission, Query, and
Mutation adapters. U10 still owns capability-bound safe points, old-epoch-zero proof, and patch
coordination rather than treating U6 quiescence alone as engine authorization.

## M2 - Authoring and retained execution

Units: U7-U9, U25, U10.

Exit when one concrete UI boundary and one authoring/lowering language are live, retained products
are code-free and scan-free, public tooling produces trustworthy patch candidates, and a fake
engine proves the runtime coordinator state machine.

U7 checkpoint (complete 2026-07-17): `fret-ui` now integrates directly with concrete
`fret_runtime::Application`; `UiHost` and equivalent catch-all host traits no longer propagate
through the UI graph; `UiTree`, `ElementContext`, widgets, retained/declarative paths, actions, and
accessibility convergence use the concrete boundary or narrower capabilities. All in-tree
consumers and scaffolds compile on that generation, portable profiles remain backend-free, and the
former integrated UI bridge package has no workspace path or consumer. The final U7 evidence is
11,963/11,963 workspace tests, 49 UI-boundary unit cases, one real downstream Cargo boundary
fixture, 72 legacy-surface transition/checkpoint cases, 998 protected mechanism tests, and 101
checked workspace package roles. The transition scanner replays the fixed U7 base and accepts only
bounded directional rewrites; its immutable callsite checkpoint is bound in a separate commit.
This is intentionally only the first M2 checkpoint: U8 still owns the sole authoring/lowering
language, U9 owns complete code-free retention, U25 owns patch manifests, and U10 owns safe-point
and patch coordination.

U8 partial checkpoint (2026-07-18): `fret-runtime` now owns generational View placements, render
attempts, publication IDs, one Window head, exact publication-scoped Entity/Resource dependency
products, render-pin lifetime, stale-coordinate filtering, and panic-isolated abort/retirement.
`fret-ui` adds the literal RenderOnce blanket, constrained direct output sinking, a supported
advanced parent namespace, Entity-backed View lowering, capability-scoped ViewCx and Resource-only
ComponentCx reads, explicit Fragment roots, detached tree/frame/state/scroll products, and shared
fail-closed single-/multi-Window shutdown. A composed parent/two-child UI journey now proves
cross-Window Entity identity, exact source occurrence retirement, Window Resource rebinding, and
last-strong release. Every placement now owns a generational child lifetime owner under its Entity;
the owner survives same-placement republication and closes on new candidate-owned placement abort,
omission/retirement, Window close, or final Entity release without affecting another Window
placement. Overlapping parent/child close roots merge, and the persisted UI-managed Window shutdown
transaction waits for exact placement retirement before Resource teardown. Owner-bound View
listeners install into an inactive runtime segment, become
reachable through immutable current-publication membership, derive their Window Resource scope
from runtime state, and retain only sealed binding metadata in the new UI activation map.
The runtime-internal Window Subscription path now uses exact `(placement, stable key)` declaration
identity and requires complete descriptor equality for source reuse; gates count-, payload-, and
aggregate-byte-bounded ingress through current-head membership and a
runtime-issued managed Subscription capability; reserves every executor driver slot before
post-commit activation; retains exclusive Application authority until activation and retirement
finish; abandons partial reservation batches without running an activator; commits cancellation
reachability before owner reaping; reuses, replaces, retires, reaps, and shutdown-fences exact
sources without scanning unrelated Window heads; and normalizes activation or reaper failures to a
sticky restart without rolling back the head.
Production-backed downstream fixtures lock the direct child, advanced parent, listener, facade
error/import, and composition surfaces. This does not close U8 or M2: complete production event
ingress, complete publication products, consumer/facade deletion, U9 retention proof, U25 manifests,
and U10 structural epoch coordination remain open.

U8 typed Window source checkpoint (2026-07-19): ordinary Views now declare typed placement-local
sources with `ViewCx::subscribe`; lowering feeds the existing atomic Window publication transaction,
and delivery opens only the current View plus a runtime-derived Window-scoped `UpdateCx`. Source
descriptors include an exact Send/Local driver lane, and the runtime reserves a mixed batch in full
before any activator can register external callbacks. `fret-host-winit` maps real focus events into
a Send source; `fret-host-web` maps real document visibility changes into a Local source and owns
exact DOM listener removal. These are narrow U13/U19 tracers, not alternate hosts or a second event
system. Stable placement/key activation order is now proven under reversed input; unbound-Window
preflight and middle-activation failure clean every source that never started; the UI reports the
committed publication ID when post-commit activation requires restart. The production wasm Local
executor lane is target-compiled and linted, while browser execution remains unavailable without a
supported WebDriver. U8 and M2 remain open for complete pointer/keyboard/accessibility/IME source families,
legacy event-path deletion, complete publication products, consumer/facade migration, the R29
scorecard, U9 retention proof, U25 manifests, and U10 structural epoch coordination.

U8 render-failure ergonomics checkpoint (2026-07-19): `View::render` and nested `RenderOnce`
components may propagate framework failures with `?` and `Ok(...)` without changing the ordinary
`impl IntoElement` signature. `Result<T, AuthoringError>` is a hidden frame-local carrier in the
same lowering pipeline; an `Err` rejects only detached preparation, preserves the current Window
head, stops later child/batch consumption, and never invents a default Resource value.
Production-backed tests cover direct and nested reads, explicit retry after initial absence, and
partial-candidate placement reclamation. Failed candidates do not retain an automatic retry
interest; that remains U9 scheduling work. This closes the render-failure ergonomics debt, but does
not close U8's event-family, retained-product, migration, or R29 work.

U9 initial code-free carrier checkpoint (2026-07-19): the retained text-input filter is now the
closed `TextInputFilterSpec` value, shared by declarative props and the kernel-owned editor state.
The arbitrary `TextInputInsertFilter` and IMUI `InputTextCustomFilter` callbacks are deleted rather
than adapted. Direct text, normalized clipboard and primary-selection ingress, IME commits, and
platform UTF-16 replacement all use the same transform, including rejection without unintended
selection deletion; accessibility mutations use the same policy, and rejected marked commits
retire the active composition. The new exact retained-zone checker is active in consistency CI and
pre-release, binds five retained owners to exact field inventories, recursively classifies ten
selected fields, scans owning crates for hidden `Drop` glue, rejects qualified-name shadow
bypasses, and prevents removed-symbol resurrection. It reports eight exact code-bearing field debts
plus four incomplete-owner coverage debts; zero-debt mode rejects all twelve. This does not complete
U9 or M2: retained-owner coverage is still incomplete, scan counters and membership indexes remain
incomplete, and interaction snapshots remain unimplemented.

## M3 - Renderers, hosts, and live adapter

Units: U12-U13, U11, U18-U19.

Exit when backend-neutral target leases drive native and web hosts, wgpu stays in composition,
normal FlatCompat use is closed, native Subsecond is isolated behind the coordinator, and web uses
the deterministic full-reload contract.

## M4 - Public composition and migration

Units: U14-U15, U24, U16, U21-U22.

Exit when the taught facade, headless/primitives/recipe owners, public defaults, and diagnostics are
coherent; packaged cold-author and third-party Extension preflight pass; and every in-tree
component, domain crate, app, scaffold, example, and current document is migrated.

## M5 - Deletion and registry V1

Units: U20, U23, U17.

Exit when all old packages, APIs, feature forwarding, and allowances are deleted; one exact-version
vNext release wave is consumed from crates.io; and the external-workbench plan explicitly owns the
later real V1-to-V2 validation.
