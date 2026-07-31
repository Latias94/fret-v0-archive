# Fret vNext Architecture Refactor v1 - Milestones

Status: Active

Last updated: 2026-07-31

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

Units: U7-U9, U25, U10.

U7 is complete. U8 and U9 are partial. Exit when Fret has one production authoring/lowering path,
retained products cannot retain patch-domain code, public tooling emits trustworthy patch
manifests, and the runtime coordinator proves pre-`Closing` rejection/reversible staging plus
post-`Closing` irreversible commit and supervised-restart behavior. The two generic
`WindowElementState` maps and incomplete external authoring evidence currently block exit;
provider values have moved to counted lexical frame carriers, and stateful/stateless listeners now
share current-publication handler membership. Legacy pointer callbacks and interaction state still
block retained-product closure.

## M3 - Renderers, hosts, and live adapter (pending)

Units: U12, U13, U11, U18, U19.

Exit when backend-neutral render contracts, native and web hosts, supervised restart, the optional
Subsecond adapter, and render-class closure are proven without the old host stack or hidden
fallbacks.

## M4 - Public composition, package preflight, and migration (pending)

Units: U14-U16, U21, U22, U24.

Exit when headless mechanisms, primitives, recipes, facade/startup, packaged-source external
preflight, ecosystem consumers, apps, scaffolds, and current documentation all use the sole vNext
surface. U24 is a packaging preflight, not independent workbench or release proof.

## M5 - Deletion and V1 handoff (pending)

Units: U20, U23, U17.

Exit when old hosts, aggregate crates, old APIs, compatibility features, remaining migration
surface gates, and obsolete docs are deleted; a coherent 0.2 package set is then handed to an
independent external consumer and upgrade loop.
