# Fret vNext Architecture Refactor v1 - Starting Assumptions

Status: Active assumptions-first record

Last updated: 2026-07-12

## A1 - Lane status

- **Assumption:** vNext architecture replacement is the active repository priority even though the
  previously published roadmap prioritized external validation of the current generation.
- **Evidence:** explicit user authorization on 2026-07-12; the Goal Capsule and supersession table
  in `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`.
- **Confidence:** Confident.
- **Consequence if wrong:** the lane would violate the prior breadth freeze and should stop before
  changing hard contracts.

## A2 - Lane identity

- **Assumption:** this work belongs in a new lane; closed architecture-surface and IMUI fearless
  lanes remain historical evidence and must not be reopened or rewritten.
- **Evidence:**
  `docs/workstreams/architecture-surface-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-05-17.md` and
  `docs/workstreams/imui-stack-fearless-refactor-v2/CLOSEOUT_AUDIT_2026-03-31.md` all explicitly
  close their scopes.
- **Confidence:** Confident.
- **Consequence if wrong:** new contracts could be hidden inside historical trackers and their
  earlier closeout evidence would become ambiguous.

## A3 - Contract authority

- **Assumption:** the vNext plan governs execution sequencing, while accepted ADRs 0334-0338 will
  govern hard contracts after U1; progress is recorded here rather than in the plan.
- **Evidence:** the plan's Goal Capsule, U1, Verification Contract, and Documentation and
  Operational Notes; repository ADR workflow in `AGENTS.md`.
- **Confidence:** Confident.
- **Consequence if wrong:** task state and architecture authority could collapse into one mutable
  document, making contract review and implementation evidence unreliable.

## A4 - Current versus target truth

- **Assumption:** U1 may freeze a target architecture before it exists, but every current-facing
  document must clearly distinguish the accepted target from the still-current implementation;
  plans and ADR text are not implementation evidence.
- **Evidence:** U1 requires alignment `Not implemented`, and the plan's Verification Contract
  requires current code evidence in `IMPLEMENTATION_ALIGNMENT.md`.
- **Confidence:** Confident.
- **Consequence if wrong:** users could be taught APIs or crate names that do not compile during the
  migration.

## A5 - Compatibility and mechanism preservation

- **Assumption:** source compatibility with the 0.1 authoring generation is intentionally out of
  scope, while observable layout, focus, input, text, paint, semantics, docking, renderer, and
  performance behavior remains protected unless a separate contract explicitly changes it.
- **Evidence:** R25, R27, KTD12, KTD13, and the plan's Scope Boundaries.
- **Confidence:** Confident.
- **Consequence if wrong:** the refactor would either accumulate a permanent dual architecture or
  discard the mechanisms that give Fret its value.

## A6 - External validation handoff

- **Assumption:** packaged cold-consumer preflight remains inside this lane, but formal external
  V1-to-V2 upgrade and final product-positioning evidence move after the coherent vNext V1 release.
- **Evidence:** R31-R32, U24a, U24b, U17, the plan supersession table, and the final Definition of
  Done handoff clause.
  handoff clause.
- **Confidence:** Confident.
- **Consequence if wrong:** the external workbench could validate the generation this lane deletes,
  or vNext could be cut over without package-boundary evidence.
