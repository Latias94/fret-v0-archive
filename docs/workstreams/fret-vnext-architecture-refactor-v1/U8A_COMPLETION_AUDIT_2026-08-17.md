# U8a Completion Audit — 2026-08-17

Status: Complete

Authoritative unit:
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md` (`U8a`)

## Decision

U8a is complete. All ten acceptance scenarios have production-path implementation evidence,
owner-crate behavior coverage, and compiler-backed downstream coverage at the current checkpoint.
The implementation reuses the existing Entity, Resource, Extension, Handler, Window-publication,
and lifecycle owners; it does not add a second runtime, authoring adapter, public Application escape,
or target-specific authoring doctrine.

This decision also satisfies U14a's declared U8a dependency. U14a's implementation and behavior
scenarios were already complete before this audit.

## Scenario closure

| Scenario | Current implementation and proof | Result |
| --- | --- | --- |
| 1. Event-time Entity allocation and lifetime domains | `UpdateCx::try_new_entity`, Application allocation/lifetime-domain tests, and the public TestApp editor flow prove accepted create/reorder/release, value-preserving rejection, comparable-domain selection, domain fencing, and exact-once destruction. | Complete |
| 2. Capability exclusions and cross-owner async origin | Rustc fixtures reject allocation outside the exact checked `UpdateCx`. Runtime and production Extension-handler tests preserve executable origin separately from the target Entity across Task, TaskLocal, Subscription, callback re-entry, nested allocation, and either-axis close. | Complete |
| 3. Fixed and canonical keyed identity | Sealed arrays/tuples own `.children`; canonical `ElementKey` owns dynamic identity. UI tests cover duplicate and hash-collision rejection before lowering, keyed insertion/removal/reorder, placement continuity, regenerated Handler routing, and focus preservation. Compile fixtures reject `Vec`, mapped iterators, arbitrary `Hash`, and downstream sealed-trait implementations. | Complete |
| 4. Explicit conditional composition and precise capture | `optional_child` and sealed `EitherElement` publish and retire exact branch identity without `AnyElement`, boxing, or blanket `Option<T>: IntoElement`. Positive and negative fixtures cover owned results and borrow escape. | Complete |
| 5. Fixed typed activation outcome | Stateful and stateless Pressable paths share `Result<ActivateOutcome, ActionFailure>`. Runtime/UI tests cover request coalescing, conflict rejection, author failure, stale membership, drain-time recovery, focus policy, and operation-bound recovery authority. | Complete |
| 6. Provider-local Extension and Resource authority | `LocalContributionKey`, exact Resource provider descriptors, move-only declared/activation slots, runtime-owned required disposition, pure-data root sessions, and focused App Resource migration are covered by runtime transaction tests and facade compile contracts. | Complete |
| 7. Root/child sessions and ExtensionPoint observation | The exact root and `(ExtensionId, LocalContributionKey, ScopeId)` child-session kernels own Task/Subscription retention and quiescence. View/Component ExtensionPoint observation retains exact provider leases and code-free dependency stamps with exact invalidation. | Complete |
| 8. EachWorkspace/EachWindow products and exact close | Focused per-scope Resource, Task, and Subscription factories cover current and future scopes, all-before-submit/activation staging, clean unpublished rollback, exact one-scope close, replacement, uninstall, FinalExit acknowledgement, retained-UI recovery, Workspace close-policy stability, and Window detach. | Complete |
| 9. One hidden lifecycle and public specification | `ApplicationLifecycle`, `fret::application::Spec`, heterogeneous initial Windows, startup Resources/Extensions, the bounded Extension controller, and `fret::testing::TestApp` share one owner. Tests cover zero-or-all startup, value-preserving rejection, pending close, exact retirement, `RecoveryRequired`, consuming final exit, and raw-authority compile exclusions. | Complete |
| 10. Minimal editor mechanism and U14a handoff | The public TestApp flow combines event-created Entities, typed outcomes, fixed/keyed/conditional composition, exact Resources, ExtensionPoint observation, commands, focus, stable `test_id`, and deterministic republication. U14a's three-column structural shell and Dialog vertical slice consume the same path without raw element kinds, erased children, `fret-ui-kit`, or owner-crate imports. | Complete |

## Current observed gates

- `python3 tools/test_vnext_authoring.py`: 4/4 tests passed.
- `python3 tools/test_vnext_facade_authoring.py`: passed.
- `cargo nextest run -j1 -p fret-runtime --no-fail-fast`: 1,048/1,048 passed.
- `cargo nextest run -j1 -p fret-ui --no-fail-fast`: 1,586/1,586 passed.
- `cargo nextest run -j1 -p fret --no-default-features --no-fail-fast`: 86/86 passed.
- `cargo fmt --all -- --check`: passed.
- `cargo clippy -j1 -p fret-runtime -p fret-ui -p fret --all-targets -- -D warnings`: passed.
- Layering, topology, workstream-state, ADR ownership, skill validation, retained-debt, and legacy-surface monotonicity gates passed.

## Explicit non-blockers and downstream ownership

- Per-scope Resource migration remains a product-triggered follow-on only if a concrete scoped
  product requires it. U8a does not require speculative parity with App Resource migration.
- Additional scoped context must be justified by a concrete product and added as a narrow
  capability; it is not an open-ended U8a requirement.
- U9c owns placement-owned virtual windowing and retained scan/ready-queue debt.
- U10a owns recovery coordination and restart/reload selection.
- U12, U13, and U19 own renderer acknowledgement and real native/web host integration.
- U15a owns final facade/defaults/diagnostics/TestApp-corpus freeze and legacy facade removal;
  U15b/U15c own public native/web composition.
- U24a/U24b own packaged cold-author, independent consumer, and final release-graph evidence.

These later units remain real release blockers, but they do not reopen U8a or U14a.
