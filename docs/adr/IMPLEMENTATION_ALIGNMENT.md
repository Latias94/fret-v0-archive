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
| [0334](0334-public-authoring-and-element-lowering-v2.md) | Partially aligned | U8's production Entity/View/RenderOnce/IntoElement path, capability contexts, placement publication, and compiler-backed downstream coherence are complete. The U8a author-contract amendment is not implemented: `UpdateCx` cannot allocate an Entity, unkeyed children still accept runtime iterators, conditional composition is accidental, and the final facade/startup path does not prove a closed ordinary author journey. | [`entity.rs`](../../crates/fret-runtime/src/entity.rs), [`authoring.rs`](../../crates/fret-ui/src/authoring.rs), [`vnext-facade-authoring`](../../tools/fixtures/vnext-facade-authoring) |
| [0335](0335-scoped-resources-and-transactional-extensions.md) | Partially aligned | Scoped Resources, transactional Extension graph mechanics, owner-bound work, required-missing current-placement retry, explicit `Reject | Reset | Migrate` replacement disposition, and a validated per-product Extension-origin index exist. The low-level manifest defaults to `Reject`; only explicit `Reset` crosses owner close, while `Reject` and currently unsupported `Migrate` return the incoming Extension with the old graph, owner, Resources, revision, and admission unchanged. The runtime-private migration substrate now has exact erased take/unchanged-restore and a move-only capturing/sealed batch whose tokens are transaction-bound and single-consumption; it is not yet connected to owner-bound codecs or the Extension transaction. Missing interests retain only code-free coordinates and schedule once after an eligible provider commit. Current production Window products remain incomplete and exact intersections remain restart-only before owner close. U9a must still make `Migrate` operational and add production Subscription/session, complete attribution, and pre-close retirement, followed by U8a's third-party builder/local-key/observation/per-scope surface. | [`migration.rs`](../../crates/fret-runtime/src/resource/migration.rs), [`store.rs`](../../crates/fret-runtime/src/resource/store.rs), [`extension_replacement.rs`](../../crates/fret-runtime/tests/extension_replacement.rs) |
| [0336](0336-owned-runtime-code-and-code-free-retention.md) | Partially aligned | Owner/epoch fencing, counted frame carriers, no-reap compound teardown, transferable pending declarations, exact external Window retirement/lifetime anchoring, validated single-use complete/incomplete product attribution, and borrowed current-head UI execution through paint now exist. Stateless Window-root action state uses the admitting product's stack-borrowed port, and execution panic fails closed with the exact phase. Production Window products still register incomplete because typed `Any`, provider-derived provenance, static-pointer, and other retained-field inventories are not closed; exact intersections lack pre-close retirement. Target-host submission/presentation, Entity allocation, and final old-epoch-zero work remain in their owning units. | [`authority.rs`](../../crates/fret-runtime/src/window_publication/authority.rs), [`publication.rs`](../../crates/fret-ui/src/publication.rs), [`ui_integration.rs`](../../crates/fret-runtime/src/ui_integration.rs) |
| [0337](0337-transactional-live-code-patching.md) | Not implemented | The legacy Subsecond trigger is not the target transaction. The mode-neutral recovery coordinator, artifact authenticity, mandatory disposition for the conditional in-process capability, irreversible boundary, and final restart policy are not yet implemented through the target owners. | [vNext plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) |
| [0338](0338-vnext-crate-topology-and-host-boundaries.md) | Not implemented | Narrow native/web source adapters exist, but the target topology and one runtime-owned Application lifecycle shared by fake/Test/native/web ports are not implemented. Complete hosts, target release, final package deletion, journey-backed release roots, and publication remain downstream parts of that same closure. | [`main.rs`](../../tools/fixtures/vnext-authoring/src/main.rs), [`fret-host-winit`](../../crates/fret-host-winit), [`package_disposition.toml`](../../tools/vnext/package_disposition.toml) |
| [0339](0339-query-resource-ownership-and-cache-lifecycles.md) | Not implemented | The current Query crate is a frozen legacy implementation. Resource-scoped service ownership, Entity entries, explicit observers, and owner-bound fetch execution remain. | [`fret-query`](../../ecosystem/fret-query), [vNext plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) |
| [0340](0340-host-neutral-accessibility-action-ingress.md) | Partially aligned | Typed host-neutral ingress, exact tree/revision validation, current-publication typed activation, and stale-publication rejection exist. Native/web host ownership and the removal of retained legacy accessibility hooks remain. | [`state.rs`](../../crates/fret-ui/src/accessibility/state.rs), [`ui_tree_accessibility.rs`](../../crates/fret-ui/src/tree/ui_tree_accessibility.rs), [`stateless_listener_publication.rs`](../../crates/fret-ui/tests/stateless_listener_publication.rs) |
| [0341](0341-capability-scoped-ui-handler-contexts.md) | Partially aligned | `ViewCx::listener` is result-generic, current pointer/keyboard/accessibility activation uses exact publication membership, and stateless Window-root action state flows through the admitting phase rather than an `Application`-only bridge. Pressable binding/invocation still fixes `Listener<ActivateReason, ()>`; the U8a typed `ActivateOutcome`/`ActionFailure` protocol and placement-aware request batch are absent, while legacy `UiTree` action hooks remain U9b debt. | [`handler.rs`](../../crates/fret-ui/src/authoring/handler.rs), [`ui_integration.rs`](../../crates/fret-runtime/src/ui_integration.rs), [`stateless_listener_publication.rs`](../../crates/fret-ui/tests/stateless_listener_publication.rs) |
| [0342](0342-frame-local-advanced-elements-and-sealed-node-dispatch.md) | Partially aligned | Provider contexts are counted lexical frame carriers, and sealed node/kernel stores cover several mechanism families. Two generic element-state maps, retained hook carriers, universal phase dispatch, and final advanced-Element release ownership remain. | [`cx.rs`](../../crates/fret-ui/src/elements/cx.rs), [`kernel_state.rs`](../../crates/fret-ui/src/elements/runtime/kernel_state.rs), [`runtime.rs`](../../crates/fret-ui/src/elements/runtime.rs) |
| [0343](0343-placement-owned-virtual-list-windowing.md) | Not implemented | Virtual-list host data is moving into a sealed store, but retained row-construction callbacks and mini reconciliation still bypass ordinary View rendering and publication-owned membership. | [`windowed_surface_host.rs`](../../crates/fret-ui/src/windowed_surface_host.rs), [`virtual_list.rs`](../../crates/fret-ui/src/tree/prepaint/virtual_list.rs), [`retained.rs`](../../crates/fret-ui/src/declarative/tests/virtual_list/retained.rs) |
| [0344](0344-view-placements-and-atomic-window-publication.md) | Partially aligned | Placement/render-attempt identity, one Window head, exact handler/source membership, required-missing Resource retry, panic-isolated shutdown, exact old-product proof before source activation, one strong Application/UI anchor, and borrowed current-head UI execution through paint exist. Missing lookup failure leaves the head unchanged and only a later eligible committed provider schedules the still-current placement. Same-ID replacement cannot reach retired paint/action/text state, and failure fences the exact phase. Production attribution remains incomplete and exact hits still require restart instead of all-Window pre-close retirement. Host submission/presentation, sealed UI epoch participation, code-free interaction transfer, and atomic focus/input/cache/virtual-list/Query products remain in their owning units. | [`store.rs`](../../crates/fret-runtime/src/window_publication/store.rs), [`publication.rs`](../../crates/fret-ui/src/publication.rs), [`view_publication.rs`](../../crates/fret-runtime/tests/view_publication.rs) |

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
