# Reference Audits

This directory contains a deliberately small set of dated, non-normative comparison notes. It is
not part of the default documentation path and is never a source of current implementation status,
API guidance, milestones, or release readiness.

Keep an audit here only when both conditions hold:

1. it contains upstream comparison evidence that is not already captured by an ADR, a current
   architecture plan, `repo-ref/`, or executable tests; and
2. an active ADR or architecture plan still cites that evidence.

Delete component checklists, TODO lists, generated coverage summaries, execution journals, and
dated application-layer snapshots after their durable conclusions move into an ADR, a current
plan, or an executable gate. Git and the engineering wiki retain forensic history.

## Retained comparisons

- `gpui-ergonomics-boundary-audit-2026-07.md`: historical GPUI/Fret authoring and ownership
  comparison used as input to the vNext architecture plan. Superseded Fret API names in this audit
  describe the measured baseline; they are not authoring guidance.
- `font-system-parley-zed-xilem-2026-02.md`: focused font-selection, fallback, caching, and variable
  font comparison cited by ADR 0257 and ADR 0259.

Current contracts live in `docs/adr/`. Current public guidance starts at `docs/README.md`. Active
execution state belongs to the registered vNext plan and wiki workstream, not this directory.
