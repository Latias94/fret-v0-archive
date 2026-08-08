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
| [0335](0335-scoped-resources-and-transactional-extensions.md) | Partially aligned | Scoped Resources, graph/migration mechanics, sessions/deadlines, exact Task/Subscription generations, per-product Extension attribution, and the ordinary before-`Closing` retained-UI recovery disposition exist. The remaining V1 Extension author boundary includes declaration-bound provider authority plus U8a's builder/local-key/typed-slot/observation/per-scope APIs. The all-Window path remains conditional U10b substrate behind an explicit unsafe, runtime-bound owner-crate test authority; ordinary safe replace/uninstall/cascade cannot enter it. | [`application.rs`](../../crates/fret-runtime/src/resource/application.rs), [`transaction.rs`](../../crates/fret-runtime/src/extension/transaction.rs), [`registrar.rs`](../../crates/fret-runtime/src/extension/registrar.rs) |
| [0336](0336-owned-runtime-code-and-code-free-retention.md) | Partially aligned | Owner/epoch fencing, counted and transferable carriers, no-reap compound teardown, exact Window lifetime anchoring, validated product attribution, borrowed current-head execution, recursive retained-product auditing, explicit legacy blockers, and the retained-UI before-`Closing` disposition gate close the U9a mandatory safety floor. U9b must remove the remaining generic retained-state generation, while U8a still owns dynamic Entity lifetime-domain allocation evidence. Conditional all-Window finalization is U10b substrate rather than an author/host prerequisite. | [`application.rs`](../../crates/fret-runtime/src/application.rs), [`census.rs`](../../crates/fret-runtime/src/census.rs), [`mod.rs`](../../crates/fret-ui/src/tree/mod.rs) |
| [0337](0337-transactional-live-code-patching.md) | Not implemented | The legacy Subsecond trigger is not the target transaction. The mode-neutral recovery coordinator, artifact authenticity, shared conditional all-Window coordinator, presentation/final-epoch proof, mandatory disposition, irreversible boundary, and final restart policy are not implemented through the target owners. Existing reconstruction typestates remain conditional substrate behind the unsupported unsafe regression seam. | [vNext plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) |
| [0338](0338-vnext-crate-topology-and-host-boundaries.md) | Not implemented | Narrow native/web source adapters exist, but the target topology and one runtime-owned Application lifecycle shared by fake/Test/native/web ports are not implemented. Complete hosts, target release, final package deletion, journey-backed release roots, and publication remain downstream parts of that same closure. | [`main.rs`](../../tools/fixtures/vnext-authoring/src/main.rs), [`fret-host-winit`](../../crates/fret-host-winit), [`package_disposition.toml`](../../tools/vnext/package_disposition.toml) |
| [0339](0339-query-resource-ownership-and-cache-lifecycles.md) | Not implemented | The current Query crate is a frozen legacy implementation. Resource-scoped service ownership, Entity entries, explicit observers, and owner-bound fetch execution remain. | [`fret-query`](../../ecosystem/fret-query), [vNext plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) |
| [0340](0340-host-neutral-accessibility-action-ingress.md) | Partially aligned | Typed host-neutral ingress, exact tree/revision validation, current-publication typed activation, and stale-publication rejection exist. Native/web host ownership and the removal of retained legacy accessibility hooks remain. | [`state.rs`](../../crates/fret-ui/src/accessibility/state.rs), [`ui_tree_accessibility.rs`](../../crates/fret-ui/src/tree/ui_tree_accessibility.rs), [`stateless_listener_publication.rs`](../../crates/fret-ui/tests/stateless_listener_publication.rs) |
| [0341](0341-capability-scoped-ui-handler-contexts.md) | Partially aligned | `ViewCx::listener` is result-generic, current pointer/keyboard/accessibility activation uses exact publication membership, and a stateless listener's captured-Entity update now carries an opaque admitted-scope token so `UpdateCx` resolves Window -> Workspace -> App without exposing raw scope authority. Pressable binding/invocation still fixes `Listener<ActivateReason, ()>`; the U8a typed `ActivateOutcome`/`ActionFailure` protocol, narrow stateless context, and placement-aware request batch are absent, while legacy `UiTree` action hooks remain U9b debt. | [`component.rs`](../../crates/fret-ui/src/component.rs), [`ui_integration.rs`](../../crates/fret-runtime/src/ui_integration.rs), [`stateless_listener_publication.rs`](../../crates/fret-ui/tests/stateless_listener_publication.rs) |
| [0342](0342-frame-local-advanced-elements-and-sealed-node-dispatch.md) | Partially aligned | Provider contexts are counted lexical frame carriers, and sealed node/kernel stores cover several mechanism families. Two generic element-state maps, retained hook carriers, universal phase dispatch, and final advanced-Element release ownership remain. | [`cx.rs`](../../crates/fret-ui/src/elements/cx.rs), [`kernel_state.rs`](../../crates/fret-ui/src/elements/runtime/kernel_state.rs), [`runtime.rs`](../../crates/fret-ui/src/elements/runtime.rs) |
| [0343](0343-placement-owned-virtual-list-windowing.md) | Not implemented | Virtual-list host data is moving into a sealed store, but retained row-construction callbacks and mini reconciliation still bypass ordinary View rendering and publication-owned membership. | [`windowed_surface_host.rs`](../../crates/fret-ui/src/windowed_surface_host.rs), [`virtual_list.rs`](../../crates/fret-ui/src/tree/prepaint/virtual_list.rs), [`retained.rs`](../../crates/fret-ui/src/declarative/tests/virtual_list/retained.rs) |
| [0344](0344-view-placements-and-atomic-window-publication.md) | Partially aligned | Placement/render-attempt identity, one Window head, detached prepare, atomic head swap, exact handler/source membership, required-missing retry, panic-isolated retirement, ordinary focus/owned-Scroll patches, and the retained-UI before-`Closing` recovery disposition exist. The single current gap is baseline ordinary-publication closure across complete interaction policy and placement-owned VirtualList identity. Fresh-placement all-Window reconstruction/finalization is production-shaped conditional U10b substrate and does not count toward baseline alignment or production enablement. | [`store.rs`](../../crates/fret-runtime/src/window_publication/store.rs), [`interaction_snapshot.rs`](../../crates/fret-ui/src/interaction_snapshot.rs), [`epoch_participant.rs`](../../crates/fret-ui/src/publication/epoch_participant.rs) |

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
