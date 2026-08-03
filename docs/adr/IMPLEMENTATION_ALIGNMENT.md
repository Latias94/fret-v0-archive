# ADR Implementation Alignment

This page is the current implementation view for the accepted vNext contract owners. It is
non-normative: each ADR defines the target contract, while code and tests are the implementation
evidence.

The historical all-ADR matrix was retired because it duplicated decision status, accumulated
implementation journals inside table cells, and drifted from both ADR metadata and code. Historical
decisions remain available in this directory and in Git history; they are not copied into a second
status database here.

## Status Vocabulary

- **Aligned**: the required contract and evidence are complete.
- **Aligned (with known gaps)**: the contract is usable; explicitly bounded non-blocking gaps remain.
- **Partially aligned**: important parts exist, but the contract cannot yet be treated as complete.
- **Not implemented**: existing code may provide substrate, but not the contract as a whole.

Acceptance and implementation are independent. An accepted vNext ADR starts as `Not implemented`
and advances only with production code plus behavior-level tests.

## Active Contracts

| ADR | Alignment | Current boundary | Evidence anchors |
| --- | --- | --- | --- |
| [0334](0334-public-authoring-and-element-lowering-v2.md) | Partially aligned | U8's production Entity/View/RenderOnce/IntoElement path, capability contexts, placement publication, and compiler-backed downstream coherence are complete. The legacy authoring surface, final startup/scaffold, consumer migration, and facade deletion still block one coherent public model. | [`entity.rs`](../../crates/fret-runtime/src/entity.rs), [`main.rs`](../../tools/fixtures/vnext-authoring/src/main.rs), [`vnext-facade-authoring`](../../tools/fixtures/vnext-facade-authoring) |
| [0335](0335-scoped-resources-and-transactional-extensions.md) | Partially aligned | Scoped Resources, transactional Extensions, and owner-bound work exist. Required-missing interest/retry, a single-use runtime-private Resource batch, and production Subscription activation remain incomplete; legacy consumers and target-host composition also remain. | [`resource`](../../crates/fret-runtime/src/resource), [`activation.rs`](../../crates/fret-runtime/src/extension/activation.rs), [`component_resource_observation.rs`](../../crates/fret-ui/tests/component_resource_observation.rs) |
| [0336](0336-owned-runtime-code-and-code-free-retention.md) | Partially aligned | Owner/epoch fencing, counted frame carriers, and several sealed retained products exist. Live-runtime direct carrier teardown unregisters its temporary execution lease without reaping, distinguishes value, accounting, and reaper failures, and gives Handler/Resource batches and shutdown one final reap boundary. Pending Handler/source declarations move one value-plus-lease carrier on their original ledger, while compound Entity, Resource, Task, and Entity-Task callbacks defer reaping and preserve callback-first arbitration. External `WindowUiPublication` retention now produces an exact single-use old-product proof before runtime retirement and source activation. Two Window-retained typed-`Any` fields, the Application/UI lifetime anchor, exact Extension attribution, and final old-epoch-zero coordination still remain. No source parser is treated as a safety proof. | [`application.rs`](../../crates/fret-runtime/src/application.rs), [`transaction.rs`](../../crates/fret-runtime/src/window_publication/transaction.rs), [`publication.rs`](../../crates/fret-ui/src/publication.rs) |
| [0337](0337-transactional-live-code-patching.md) | Not implemented | The legacy Subsecond trigger is not the target transaction. The mode-neutral recovery coordinator, artifact authenticity, mandatory disposition for the conditional in-process capability, irreversible boundary, and final restart policy are not yet implemented through the target owners. | [vNext plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) |
| [0338](0338-vnext-crate-topology-and-host-boundaries.md) | Not implemented | Narrow native/web source adapters exist, but complete hosts, target-surface ownership, backend-neutral composition, final package deletion, journey-backed release roots, and release waves do not. Automated publication is intentionally absent until U24b freezes the exact closure and U17 can consume one validated wave. | [`fret-host-winit`](../../crates/fret-host-winit), [`fret-host-web`](../../crates/fret-host-web), [`package_disposition.toml`](../../tools/vnext/package_disposition.toml) |
| [0339](0339-query-resource-ownership-and-cache-lifecycles.md) | Not implemented | The current Query crate is a frozen legacy implementation. Resource-scoped service ownership, Entity entries, explicit observers, and owner-bound fetch execution remain. | [`fret-query`](../../ecosystem/fret-query), [vNext plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) |
| [0340](0340-host-neutral-accessibility-action-ingress.md) | Partially aligned | Typed host-neutral ingress, exact tree/revision validation, current-publication typed activation, and stale-publication rejection exist. Native/web host ownership and the removal of retained legacy accessibility hooks remain. | [`state.rs`](../../crates/fret-ui/src/accessibility/state.rs), [`ui_tree_accessibility.rs`](../../crates/fret-ui/src/tree/ui_tree_accessibility.rs), [`stateless_listener_publication.rs`](../../crates/fret-ui/tests/stateless_listener_publication.rs) |
| [0341](0341-capability-scoped-ui-handler-contexts.md) | Partially aligned | `ViewCx::listener` and `ComponentCx::listener` lower Entity-placement or stateless Window-root activation callbacks into one publication-gated `Listener` surface. Current pointer, keyboard, and accessibility activation use exact publication membership. The sibling runtime/UI bridge still exposes `Application` internally, and broader legacy action/text-input hooks plus the old callback generation remain. | [`handler.rs`](../../crates/fret-ui/src/authoring/handler.rs), [`ui_integration.rs`](../../crates/fret-runtime/src/ui_integration.rs), [`stateless_listener_publication.rs`](../../crates/fret-ui/tests/stateless_listener_publication.rs) |
| [0342](0342-frame-local-advanced-elements-and-sealed-node-dispatch.md) | Partially aligned | Provider contexts are counted lexical frame carriers, and sealed node/kernel stores cover several mechanism families. Two generic element-state maps, retained hook carriers, universal phase dispatch, and final advanced-Element release ownership remain. | [`cx.rs`](../../crates/fret-ui/src/elements/cx.rs), [`kernel_state.rs`](../../crates/fret-ui/src/elements/runtime/kernel_state.rs), [`runtime.rs`](../../crates/fret-ui/src/elements/runtime.rs) |
| [0343](0343-placement-owned-virtual-list-windowing.md) | Not implemented | Virtual-list host data is moving into a sealed store, but retained row-construction callbacks and mini reconciliation still bypass ordinary View rendering and publication-owned membership. | [`windowed_surface_host.rs`](../../crates/fret-ui/src/windowed_surface_host.rs), [`virtual_list.rs`](../../crates/fret-ui/src/tree/prepaint/virtual_list.rs), [`retained.rs`](../../crates/fret-ui/src/declarative/tests/virtual_list/retained.rs) |
| [0344](0344-view-placements-and-atomic-window-publication.md) | Partially aligned | Placement/render-attempt identity, one Window head, exact handler/source membership, and panic-isolated shutdown exist. Current-head execution shares one borrowed exact-publication phase. Safe publication requires the registered prepared typestate; replacement then requires an exact runtime/Window/retired-publication/swap-nonce proof, retires old runtime products, and only then exposes source activation. One Application/UI lifetime anchor, Extension-owner attribution, required-missing Resource interest, sealed UI epoch participant, code-free interaction transfer, and atomic focus/input/cache/virtual-list/Query products remain. | [`transaction.rs`](../../crates/fret-runtime/src/window_publication/transaction.rs), [`publication.rs`](../../crates/fret-ui/src/publication.rs), [`published_retirement_requires_proof`](../../tools/fixtures/vnext-authoring/cases/published_retirement_requires_proof/src/lib.rs) |

## Evidence Rules

1. Keep one row per active contract owner, with at most one current gap and three evidence anchors.
2. Put execution detail in the active workstream or an immutable wiki evidence shard, never in this
   table or an ADR implementation appendix.
3. Do not copy volatile counts into prose. Use Rust tests for behavior, compile fixtures for Rust
   surface facts, and Cargo metadata gates for dependency facts. Temporary inventories may report
   only a named, monotonically shrinking migration budget and must not claim semantic safety.
4. Update ADR metadata and this page in the same change when an alignment status advances.
5. Superseded ADRs remain decision history. They are not active implementation owners and do not get
   rows here.

The active execution authority is the
[vNext architecture plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and its
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/).
