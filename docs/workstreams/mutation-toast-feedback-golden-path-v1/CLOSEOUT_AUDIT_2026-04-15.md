# Mutation Toast Feedback Golden Path v1 - Closeout Audit

Status: closed
Closed: 2026-04-15
Last updated: 2026-07-30

## Decision

This historical lane productized an already-frozen submit-owner contract as one copyable cookbook
and diagnostics path. It did not change runtime ownership.

The durable split is:

- `fret-mutation` owns authoritative submit, retry, and terminal lifecycle state;
- app-owned locals or models own durable projection after completion;
- Sonner owns transient success and error feedback only;
- `apps/fret-cookbook` owns the teaching example and its source-policy regression;
- diagnostics owns the deterministic visual proof.

The example demonstrates `cx.data().mutation_async(...)`, `handle.submit(...)`,
`handle.retry_last(...)`, and `cx.data().update_after_mutation_completion(...)`. It deliberately
avoids `toast_promise_async*`, raw executor construction, and raw inbox construction.

## Durable Evidence

- Contract: `docs/adr/0326-query-vs-mutation-read-vs-submit-default-app-lane-v1.md`.
- Prior owner closeout:
  `docs/workstreams/executor-backed-mutation-surface-v1/CLOSEOUT_AUDIT_2026-04-14.md`.
- Copyable implementation:
  `apps/fret-cookbook/examples/mutation_toast_feedback_basics.rs`.
- Feature wiring and source-policy test: `apps/fret-cookbook/Cargo.toml` and
  `apps/fret-cookbook/src/lib.rs`, including
  `mutation_toast_feedback_example_keeps_submit_and_feedback_projection_split`.
- Diagnostic proof:
  `tools/diag-scripts/cookbook/mutation-toast-feedback-basics/cookbook-mutation-toast-feedback-basics-smoke.json`
  and `tools/diag-scripts/suites/cookbook-mutation-toast-feedback-basics/suite.json`.

## Recorded Verification

The 2026-04-14/15 closeout recorded both feature combinations compiling, the focused cookbook
source-policy tests passing, the facade mutation-story test passing, and one successful
screenshot-capable diagnostic run. These are historical results; the code and tests above are the
current regression authority.

## Follow-On Boundary

This closeout is not vNext onboarding guidance. Do not reopen it for Sonner API redesign, query
invalidation helpers, or broad async naming work. A new consumer-proven gap should start a narrow
follow-on for mutation plus query invalidation, optimistic projection, or another explicit app
workflow.
