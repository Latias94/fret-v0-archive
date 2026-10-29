---
type: "Verification Evidence"
title: "U26 UI-owner costs and actual upload observations"
description: "Committed opt-in frame costs, protected failure proofs, renderer correctness fix, and open U26 campaign gates."
timestamp: 2026-10-29T09:30:39Z
record_id: "31da2cabaea6412285f8ffaa0be54b70"
producer_id: "codex-vnext-integration"
run_id: "session-01a18668-f851-7510-bedc-97e9a022bd50"
source_session: "01a18668-f851-7510-bedc-97e9a022bd50"
related_plan: "docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md"
git_branch: "refactor/fret-vnext-architecture"
git_commit: "1f9b4f1e05"
---

# Verification

Commit `1f9b4f1e05` implements the next U26 instrumentation slice: opt-in lifecycle UI costs tied
to the exact native frame, full-root publication subsets, schema-2 renderer work, and eight named
geometry upload streams. Scalar measurements live outside retained products and do not enable
debug tree recording or weaken inventory/admission checks.

# Result

- Host/probe: 86 nextest tests passed.
- UI: full library runs passed 1,575 diagnostics-off and 1,585 diagnostics-on tests before the last
  proof additions; targeted helper/failure regressions then passed without diagnostics, and the
  final original-plus-enabled first-fault/retirement suites passed six tests off and seven on.
- Renderer: final 258 library plus seven composite/path conformance tests passed (265 total).
- Strict Clippy over the four affected packages/all targets, format, layering, topology, retained
  debt, workstream/ADR graph, and 19 skill contracts passed.
- Post-commit Apple M4/Metal diagnostics and timing-only journeys each completed 14 frames, ten
  child updates, exact new-size frames and acknowledged close. Diagnostic UI samples match frame
  sequence; timing-only observations are absent. Root/child authoring counts agree at 12/11.

# Evidence

The upload regression exposed an existing empty-composite target initialization defect. Its CPU
regression failed before the fix. The first fix then introduced an extra clear pass for nested
composite pushes. Seven Codex review lenses and an independent validator retained that P2 under
run `u26-owner-costs-z6w03cvm`. The nested regression failed at its empty iteration with five rather
than four passes; nonempty red execution was not claimed. The final implementation merges the
parent clear into its first composite write; both iterations pass. A separate independent fix
review found no issue and confirmed preservation of the original safety assertions.

The original review report stays unchanged; follow-up resolution evidence records the applied fix
and enabled first-fault/retirement variants. All review handles were collected/closed after their
artifacts landed. No external-provider job was started. No push, PR, or dependency upgrade occurred.
The schema-2 archive preserves two source-pinned receipts and four explicitly unfrozen development
receipts. The preceding schema-1 archive and its failure receipts are unchanged.

# Follow-up

U26 remains open: complete visits, allocation/copy/reference bytes, resource live-set accounting,
all applicable real-host workloads, physical-element scales, admitted release timing pairs, and
cold-author trials are still required. The source-author protocol fixes tasks and evaluator rules
before the first trial. Its automated source-level proxy cannot establish human onboarding time
or U24a package isolation. Independent preflight found no public keyboard/general-event ingress in
baseline `TestApp`, so S2's required Escape assertion cannot yet be executed through public APIs.
Its requirement remains; no S2 complete trial or measured budget overrun is claimed. S1 may proceed.
U27/U28/U18a/U24a and U29 remain unimplemented or incomplete as recorded
in the external workstream; the overall goal stays active.

The receiving session `01a18668-f851-7510-bedc-97e9a022bd50` remains authoritative after compaction;
do not re-run recovery of historical source session `01a185f4-db4a-7972-b305-6a79531281be`.

# Citations

- [Slice report](../../../../workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-10-29_OWNER_COSTS.md)
- [Source-pinned receipts](../../../../workstreams/fret-vnext-architecture-refactor-v1/evidence/u26-owner-costs-2026-10-29/README.md)
- [Source-author protocol](../../../../workstreams/fret-vnext-architecture-refactor-v1/evidence/U26_SOURCE_AUTHOR_PROTOCOL_V1.md)
- [Measurement protocol](../../../../workstreams/fret-vnext-architecture-refactor-v1/evidence/U26_MEASUREMENT_PROTOCOL_V1.md)
- [Active execution](../../../../workstreams/fret-vnext-architecture-refactor-v1/TODO.md)
