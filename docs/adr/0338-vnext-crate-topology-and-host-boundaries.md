# ADR 0338: vNext Crate Topology and Render/Host Boundaries

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "not-implemented",
  "vnext_contract_domains": [
    "crate-topology",
    "render-host-boundary"
  ],
  "supersedes": [
    "0016",
    "0037",
    "0052",
    "0074",
    "0090",
    "0092",
    "0105",
    "0110",
    "0111",
    "0154",
    "0308"
  ],
  "amends": [
    "0004",
    "0066",
    "0077",
    "0106",
    "0109",
    "0132",
    "0330"
  ],
  "amended_by": [
    "0341"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Not implemented

Date: 2026-07-12

Decision owner: vNext package responsibilities, backend-neutral rendering, native/web host
isolation, surface-target lifetime, presentation, accessibility ingress, composition, and release
topology.

## Context

Fret's current workspace grew by preserving intermediate boundaries. It now contains separate app,
UI integration, render facade, render core, platform, runner, launch, bootstrap, framework, and UI
kit crates whose public responsibilities overlap. The current `fret-render` is largely a concrete
wgpu facade, while launch and runner code know both platform and renderer details. `UiHost` generic
parameters propagate through authoring types. Native and web stacks duplicate runtime scheduling,
and the current Subsecond integration lives inside host/launch code.

This structure makes the public graph harder to learn without buying backend interchangeability:
the host still knows concrete rendering, composition is spread among aggregate crates, and target
lifetime rules are implicit. It also makes safe renderer/Window or renderer/Canvas teardown hard to
prove because raw handle ownership, GPU surface ownership, device loss, and host destruction do not
share one generational protocol.

vNext keeps crates only when they own an independently testable responsibility, isolate a target or
heavy dependency, or define a release contract. Pure re-export, feature-forwarding, duplicated
application ownership, and old/new bridge crates are deleted after migration.

This ADR freezes a target contract. It does not claim that the current workspace implements the
topology or lifetime protocol. Implementation evidence is tracked separately in
`IMPLEMENTATION_ALIGNMENT.md`.

## Decision

### 1. Freeze one owner per hard package responsibility

The target public graph is:

| Responsibility | vNext owner | Disposition |
| --- | --- | --- |
| Stable code-free IDs, geometry, input, window, semantics, and shared scene values | `fret-core` | Retain and narrow. |
| Portable event, wake, clipboard, IME, target, and service ports | `fret-platform` | Retain and narrow. |
| Application lifecycle, scopes, Resources, Extensions, epochs, handlers, Tasks, Subscriptions, and commands | `fret-runtime` | Absorb `fret-app`; delete old Model/Global/Plugin ownership. |
| View/RenderOnce lowering, retained UI mechanisms, concrete UI handler contexts, dispatch wiring, and accessibility action convergence | `fret-ui` | Absorb `fret-ui-app`; remove `UiHost` propagation. |
| Backend-neutral render, surface-target, frame-consumption, resource/service, and presentation contracts | `fret-render` | Replace the facade and absorb `fret-render-core`. |
| Concrete GPU device, surface, presentation, atlas, upload, pipeline, and interop implementation | `fret-render-wgpu` | Retain as one backend implementation. |
| Winit event loop, OS Window targets, native services, and supervisor ports | `fret-host-winit` | Replace native platform/runner/launch ownership. |
| Browser event loop, Canvas targets, DOM/ARIA mirror, browser services, and reload signalling | `fret-host-web` | Replace web platform/runner/launch ownership. |
| Subsecond `PatchEngine` adapter only | `fret-live-subsecond` | Extract from launch/bootstrap. |
| Pure interaction state machines | `fret-ui-headless` | Retain. |
| Design-system-neutral UI primitives | `fret-ui-primitives` | Extract mechanism from `fret-ui-kit`; delete the aggregate kit. |
| Component recipes and domain policy | Existing focused ecosystem crates | Retain where independently useful. |
| Optional runtime diagnostics | `fret-diag-runtime` and focused protocol/tool crates | Extract from bootstrap. |
| Ordinary app-facing composition, defaults, and target/backend selection | `fret` | Sole taught facade. |

Support crates such as fonts, i18n, assets, icons, AccessKit mapping, query, DND, docking, and domain
ecosystems remain separate only when they own an independent data, service, policy, or target
contract. Crate count is not optimized in isolation; duplicated ownership is.

The final workspace has no active packages named `fret-app`, `fret-ui-app`, `fret-framework`,
`fret-launch`, `fret-render-core`, `fret-platform-native`, `fret-platform-web`,
`fret-runner-winit`, `fret-runner-web`, `fret-bootstrap`, or `fret-ui-kit`.

During U7, the existing host-generic UI engine is not copied into a legacy package and is not kept
behind an ignored generic alias. The retained implementation is converted in place to concrete
`Application`; all in-tree consumers receive the mechanical host-shape migration needed to keep
the unpublished workspace buildable. `fret-ui-app` loses its dependency edges and action owner in
U7, may remain as an empty migration package until U23, and gains no forwarding implementation or
new consumer. Authoring, recipe, renderer, and host redesign still belongs to their owning later
units.

The U7 source-oracle refresh is bound as mechanism baseline transition
`8cf8835ffea3a4e5d457c36949945779504cefd63b460426655b0ba7e33a331a` ->
`ee9b12e3535bd9000bf63955bae6e15d241b08ff3d0977db152f55aa45b1e15f`. This ADR owns the
mechanical fingerprint changes caused by replacing host-generic UI call paths with concrete
`Application` and migrating their consumers. The same digest includes one intentional
accessibility capability correction; ADR 0340 owns that behavior change. No other mechanism
expectation changes under this topology decision.

ADR 0341 completes the action boundary: `fret-runtime` owns `Application`, the owner/epoch
`HandlerId` registry, and invocation validation, while `fret-ui` owns concrete handler-context
construction and UI dispatch wiring after validation succeeds. A target host forwards normalized,
code-free input and service outcomes only. It does not implement an action capability trait, and no
backend embedding adapter exposes mutable `Application` as an action host.

### 2. Make `fret-render` genuinely backend-neutral

`fret-render` owns contracts and code-free values that any renderer can implement:

- renderer capability and negotiated feature descriptions;
- backend-neutral frame/scene consumption and result/error types;
- resource and service ports expressed in stable IDs/data;
- `SurfaceTargetId`, target lifecycle events, and `SurfaceTargetLease`;
- binding, metrics, presentation, release-ticket, and acknowledgement protocols;
- device-loss/rebind outcomes without a concrete GPU API.

`fret-render` cannot depend on or expose `wgpu`, `winit`, `web-sys`, platform SDK types, Subsecond,
component recipes, or diagnostics policy. A mock renderer must be able to implement the entire
contract in tests.

The old `fret-render-core` is an isolated migration source, not a permanent second render contract.
It gains no new consumers and is deleted after its reverse dependencies reach zero.

### 3. Give `fret-render-wgpu` exclusive concrete GPU ownership

`fret-render-wgpu` consumes the backend-neutral `fret-render` contract and exclusively owns:

- wgpu instances, adapters, devices, queues, surfaces, surface configuration, and present calls;
- GPU buffers, textures, atlases, pipelines, bind groups, upload/residency state, and interop;
- concrete device/surface-loss recovery;
- renderer-specific validation and performance policy.

It does not depend on winit and does not own an OS Window, browser Canvas, event loop, DOM node, or
application runtime. It borrows target handles only through the lease protocol described below.

`FlatCompat` remains an explicit measured migration adapter until its independently tracked render
classes are closed. It is not part of the host contract and cannot be selected or observed as a
normal host policy.

### 4. Keep the real Window or Canvas in the target host

The native host owns each winit `Window`; the web host owns each Canvas and its adjacent browser
integration. The host must retain the real target for at least as long as a renderer may hold a GPU
surface derived from its raw handle.

The renderer receives a `SurfaceTargetLease`, not ownership of the Window/Canvas. The lease is an
opaque, host-retaining capability with a backend-neutral command/acknowledgement channel. It permits
raw-handle borrowing only during a target-thread callback and never returns an owned raw handle,
`'static` reference, or cloneable platform target.

The host cannot destroy, replace, or detach the real target until the exact live binding has been
released and acknowledged by the renderer.

### 5. Keep four target generations orthogonal

Surface lifecycle messages carry four independent coordinates:

| Coordinate | Meaning | Changes when |
| --- | --- | --- |
| `SurfaceTargetId` | Stable logical target identity. | A new logical Window/Canvas target is created. |
| Target generation | ABA protection for the host-owned target object. | The target object is recreated/replaced under the logical ID. |
| Binding generation | Identity of one renderer surface/device binding. | The renderer binds/rebinds/releases a GPU surface, including device-loss recovery. |
| Metrics revision | Ordering for size, scale, color-space, visibility, and related target metrics. | Target metrics change without requiring target or binding replacement. |

These values cannot be collapsed into one revision. Every create, borrow, resize, reconfigure,
present, release, and acknowledgement message names the coordinates it consumes. Stale target or
binding generations fail closed. An older metrics revision is ignored without invalidating a valid
target; a newer revision is applied in order or requests requery.

### 6. Enforce target-thread affinity with a non-transferable token

Raw handles and target mutation are available only while the host invokes a renderer callback with
a `TargetThreadToken`. The token is private to the host/port implementation, contains an explicit
`!Send + !Sync` marker, cannot be constructed by consumers, and is valid only for the current
callback and target coordinates.

The callback borrows `RawWindowHandle`/`RawDisplayHandle` or the equivalent Canvas handle for that
scope. Implementations cannot store the borrowed handle, move the token to a worker, invoke it from
an arbitrary executor, or turn the borrow into a durable pointer. GPU commands may execute through
the renderer's own thread-safe queues after binding, but target-handle access and host lifecycle
remain on the declared event-loop/browser main thread.

### 7. Use release tickets and exact acknowledgement

Closing, replacement, reload, or a binding change uses this protocol:

```text
host quarantines target presentation
-> host issues ReleaseTicket(target id, target generation, binding generation)
-> renderer stops new submissions for that binding
-> renderer settles or abandons presentation under backend rules
-> renderer destroys/releases the GPU surface binding
-> renderer returns ReleaseAck for the exact ticket
-> host validates the ticket once
-> host may drop/recreate the Window or Canvas
```

Duplicate, missing, wrong-target, wrong-generation, or late acknowledgement is a typed stale/poisoned
outcome and never releases a newer target. Dropping a Rust lease object alone is not acknowledgement;
the renderer must confirm that concrete surface use ended.

### 8. Quarantine on release timeout; never force-drop a live target

Release has a checked-in bounded deadline so teardown cannot hang silently. Timeout performs all of
the following:

- marks the target and binding quarantined;
- stops further presentation and raw-handle access;
- records target, generation, renderer, outstanding ticket, and owner diagnostics;
- requests native supervised process restart or deterministic web full reload.

Timeout does not permit the host to force-drop a Window/Canvas whose raw handle may still be used by
the renderer. The real target remains retained until process/page teardown provides the final safety
boundary. A host destructor must follow the same rule; it cannot use an unbounded wait or an unsafe
best-effort drop.

### 9. Make device loss and rebind explicit

Device or surface loss invalidates the binding generation, not automatically the logical target.
The renderer reports a backend-neutral loss outcome and requests one of:

- rebind the same target generation under a new binding generation;
- recreate the host target, which advances target generation and then binding generation;
- quarantine and restart/reload when safety or capability cannot be proven.

The host grants a fresh target-thread borrow for rebind. A renderer cannot reuse a raw handle saved
from the old binding. Presentation from an invalid binding fails closed. Resource/atlas recovery is
renderer-owned; Window/Canvas lifetime and metrics remain host-owned.

### 10. Give native lifecycle one focused host

`fret-host-winit` owns:

- winit event translation and event-loop thread affinity;
- OS Window creation, target lease retention, resize/scale/lifecycle events, and release handling;
- native clipboard, file, cursor, IME, timers, wake, and origin-tagged completion adapters;
- runtime fixed-point/frame ordering and injected render-driver invocation;
- supervisor signalling and private code-free candidate-byte ingress.

It depends on `fret-platform`, `fret-runtime`, `fret-ui`, and `fret-render` contracts. It cannot
depend on or name wgpu, `fret-render-wgpu`, Subsecond, `fret-live-subsecond`, diagnostics policy, or
component recipes. It does not parse patch manifests or call a patch engine.

Workspace attachment and scope lifetime remain runtime concepts. A Window target is not itself a
Workspace, Resource scope, Entity, or renderer surface.

### 11. Give browser lifecycle and accessibility one focused host

`fret-host-web` owns:

- DOM event translation, RAF scheduling, browser timers/services, and Canvas target lifetime;
- device-pixel-ratio, resize, visibility, clipboard, file, and IME translation;
- origin-tagged browser completion ingress;
- the browser-observable DOM/ARIA accessibility mirror adjacent to the Canvas;
- browser focus, accessibility action ingress, and deterministic reload signalling.

Portable semantics remain stable, host-neutral data. The web host maps stable semantics IDs to DOM
nodes with roles, names, values, relationships, geometry, hidden/inert state, and focus proxies. It
removes stale nodes and fails closed on actions for an old target/generation/semantics ID.

Browser focus, accessibility invoke/value/scroll/text-selection actions, keyboard focus movement,
and IME composition all enter one UI-owned focus/action coordinator. The host translates and
forwards; it does not maintain a competing focus state machine. Composition is cancelled or
committed according to the same target/generation transition that changes focus, so DOM focus and
the GPU UI cannot independently own IME.

AccessKit mapping may supply portable semantics conversions, but it is not by itself the browser
DOM adapter or action-routing owner.

ADR 0340 defines the shared action ingress: hosts forward one request carrying window, tree, and
semantics-revision coordinates; `fret-ui` validates it before mutation and dispatches only to the
advertised target binding. Hosts do not own role-to-key policy or per-action hook fan-out.

### 12. Make web Rust development reload deterministic

Web Rust code changes use this sequence:

```text
build complete
-> publish complete artifact set atomically
-> request target/DOM teardown
-> wait for renderer ReleaseAck or quarantine
-> remove the DOM/ARIA mirror
-> perform exactly one full runtime/page reload
-> build a new CodeEpoch from startup
```

A failed build leaves the current page running and reports an actionable error. Web does not report
`PreparedPatch`, engine apply, transaction commit, or structural in-process patch success. Theme,
asset, locale, and other already-supported data-only Resource refresh may remain independent of
`CodeEpoch` and full reload.

### 13. Put default composition only in `fret`

Only the taught `fret` facade selects the default renderer (`fret-render-wgpu`), one target host,
default Extensions/recipes, optional diagnostics, and the explicit native-live adapter. Direct-crate
advanced consumers may compose the same public ports themselves.

Neither host selects a renderer. `fret-render` does not select a host. `fret-render-wgpu` does not
select a target. `fret-live-subsecond` does not select or depend on a host. Runtime/UI/kernel crates
do not depend upward on `fret` or ecosystem policy.

Ordinary facade profiles exclude Subsecond and diagnostics runtime unless explicitly requested.
Portable/headless profiles cannot acquire target or backend dependencies through default features.

### 14. Publish the topology as one exact-version release wave

Every retained public Fret crate enters vNext through one coherent `0.2.x` release wave. Each crate
carries the same release-wave ID/version, and published Fret-to-Fret dependencies use exact
`=<wave version>` requirements. A supported graph cannot mix `0.1`, multiple wave IDs, or multiple
versions of one Fret package.

Deleted crates receive no `0.2` forwarding or tombstone package. If a partial immutable publication
is defective, every retained crate is republished in one complete next-patch wave and official
scaffolds/lockfiles reject the partial wave.

## Supersession and Amendment

This ADR supersedes the old Plugin/panel repository split, component-repository topology, UiHost
generic boundary, runtime action-hook placement, platform backend, crate aggregate, runner-reset,
golden app-driver, ecosystem integration, UI-kit taxonomy, and View/host ownership decisions listed
in metadata. ADRs 0334-0337 carry authoring, Resource/Extension, code-lifetime, and live-patch
semantics that were previously mixed into those decisions.

ADR 0341 amends this ADR by assigning concrete UI handler contexts and dispatch wiring to
`fret-ui`, while keeping registry/epoch validation in `fret-runtime` and forbidding target-host or
embedding action adapters.

It amends:

- ADR 0004: stable renderer resource handles remain, while the host/render boundary gains target,
  binding, metrics, release-ticket, and acknowledgement generations.
- ADR 0066: `fret-ui` remains mechanism-only; headless/primitives/recipe ownership follows the vNext
  topology and `fret-ui-kit` is deleted.
- ADR 0077: docking split sizing remains policy/data above UI mechanisms and integrates through the
  official docking Extension rather than host-specific ownership.
- ADR 0106: bootstrap services/defaults become Extensions and focused crates composed only by
  `fret`; the bootstrap aggregate is deleted.
- ADR 0109: `fret` remains the sole taught facade, but direct advanced crates expose vNext owners and
  no framework/launch aggregate.
- ADR 0132: explicit viewport units and input mapping remain; target hosts translate them through
  portable ports without owning embedded renderer policy.
- ADR 0330: the retained engine remains internal mechanism, but its code-free products and public
  advanced escape hatches follow ADRs 0334 and 0336 while this ADR owns package placement.

## Consequences

### Positive

- Each public crate has one explainable responsibility or target/dependency isolation role.
- Native and web hosts can use a mock or future renderer without importing its API.
- Window/Canvas destruction and renderer surface release become generational and testable.
- Concrete GPU ownership stays concentrated in one renderer crate.
- Browser accessibility, focus, actions, and IME have one explicit convergence path.
- Ordinary authors learn one composition root while advanced consumers retain focused crates.

### Costs

- The workspace, release graph, CI, scaffolds, docs, and every in-tree consumer require coordinated
  migration.
- Target leases, release tickets, thread tokens, and four coordinates add protocol machinery.
- Timeout recovery may retain a target until supervised process/page teardown.
- Native/web implementations must be rebuilt alongside old isolated paths during migration.
- All retained crates must release together; independent versioning is intentionally constrained.

## Rejected Alternatives

- **Keep every crate and rename modules:** preserves duplicate ownership and aggregate feature
  forwarding without a contract benefit.
- **Let hosts own wgpu surfaces:** binds target lifecycle to one backend and makes alternate/mock
  rendering impossible at the real boundary.
- **Let the renderer own Window/Canvas:** couples event loops, services, accessibility, and GPU
  ownership and makes host replacement unsafe.
- **Return owned or `'static` raw handles:** permits renderer use after target destruction.
- **Use one generation for target, binding, and metrics:** cannot distinguish stale GPU binding from
  ordinary resize or target ABA.
- **Force-drop on release timeout:** can invalidate a raw handle while a backend still uses it.
- **Put Subsecond in the native host:** makes the host a patch-policy owner and infects ordinary
  native profiles.
- **Use AccessKit types as the complete web accessibility implementation:** portable semantics do
  not create browser-visible DOM/ARIA nodes or route browser actions by themselves.
- **Keep framework/bootstrap/launch tombstones for compatibility:** creates a released dual
  architecture that vNext explicitly rejects.

## Required Evidence and Gates

Implementation remains `Not implemented` until all of these pass:

- a machine-readable package disposition and role gate for every workspace package;
- source and dependency gates proving portable crates and hosts exclude forbidden target/backend,
  Subsecond, diagnostics-policy, and recipe dependencies;
- a complete mock renderer implementing `fret-render` with no wgpu/platform dependency;
- wgpu adapter tests with no winit dependency and preserved renderer conformance/pixel/performance
  evidence;
- target-thread compile/runtime tests proving the token and raw handle borrow cannot escape;
- create/resize/rebind/present/device-loss/release/drop tests over all four coordinates;
- exact release-ticket acknowledgement, duplicate/stale acknowledgement, deadline, quarantine, and
  supervised restart/full-reload tests;
- real hidden native Window and browser Canvas lifetime smokes;
- native fixed-point, multi-window, IME, completion-origin, and mock-renderer injection tests;
- browser frame, Canvas metrics, IME, DOM/ARIA tree, focus, action round-trip, stale semantics, and
  full-reload tests;
- source gates proving composition occurs only in `fret` and hosts contain no wgpu or Subsecond
  name/type/dependency;
- topology zero ledgers for every deleted package across manifests, source, features, CI, scaffolds,
  current docs, and release configuration;
- exact-version release-wave closure and registry-only consumer evidence.

## Reference Evidence

- Portable resource-handle contract: ADR 0004
- Public authoring and UI lowering: ADR 0334
- Scoped Resources and Extensions: ADR 0335
- Runtime ownership and safe points: ADR 0336
- Live-code transaction: ADR 0337
- Capability-scoped UI handler contexts: ADR 0341
- Current render facade: `crates/fret-render/`
- Current concrete renderer: `crates/fret-render-wgpu/`
- Current native/web platform and runners: `crates/fret-platform-native/`,
  `crates/fret-platform-web/`, `crates/fret-runner-winit/`, and `crates/fret-runner-web/`
- Current aggregate launch/bootstrap paths: `crates/fret-launch/` and
  `ecosystem/fret-bootstrap/`
- Target package and release policy: `docs/dependency-policy.md` and `docs/repo-structure.md`
