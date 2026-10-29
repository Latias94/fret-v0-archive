---
type: "Session Handoff"
title: "U26 actual GPU integration and recovered execution"
description: "Verified native GPU integration, fixed evidence failure paths, and the open U26 measurement work after cross-session recovery."
timestamp: 2026-10-29T07:58:43Z
record_id: "67479cf0a2ea400aa6c96e1547ca7a73"
producer_id: "codex-vnext-integration"
run_id: "session-01a18668-f851-7510-bedc-97e9a022bd50"
source_session: "01a18668-f851-7510-bedc-97e9a022bd50"
related_plan: "docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md"
git_branch: "refactor/fret-vnext-architecture"
git_commit: "e7b7224e4f"
---

# Summary

Commit `e7b7224e4f` implements the initial internal U26 actual-wgpu native lifecycle probe, optional
host phase timings, the incomplete-shell full-root correctness fallback, and code-free retained
layout diagnostic labels. The overall goal remains active through an evidence-backed U29
Continue/Simplify/Narrow checkpoint; U26 as a whole is not complete.

Recovery imported historical session `01a185f4-db4a-7972-b305-6a79531281be`. This receiving session
and current repository supersede that historical source, including after later compaction. The
old root had 21 closed descendant edges and six open-or-resumable review edges with completed
artifacts; those artifacts are historical evidence, and their old live runtime status was unknown.
The receiving harness exposed no root-resume/list-agents operation, so it did not treat persisted
open edges as live. Fresh local review, merge, validator, and report handles in this session were
all collected and closed. No external-provider review or background peer job was started.

# Verified State

- Native host plus probe: 85 nextest tests pass. The three review-fix regressions fail before their
  fixes and pass after. Existing lifecycle tests prove timing cache clearing after disable/failure.
- UI library: 1,575 diagnostics-off and 1,584 diagnostics-on tests pass. Later fixes affect only the
  probe, host test assertions, and documentation/CI display assertions.
- Strict Clippy passes for UI, native host, and probe across all targets. Format and diff checks pass.
- Actual Apple M4/Metal diagnostics and timing-only runs each present 14 completed frames and 10
  child updates, include metrics revision 2 at 1000 × 700 pixels, and acknowledge native release.
  The final runs use the temporary macOS `caffeinate -d -u` assertion. Three prior unasserted
  first-drawable failures remain recorded separately. These development runs are not a benchmark.
- Invalid backend configuration exits nonzero and retains `InvalidWgpuBackendOverride`, including
  when wrapped by the same `caffeinate` command used in native CI.
- Display-backed injected-backend normal-close, release-timeout, and device-loss/rebind modes pass;
  these do not prove real-wgpu device recreation.
- Layering, topology, workstream state, ADR graph, retained-state debt, skill anchors, changed local
  links, and 23 focused tooling tests pass.
- Seven Codex review lenses plus an independent validator completed under run
  `u26-recovery-9velrci9`. All three confirmed findings are applied and verified: preserve bootstrap
  errors, contain polling panic, and reject close-time recovery after release. No actionable finding
  remains. Original findings and follow-up evidence stay in the session scratch artifacts.

# Open Threads

The probe still records 12 root and 11 child authoring calls for the 10-update journey. Ordinary
application-wide observations remain conservatively incomplete; local edits currently rebuild the
root. That is a measured integration count, not physical-product locality evidence.

The measurement protocol v1 is a draft. Complete owner work/byte counters, all scenario rows,
release-profile baseline pairs, frozen source/lock/toolchain/font tuple, and cold-author tasks and
evaluators remain required. U27 physical product reuse/mutation-boundary proof, U28 equivalent
batching, U18a complete native scene/resources/pixels, and U24a package-isolated consumers remain
open. No dependency upgrade, public native startup closure, real device recreation, browser claim,
or physical scanout result is established here. Native occlusion/deferred-frame handling is open.

# Next Action

Extend existing owner diagnostics to distinguish publication preparation/validation/retirement,
layout/prepaint/paint, physical copies/mounts, directory/reference work, and uploaded bytes. Keep
instrumentation default-off and prove it does not change safety admission. Complete the named
workload matrix and freeze the protocol admission tuple before optimization comparisons. Do not
re-run completed integration suites unless code changes or a concrete unresolved concern warrants it.

# Citations

- [Integration receipt](../../../../workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-10-29_GPU_PROBE.md)
- [Raw integration archive](../../../../workstreams/fret-vnext-architecture-refactor-v1/evidence/u26-integration-2026-10-29/README.md)
- [Measurement protocol draft](../../../../workstreams/fret-vnext-architecture-refactor-v1/evidence/U26_MEASUREMENT_PROTOCOL_V1.md)
- [Current execution](../../../../workstreams/fret-vnext-architecture-refactor-v1/TODO.md)
- [Plan](../../../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
