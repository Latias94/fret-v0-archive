---
type: "Session Handoff"
title: "U26 keyboard completion and public composition next"
description: "Session Handoff for U26 keyboard completion and public composition next."
timestamp: 2026-10-29T15:11:51Z
record_id: "01988cbc8ca44a9eb928700d9d2dc75b"
producer_id: "codex-vnext-integration"
run_id: "u26-keyboard-2026-10-29"
---

# Summary

The active vNext goal continues toward an evidence-supported U29 decision. U26 remains open.
This is normal continuation of the recovered receiving session; do not repeat old session import.
Current feature branch remains `refactor/fret-vnext-architecture`; no push or PR is authorized.

# Verified State

- `4d275aa8ab`: consume a presented input stamp once; host/probe 88 passed and strict lint.
- `74d04f290f`: schema 3 phase/request ledger and unchanged-present/pointer-only scenarios;
  final host/probe 91 passed and strict lint. Archive/memory in `3c5fd5961f`.
- `ef64c3d844`: public `TestApp::press_key`; exact lifecycle admission, non-repeating down/up,
  layout before key-down, existing result type and keymap/overlay policy. Initial 72 library
  tests, then 73 after review recovery proofs, strict all-target Clippy and fmt check passed.
- Public-only maintainer smoke passed one locked/offline test; this is not cold-author evidence.
  Keyboard raw evidence retains 48 hashed entries and all original review/failure records.
- Six Codex review lenses and independent validation completed; one P2 recovery-proof gap was
  resolved without production policy changes. All review agents are closed.

# Open Threads

The display remained locked on the last read; do not repeat identical failing drawable attempts
until that condition changes. No new GPU result was generated. Full allocator/copy/live-set
observations, source/font/profile admission tuple, all remaining scenarios and frozen pairs remain
open. Neither instrumented CPU proofs nor facade implementation alone permits U29 Narrow.

S1's public recipe/listener composition failed on its original source; keep that archive intact.
The original S2 preflight lacked keyboard ingress. The new key-press API removes that specific
absence, but complete public neutral/default composition and a fresh S2 author/evaluator still
remain unproven. Do not label the maintainer smoke as S1 or S2 passage.

# Next Action

Characterize the public minimal composition path through a real standalone consumer before
patching. `fret::authoring` currently exports typed support types but no neutral primitive builders;
the target neutral primitives exist in `fret-ui-primitives`. Any facade supply must re-export
target owners directly without a compatibility layer or second prelude, and must not freeze U15a.

Also characterize initial state observation: `TestPort` currently caches published test IDs on
republication, while TestApp startup does not capture that initial snapshot and first `frame()` can
be Idle. This is a source observation to prove, not yet a confirmed S1 runtime defect. Do not
expand raw runtime authority or add a second application to expose it. Keep all original tests and
consumer outcomes. The next change needs a discriminating initial-publication proof first.

Cargo metadata identified exactly four direct workspace dependants of the old facade: cookbook,
examples, examples-imui and ui-gallery. The archived intake is declaration data only, not a
journey-backed disposition decision. Do not mechanically port the broad component catalog or
delete those apps before extracting required behavior oracles and classifying their journeys.

# Citations

- [Public keyboard evidence](../../../../workstreams/fret-vnext-architecture-refactor-v1/evidence/u26-public-keyboard-validation-2026-10-29/README.md)
- [Input accounting evidence](../../../../workstreams/fret-vnext-architecture-refactor-v1/evidence/u26-input-accounting-validation-2026-10-29/README.md)
- [Active workstream](../../../../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json)
- [Plan](../../../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
