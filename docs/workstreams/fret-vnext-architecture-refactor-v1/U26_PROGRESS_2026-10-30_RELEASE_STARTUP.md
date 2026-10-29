# U26 release startup correction — 2026-10-30

Status: Corrected; focused default/release validation, strict Clippy and independent source review pass.
No U26 allocation baseline or release performance campaign is declared here.

The standalone DHAT/Fret capability experiment failed during public startup before any measured
update. Removing the profiler did not change that rejection. Replaying the unchanged, independently
accepted S1 consumer with `nextest --release` then reproduced the same startup rejection. The
original S1 receipt still describes its actual default test configuration; it is not retrospectively
reclassified as a release proof.

A temporary owner-error print identified `InitialWindowRootNotConsumed`. The print was removed
exactly before validation and is not part of the change. `InitialWindowRootLowering::designate`
performed its `Option::replace` inside `debug_assert!`. Compiling out debug assertions also removed
the designation side effect, so the initial root could not consume its exact render attempt.

The correction evaluates `replace` unconditionally and checks its previous value in the existing
debug assertion. Root/entity matching, missing and duplicate consumption errors, full static-batch
authentication, publication ordering and failure custody remain unchanged. There is no fallback,
new API, compatibility path or weaker admission rule.

Existing root-lowering and static-initial-publication tests cover the contract with release
assertions disabled as well as the ordinary test profile. The same frozen S1 consumer supplies a
discriminating public release replay. Its manifest, lockfile, library and test sources match the
accepted S1 trial archive byte for byte. This maintainer replay is a separate configuration result,
not a new cold-author evaluation.

Validation is retained in the [raw correction evidence](evidence/u26-release-startup-2026-10-30/README.md):

- Default-profile focused root/static-batch owner tests: 12 passed.
- Release root rejection/static-batch tests: 9 passed; direct preissued-root and nested-root success
  tests: 2 passed in a separate invocation using the same release test binary.
- Unchanged public S1 consumer under release: 1 passed, observing 0→1→2, exact close and final exit.
- Strict default-profile `fret-ui` library Clippy, crate formatting, ADR graph and workstream checks:
  passed. Release compilation still reports six pre-existing unused-variable warnings in unrelated
  resizable-panel and bound-text widgets; no strict release lint result is claimed.
- Focused correctness and independent Codex adversarial source review: no findings. The independent
  reviewer did not run Cargo; parent-collected execution evidence is identified separately.

The original profiler/no-profiler/release failures, temporary diagnostic and final clean-source
results remain separate evidence. The temporary diagnostic file matches its saved pre-edit snapshot
exactly after removal. No owner error print ships with this correction.

This finding blocks treating the previous development GPU integrations or source-author tests as
release-campaign admission. Complete U26 workload/byte/live-set/font tuple, S2/S3 and packaged U24a
evidence still remain open after the startup correction.
