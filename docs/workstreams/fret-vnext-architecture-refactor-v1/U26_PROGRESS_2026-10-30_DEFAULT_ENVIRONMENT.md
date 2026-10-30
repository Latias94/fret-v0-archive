# U26 default environment blocks selective publication — 2026-10-30

Status: Characterized, not repaired. Production admission remains unchanged.

## Finding and proof

The profiled [row-scaling run](U26_PROGRESS_2026-10-30_CPU_SCALING.md) observed whole-root fallback
for every local child update and incomplete retained inventories before the four named visit
counters. A focused owner test now proves a concrete reason for the ordinary typed-View path:
the first layout records Theme and TextFontStackKey as legacy-global dependencies. Those nonempty
legacy indexes make the tree inventory incomplete before the node loop or frame-record scans.

`default_layout_globals_block_local_shell_before_any_inventory_record_scan` publishes a typed
parent/child product, first verifies a complete nonempty inventory, and performs real layout.
It then checks that the layout global-ID set is exactly Theme plus TextFontStackKey, paint's
global-ID set is empty, the result is `Incomplete(TreeField)`, and all four visit counters are
zero. Temporarily moving out both complete indexes only for a read-only inventory query restores
`Complete` and the same visits as before layout. The test restores both indexes, including after
a query unwind, before any assertion, execution or shell preparation. The intact product again
fails inventory and rejects the preserved-shell attempt with `Ok(None)`. Normal paint and shutdown
still succeed without requesting recovery.

The two observation helpers are `cfg(test)` only. No production index is cleared or marked safe.
This isolates the two indexes as sufficient for rejection in this fixture; it does not establish
independent causality for either global or claim no other product can have another blocking field.
It tests the local-shell rejection predicate, not a complete subsequent local-edit transaction.
The separate scaling trial already observes that transaction's full-root fallback.

## Verification

The first run failed before layout because the new fixture passed the final strong root handle
by value into the transient authoring input. The fixture now holds the root and publishes its
clone through explicit shutdown. That failed run and source remain archived.

The corrected targeted test passes with diagnostics disabled and enabled. The neighboring
publication-composition, retained-inventory and legacy-observation group passes 56 tests. Strict
UI lib/test Clippy with diagnostics and format checks pass. These checks use an explicit
`profile.test.package.fret-ui.opt-level=0` build setting to bound compilation cost; no timing or
performance comparison is made. The [raw validation](evidence/u26-default-environment-2026-10-30/README.md)
retains exact commands, outputs, source/lock identity and independent review.

## Next implementation boundary

Before selecting U27 storage or attributing a sparse baseline to selective publication, migrate
the required Theme/font environment values and invalidation through the final kernel/scoped
owner. Preserve exact Window/resource/provider generations, fallback/absence behavior, global
layout invalidation, stale-read rejection and retained-UI Extension departure safety. Numeric
legacy IDs alone cannot prove provider attribution, and suppressing observations would silently
lose invalidation semantics.

The replacement needs coherent environment reads for authoring, layout, measure, prepaint and
paint, including default values, cache keys, two Windows, provider replacement/removal and font
configuration changes. Re-run the same structural workload afterward to distinguish cleared
eligibility from actual physical locality; the old preserved shell still copies/remounts clean
payloads even when eligible. Full U26 admission and U27/U28/U18a/U24a/U29 remain open.
