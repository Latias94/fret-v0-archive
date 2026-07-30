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

Implementation status and known gaps are maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

The old accessibility path routed separate host hooks and simulated focus, keyboard, command, or
text input. Most actions carried only `NodeId`, so they could not prove which Window, tree, or
semantics snapshot advertised the operation. Stale requests could mutate unrelated current state,
role policy leaked into integration code, and `()` results hid whether an action was handled or
rejected.

Moving those functions into `fret-ui` would not fix ownership or correctness. vNext needs one
portable request, complete validation before mutation, exact target dispatch, and observable
fail-closed outcomes.

## Decision

### One portable request

`fret-core` owns a code-free request equivalent to:

```rust,ignore
pub struct SemanticsActionRequest {
    pub window: AppWindowId,
    pub tree: SemanticsTreeId,
    pub revision: SemanticsRevision,
    pub target: NodeId,
    pub action: SemanticsAction,
}
```

`SemanticsAction` has typed platform-neutral variants for focus, invoke, text/numeric value
replacement, increment/decrement, scrolling, text selection, and selected-text replacement.
Payloads are owned and numeric values are finite.

Each `UiTree` instance has a non-reused `SemanticsTreeId`; every published snapshot advances a
`SemanticsRevision`. Hosts retain and echo those coordinates. `NodeId` alone is insufficient because
tree rebuild can otherwise create an ABA match. AccessKit and DOM/ARIA adapters translate native
requests into the portable value; native action types never enter `fret-ui`.

### One UI-owned dispatch boundary

The mechanism exposes one operation in substance:

```rust,ignore
UiTree::dispatch_accessibility_action(
    &mut self,
    app: &mut Application,
    request: SemanticsActionRequest,
) -> SemanticsActionOutcome
```

Private modules may split the implementation, but there are no public per-action free functions,
replaceable services/application traits, AccessKit-valued ingress, or diagnostics bypass.

### Validate completely before mutation

Dispatch validates in order:

1. Window, tree, and revision identify the currently admissible snapshot;
2. target is live, attached, and a member of that snapshot;
3. target is reachable under the current focus/input barrier;
4. the exact action is advertised by the target;
5. disabled, read-only, composition, and payload constraints allow it;
6. the retained binding resolves to the current owner, epoch, handler signature, and publication.

Any failure returns a typed `Rejected(reason)` and changes no focus, text, selection, Entity,
Resource, scroll, command/effect queue, redraw state, or semantics revision. Dispatch never falls
back to a root, active selection, ancestor, guessed role, synthesized key, or another target.

A host may drain several requests captured from the same publication in one runtime tick. After the
first handled request dirties semantics, later requests from that exact tick/tree/revision remain
admissible only if target, barrier, capability, payload, binding, and current publication validation
still pass. Any unrelated semantics dirtying, tick change, publication change, teardown, or
tree/revision change ends this narrow batch admission.

Rejections distinguish at least wrong Window, stale tree/snapshot/target, barrier rejection,
unsupported action, disabled, read-only, active composition, invalid payload, and stale handler.
Hosts report the outcome but do not retry against another target.

### Dispatch the advertised target operation

Capability and binding share one source of truth. Roles and metadata do not manufacture actions.
Retained products store a sealed built-in operation or generational `HandlerId`, never closures,
trait objects, or app payloads.

- Focus alone changes focus by definition.
- Invoke does not implicitly focus or synthesize Enter/Space.
- Text and selection actions address the requested text control directly.
- Numeric set/increment/decrement produce one logical operation on the requested component.
- Scroll addresses the requested scroll target directly.

Component policy owns clamping, steps, thumb selection, and formatting. UI mechanism owns validation,
barriers, exact routing, publication synchronization, and outcomes.

### Advertise exact capabilities

Complete-value replacement, text selection, and selected-text replacement are distinct. Numeric
metadata describes state but does not advertise mutability. Non-finite numeric input and incomplete
bindings are rejected rather than reinterpreted.

Capability discovery is read-only. Bound controls synchronize state while producing semantics,
before discovery; discovery itself cannot mutate widget, Entity, Resource, or runtime state.

### Keep platform policy at the adapter

Adapters may normalize native finite scroll units according to documented target policy. They may
not focus, synthesize input, inspect application state, or invoke component callbacks. Hosts queue
portable requests and publish outcomes; `fret-ui` is the sole coordinator.

```mermaid
sequenceDiagram
    participant H as Host adapter
    participant U as UI ingress
    participant B as Published binding
    H->>U: Portable request + snapshot coordinates
    U->>U: Validate Window/tree/revision/target/barrier/capability
    U->>B: Validate owner/epoch/signature/publication
    alt valid
        B-->>U: Execute exact target operation
        U-->>H: Handled outcome
    else invalid
        U-->>H: Typed rejection, zero mutation
    end
```

## Consequences

### Positive

- Stale and cross-Window actions cannot disturb current focus or state.
- AccessKit and DOM/ARIA use one portable contract.
- Capability, handler availability, and owner/epoch lifetime share one validation path.
- UI mechanism no longer embeds keyboard or slider recipe policy.
- Hosts receive precise outcomes.

### Costs

- Semantics publication carries tree/revision coordinates and exact bindings.
- Components bind direct operations instead of relying on key simulation.
- Host fan-out paths require replacement.
- Tests must prove zero-side-effect rejection.

## Rejected Alternatives

- **Move old free functions into `fret-ui`:** preserves stale mutation, role heuristics, simulation,
  and opaque outcomes.
- **Keep per-action host hooks:** duplicates validation and makes hosts policy owners.
- **Use only `NodeId`:** cannot reject old-Window, old-tree, or old-snapshot ABA.
- **Fallback to root or active text selection:** can mutate an unrelated live control.
- **Retain closures beside semantics nodes:** violates owner/epoch teardown and code-free retention.
- **Infer capability from role or metadata:** may advertise an operation with no valid binding.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| A stale native callback is rebound to current state. | Carry all available coordinates and revalidate the complete current snapshot before mutation. |
| Same-tick batching admits a genuinely stale retry. | Restrict admission to one tick/publication and clear it on any unrelated semantics dirtying or lifecycle change. |
| Capability and implementation drift. | Generate both advertisement and binding from one source and require an exact operation. |
| Recipe policy leaks into UI mechanism. | Keep clamping, step, formatting, and role adaptation in components/platform adapters. |

## Required Evidence

Alignment requires reproducible evidence that:

1. Every action and rejection reason has focused tests, including wrong Window, old tree/revision,
   removed target, and same-`NodeId` ABA.
2. Every rejected request preserves all observable focus, text, selection, Entity/Resource, scroll,
   queue, redraw, and semantics state.
3. Same-tick batches converge only under the narrow admission rule, and unrelated dirtying ends it.
4. Native and web adapters attach the strongest available publication coordinates and expose any
   upstream causal-provenance limitation explicitly.
5. Capability publication requires exact direct bindings; roles and numeric metadata alone cannot
   advertise operations.
6. Source policy rejects public per-action ingress, keyboard simulation, role-based routing, and
   retained callback code in accessibility products.
7. Handler reachability and semantics products converge on ADR 0344's current Window publication.
