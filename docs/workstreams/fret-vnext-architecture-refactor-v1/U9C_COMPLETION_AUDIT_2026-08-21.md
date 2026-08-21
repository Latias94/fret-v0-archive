# U9c Completion Audit — 2026-08-21

Status: Complete

Authoritative unit:
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md` (`U9c`)

Implementation baseline: `babd4dd596faa70b7d483a08bb340fdadb51fcdd`

## Decision

U9c is complete. All seven acceptance scenarios have production-path implementation evidence and
focused behavior coverage. Ordinary placement rendering is the sole vNext row-construction
authority; the committed product contains only code-free VirtualList coordinates, geometry,
membership, and bounded detached custody; exact indexes replace retained-tree membership scans;
and the Window source ready queue avoids all-source polling.

The completion boundary is intentionally narrower than U9b. Resource-bearing rows remain
active-only until an exact `UiServices` release/transfer receipt exists, so they never enter
service-free detached custody. Unsupported preserved-shell shapes select the full-root publication
path before placement author code. The migration-only retained callback and mini-reconcile code is
still physically present as a runtime-visible old-generation blocker; the plan assigns its
consumer-zero deletion to U9b. None of those boundaries reintroduces a second vNext row builder,
unbounded scan, ownerless keep-alive root, or polling fallback.

## Scenario closure

| Scenario | Current implementation and proof | Result |
| --- | --- | --- |
| 1. Preflight and failure atomicity | `ElementLoweringCx::lower_virtual_list` validates complete keys, extents, pins, and seed identity before row code. Duplicate or invalid specifications execute zero row builders. Row panic, seeded candidate panic, and reattachment panic keep the exact previous head, VirtualWindow snapshot, detached archive, and retry authority current. | Complete |
| 2. Independent placement occurrences | `VirtualListBinding` and `VirtualWindowProduct` bind one Entity occurrence to an exact publication and placement. Two placements of the same Entity retain independent ranges and products; retiring one placement clears only its product while the Entity and sibling placement remain live. | Complete |
| 3. Exact active/detached/keep-alive teardown | `PreparedVirtualRowHandoff`, `DetachedVirtualRowArchive`, and the product-owned membership index transfer only prevalidated sealed rows after the head swap. Budget eviction and host removal destroy every detached row exactly once; candidate panic preserves current custody. Resource-bearing rows are explicitly active-only and therefore cannot become service-free detached roots. The V1 product has no time-based expiry field or worker, so only the exact budget/host-removal paths can retire detached custody; any later temporal policy must reuse that release path. | Complete |
| 4. No retained vNext row factory or mini-reconcile | `ViewCx::virtual_list` borrows the row closure only during normal placement rendering. `VirtualWindowProduct` is code-free. The warmed product regression records zero retained reconciliation calls, proves the legacy retained callback type was never registered, and proves no retained VirtualList host state was created for the exact list element. | Complete |
| 5. Warm 10k keyed mutation without scans | The product and render seed carry the complete exact key array and measured extent snapshot. Exact key-to-index reconstruction preserves the surviving range, anchor measurements, and pins across insert/remove/reorder. Warm 10k regressions perform bounded row work, exact product/index hits, zero retained-subtree scans, and zero parent repair. | Complete |
| 6. Cache-hit membership replay without subtree traversal | Ordinary `ViewCache` and typed layout-query replay require complete build-time element membership and re-resolve it through the seeded live index before applying any cached prefix. Missing or stale membership rebuilds without a fallback scan. Observation, layout-query, environment, handler/action, retention, nested-cache, scroll, and VirtualList cache-hit paths use the explicit membership. | Complete |
| 7. Ready-source queue instead of all-source polling | `WindowSourceReadyIndex` owns empty-to-ready enqueue and Window-local draining. An idle drain visits zero records, concurrent transitions enqueue one current source, repeated payloads visit that source once, and delivery is sorted by current placement rank then source key. | Complete |

## Current observed gates

- The exact `U9c completion audit` command recorded in `EVIDENCE_AND_GATES.md`: 14/14 passed;
  2,697 skipped.
- `cargo nextest run -j 1 -p fret-runtime -p fret-ui -p fret --no-fail-fast`: 2,835/2,835 passed at the nested selective-publication checkpoint.
- `cargo nextest run -j 1 -p fret-ui --no-default-features --no-fail-fast`: 1,651/1,651 passed.
- `cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --no-fail-fast`: 1,660/1,660 passed.
- `CARGO_INCREMENTAL=0 cargo clippy -j 1 -p fret-runtime -p fret-ui --all-targets -- -D warnings`:
  passed.
- `CARGO_INCREMENTAL=0 cargo clippy -j 1 -p fret-ui --all-targets --no-default-features --features diagnostics -- -D warnings`:
  passed.
- `cargo fmt --all -- --check` and `git diff --check`: passed.
- Authoring, facade-only downstream, layering, topology, workstream-state, ADR ownership, skill,
  retained-debt, default-teaching, legacy-delta, and legacy-surface monotonicity gates passed.

The completion-filter rerun initially encountered a local incremental-link artifact containing
incompatible Rust object code. Rebuilding the same filter with incremental compilation disabled
completed successfully; no source or test failure occurred.

## Explicit non-blockers and downstream ownership

- Resource-bearing and other unsupported detached row shapes remain active-only. Adding exact
  release/transfer receipts is an optional optimization, not permission to retain them without
  service custody.
- Overlay-bearing, multi-hole, unsupported-kind, and tree/frame-drift shells use the verified
  full-root fallback before placement author code. U9c requires sole normal placement row
  construction and atomic publication, not universal partial-shell reuse.
- U9b owns physical deletion of the migration-only retained callback, pending mini-reconcile,
  generic state maps, ownerless legacy keep-alive roots, and the temporary debt checker after
  consumer zero.
- U10a owns recovery coordination; U10b owns conditional all-Window reconstruction; U14b owns the
  complete ordinary interaction-transfer policy; U12/U13/U19 own renderer and native/web host
  integration.

These later units remain real release blockers, but they do not reopen U9c.
