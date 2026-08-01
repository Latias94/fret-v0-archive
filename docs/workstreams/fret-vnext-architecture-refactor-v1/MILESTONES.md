# Fret vNext Architecture Refactor v1 - Milestones

Status: Active

Last updated: 2026-08-01

The authoritative unit contract is the vNext plan. This file is only a compact phase view; current
work belongs in `TODO.md` and observed results belong in `EVIDENCE_AND_GATES.md`.

## M0 - Contract freeze (initial freeze 2026-07-12; expanded 2026-07-15)

Units: U1.

U1 initially froze ADRs 0334-0338 on 2026-07-12. Follow-on contract decisions added ADR 0339 on
2026-07-14 and ADRs 0340-0344 on 2026-07-15; the resulting family, supersession edges, pinned
reference evidence, and downstream authoring model now agree on one vNext target doctrine.

## M1 - Kernel ownership (complete 2026-07-14)

Units: U2-U6.

The runtime owns generational Entity and owner identity, scoped Resources, transactional
Extensions, and quiescent Task/Subscription lifecycles. Migration baselines and package roles are
enforced.

## M2 - Authoring and retained execution (active)

Units: U7-U9a, U9c, U25, U10.

U7 is complete. U8 and U9a are partial. Exit when Fret has one production authoring/lowering path,
the vNext publication path retains only code-free products or counted carriers, every remaining
legacy retained path blocks false old-epoch zero, public tooling emits trustworthy patch manifests,
and the runtime coordinator proves pre-`Closing` rejection/reversible staging plus post-`Closing`
irreversible commit and supervised-restart behavior. Provider values have moved to counted lexical
frame carriers, and stateful/stateless listeners now share current-publication handler membership.
Current publication layout, recursive measurement, pointer/keyboard/timer and accessibility
dispatch, semantics, command snapshots, ManagedSurface state, and virtual-list diagnostics now use
one borrowed exact-product phase; stale typed-state destructor panic fails closed at that boundary.
Platform
text-input ingress, paint/present ownership, remaining legacy callback generation, external
publication state, general carrier teardown, and interaction state still block U9a closure.
Production in-process patching remains disabled until U9b.

## M3 - Renderers, hosts, and mandatory recovery (pending)

Units: U12, U13, U11a, U18, U19.

Exit when backend-neutral render contracts, native and web hosts, mandatory supervised restart, and
render-class closure are proven without the old host stack or hidden fallbacks. These target paths
must be complete without waiting for Subsecond.

## M4 - Public composition, package preflight, and migration (pending)

Units: U14, U15a, U24a, U15b, U16, U21, U22.

Exit when headless mechanisms, primitives, the editor-workbench recipe surface, facade/test harness,
startup, packaged-source external preflight, cohort consumers, apps, scaffolds, and current
documentation all use the sole vNext surface. U24a is early authoring evidence, not independent
workbench or release proof.

## M5 - Deletion, optional adapter disposition, and V1 handoff (pending)

Units: U9b, U11b, U20, U23, U24b, U17.

Exit when the generic element-state generation, old hosts, aggregate crates, old APIs,
compatibility features, remaining migration surface gates, and obsolete docs are deleted. Only
after U9b may U11b record an eligible-pending-final-validation or disabled Subsecond disposition.
U24b then proves the final packaged graph before release authority exists, and the coherent
editor-workbench 0.2 cohort is handed to an independent external consumer and upgrade loop.
