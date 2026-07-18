# ADR 0340: Host-Neutral Accessibility Action Ingress

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "aligned-with-known-gaps",
  "vnext_contract_domains": [
    "accessibility-action-ingress"
  ],
  "supersedes": [],
  "amends": [
    "0033",
    "0288"
  ]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Aligned (with known gaps)

Date: 2026-07-15

Last amended: 2026-07-18

Decision owner: semantics snapshot coordinates, backend-neutral accessibility requests,
capability validation, target-only dispatch, rejection outcomes, and action-handler ownership.

## Context

The pre-vNext accessibility path decodes AccessKit requests into separate runner hooks, forwards
them through the app driver, and finally simulates focus, keyboard, command, or text input in
`fret-ui-app`. That path proved the required action vocabulary, but it has four correctness and
ownership defects:

- most actions carry only a `NodeId`, so a request cannot prove which window, tree instance, or
  semantics snapshot advertised the action;
- a stale target can replace the current focus and then fall through normal root routing, changing
  unrelated state instead of failing closed;
- role-to-key and slider key-sequence policy is mixed into the UI integration bridge;
- ten free functions returning `()` prevent hosts from distinguishing handled, stale,
  unsupported, blocked, and invalid requests.

Moving those functions unchanged into `fret-ui` would move the file without fixing the contract.
vNext instead needs one portable ingress whose rejected paths are observable and have zero side
effects.

## Decision

### 1. Use one backend-neutral request

`fret-core` owns code-free request values equivalent to:

```rust,ignore
pub struct SemanticsActionRequest {
    pub window: AppWindowId,
    pub tree: SemanticsTreeId,
    pub revision: SemanticsRevision,
    pub target: NodeId,
    pub action: SemanticsAction,
}
```

`SemanticsAction` has typed variants for focus, invoke, text and numeric value replacement,
increment, decrement, scroll delta, text selection, and selected-text replacement. Payloads are
owned, finite where numeric, and platform-neutral. AccessKit and future DOM/ARIA adapters translate
their native requests into this value; native action types never enter `fret-ui`.

Each `UiTree` instance receives a non-reused `SemanticsTreeId`. Every published semantics snapshot
advances a `SemanticsRevision`. A host must retain these coordinates with the published snapshot
and echo them in later requests. `NodeId` alone is never sufficient because rebuilding a tree can
otherwise create an ABA match.

### 2. Expose one UI-owned dispatch entry point

The public mechanism surface is one method:

```rust,ignore
UiTree::dispatch_accessibility_action(
    &mut self,
    app: &mut Application,
    request: SemanticsActionRequest,
) -> SemanticsActionOutcome
```

The implementation may be split under a private `accessibility` module. It does not expose an
`actions` module, per-action free functions, `dyn UiServices`, a replaceable application-container
trait, AccessKit values, or a diagnostics bypass accepting a preferred role.

### 3. Validate completely before mutation

Dispatch validates, in order:

1. window, tree ID, and semantics revision match the currently published snapshot;
2. the target is a live member of that snapshot and remains attached to the current tree;
3. the target is reachable under the current focus/input barrier;
4. the exact action is advertised by the target's semantics capability;
5. disabled, read-only, composition, and payload constraints permit the action;
6. the retained action binding still resolves to the same owner and code epoch.

Any failure returns `Rejected(reason)` without changing focus, selection, text, model/entity or
Resource state, scroll position, command/effect queues, redraw state, or semantics revision.
There is no default-root, active-selection, ancestor-search, role-guessing, or text fallback after
validation fails.

A host may drain more than one request captured from the same publication during one runtime tick.
The first handled request makes semantics dirty, but later requests with the same tick, tree ID, and
revision remain admissible without an intermediate publication. Every request still repeats target,
barrier, capability, payload, and binding validation against live state. This narrow admission is
cleared by any non-action semantics dirtying, a tick change, publication replacement or removal, a
tree/revision change, or teardown. It therefore distinguishes a runner batch from a retry against a
genuinely stale snapshot.

Rejection reasons distinguish at least wrong window, stale tree, stale snapshot, stale target,
barrier rejection, unsupported action, disabled, read-only, active composition, invalid payload,
and stale handler. Hosts may log or report the result but cannot retry it against another target.

### 4. Route directly to the advertised target binding

Semantics action capability and dispatch binding share one source of truth. A node cannot advertise
an action merely because its role usually supports one. Normal retained products store only a
stable built-in operation or generational `HandlerId`; closures, trait objects, and app payloads
remain in the runtime's owner/epoch registries under ADR 0336.

Focus is the only action that changes focus by definition. Invoke does not implicitly focus and
does not synthesize Enter or Space. Text actions address the requested text control directly.
Numeric set/increment/decrement address the component's numeric operation directly and produce one
logical commit. Scroll addresses the requested scroll target directly.

Component policy owns clamping, step selection, multi-thumb selection, and value formatting.
`fret-ui` owns validation, target routing, focus/barrier enforcement, snapshot synchronization, and
fail-closed outcomes.

### 5. Advertise exact capabilities

`SemanticsActions` represents distinct operations. In particular, replacing the complete value,
setting text selection, and replacing selected text are separate capabilities. Adapters cannot
infer `ReplaceSelectedText` from `set_value`, a `TextField` role, or the presence of value text.

Numeric metadata describes state; it does not by itself advertise mutability. Non-finite payloads
and incomplete numeric bindings are rejected and never reinterpreted as text.

This corrects the earlier oracle that advertised set/increment/decrement actions from numeric
metadata alone. The replacement tests require a direct numeric binding and preserve metadata as
read-only state otherwise. The reviewed mechanism baseline transition is
`8cf8835ffea3a4e5d457c36949945779504cefd63b460426655b0ba7e33a331a` ->
`ee9b12e3535bd9000bf63955bae6e15d241b08ff3d0977db152f55aa45b1e15f`. ADR 0338 separately
records the concrete-`Application` source-oracle churn included in that digest; this ADR authorizes
only the accessibility capability and same-tick batch-admission behavior described here.

Capability discovery is a pure widget query. `Widget::accessibility_action_capabilities` receives
`&self`; its opaque context is a runtime-owned lease with no public mutation surface. Bound text
controls synchronize during semantics production, before capability discovery, rather than
mutating widget or model state while the publication is being bound.

### 6. Keep platform policy at the adapter boundary

Platform adapters may translate native scroll units into a portable finite delta using documented
adapter policy. They may not focus a target, synthesize input, inspect application state, or invoke
component callbacks. Hosts queue requests and publish outcomes; `fret-ui` remains the sole focus
and action coordinator.

## Implementation Alignment

The portable ingress and its UI-owned dispatch contract are implemented:

- `fret-core` owns tree/revision coordinates, typed requests, typed payloads, outcomes, and reject
  reasons;
- `fret-ui::UiTree` publishes one coordinated snapshot and binding table, then validates the full
  request before focus, widget, model, Resource, scroll, invalidation, or redraw mutation;
- publication intersects explicit semantics declarations with pure, target-local Widget
  capabilities; roles and numeric metadata do not manufacture operations;
- built-in focus, direct text editing, direct scrolling, declarative activation, selectable-text
  selection, and typed declarative numeric hooks converge without keyboard simulation;
- mismatched binding ownership returns `StaleHandler`, while a `SetValue` payload whose text versus
  numeric kind disagrees with the current binding returns `InvalidPayload`.
- same-tick requests decoded from one publication can all converge after an earlier request dirties
  semantics; external dirtying immediately ends that admission, while stale coordinates and stale
  target/binding checks remain fail-closed.

Three known gaps remain:

- declarative component callbacks are still retained as `Arc` hooks in the current
  `ElementRuntime` state and bindings are fenced by `StableNodeHandle` generation. They have not
  yet been migrated to ADR 0336's generational `HandlerId` registry and therefore do not carry a
  complete owner/code-epoch proof. U9 must replace that retention path;
- stock AccessKit does not carry publication provenance on an action callback. In the versions
  pinned by this repository, `accesskit_windows` 0.32.x reads and resolves a complex action against
  its consumer tree, releases that tree read guard, and only then calls the action handler, while
  `accesskit` 0.24.x `ActionRequest` carries action/tree/node/data but no publication revision.
  Fret therefore cannot prove which native tree read caused a callback. The host bridge binds the
  callback to the current `PublishedSemanticsSnapshot` at decode time, and the UI ingress then
  revalidates the complete current window/tree/revision/target/capability contract before mutation.
  This prevents stale or no-longer-authorized execution, but it is current-state validation rather
  than causal OS-read provenance. U9 handler ownership cannot close this upstream limitation;
  closure requires a native callback token/revision or a Fret-owned adapter seam.
- the current semantics snapshot and accessibility binding table are still published by the
  mutable `UiTree` path. U8 introduces ADR 0344's runtime-owned `WindowPublicationId` head and a
  minimal `WindowUiRuntime` product arena, but semantics and accessibility bindings are not sealed
  members of that publication. Until U9 and the target-host units bind semantics, handlers, and
  tree products to one reachable head, the accessibility tests prove exact local tree/revision
  validity rather than end-to-end runtime-publication reachability.

All gaps must close before this ADR can be marked fully aligned.

## Consequences

### Positive

- stale and cross-window actions fail closed without disturbing live focus or state;
- AccessKit and DOM/ARIA ingress converge on one testable portable contract;
- action capability, handler availability, and owner/epoch lifetime cannot drift independently;
- UI mechanism no longer embeds keyboard or slider recipe policy;
- diagnostics can report a precise outcome instead of inferring success from later snapshots.

### Costs

- semantics publication gains tree and revision coordinates;
- components must bind direct operations instead of relying on synthetic keyboard events;
- current runner and bootstrap hook fan-out must be replaced during migration;
- tests must cover zero-side-effect rejection, not only successful convergence.

## Rejected Alternatives

- **Move the existing free functions into `fret-ui`:** preserves stale mutation, role heuristics,
  key simulation, and an unreportable `()` result.
- **Keep nine host driver hooks:** duplicates validation and makes every host an action-policy
  owner.
- **Use `NodeId` as the only coordinate:** cannot reject old-window, old-tree, or old-snapshot ABA.
- **Fallback to root or active text selection:** can mutate an unrelated live control.
- **Store retained closures beside semantics nodes:** violates owner/epoch teardown and U9's
  code-free retention contract.
- **Infer capability from role or metadata:** advertises actions whose exact target operation may
  not exist.

## Required Evidence and Gates

- focused tests for every accepted action and every rejection reason;
- removed-after-publish, other-window, old-tree, old-revision, and same-`NodeId` ABA cases;
- assertions that rejected requests preserve focus, entity/Resource state, text/selection,
  scroll, command/effect count, redraw state, and semantics revision;
- AccessKit decode tests proving native requests carry the published portable coordinates;
- host bridge tests proving callbacks bind the current publication at decode time, together with
  an explicit provenance limitation until native callbacks carry a publication token/revision;
- same-tick multi-action drain tests plus an external-dirty interruption test;
- source gates rejecting public per-action free functions, `UiServices` ingress, keyboard
  simulation, and role-based dispatch in `fret-ui` accessibility code;
- ADR 0338 portability and U9 code-free-retention gates.
