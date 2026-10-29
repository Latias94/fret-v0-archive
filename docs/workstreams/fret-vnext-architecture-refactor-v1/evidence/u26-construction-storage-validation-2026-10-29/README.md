# U26 construction/storage affected-chain validation

Implementation: `d96ff87e6a`. `manifest.json` records compiler/lock identities, test commands, proof
names, source relations and all member digests. `raw-validation.zip` preserves raw test/lint logs,
the original formal review and validator result, caller-owned resolution and bounded follow-up.

The UI library passed 1,585 diagnostics-off and 1,594 diagnostics-on tests; host/probe passed 86.
Those full runs precede three equivalent final-use Option borrow moves and the test-only review
fix. Six proofs passed after the borrow moves. The final seven proofs passed in each diagnostics
mode after the complete-placement fix, and final strict Clippy passed over UI/host/probe all
targets. Final Rust sources were checked byte-for-byte against the implementation commit at
archive time; earlier full runs are not retrospectively relabeled as identical final-source runs.

Expected red failures, the helper-visibility compile failure, interrupted build with no result and
initial strict Clippy failures remain present. The two red proofs are separate: the fail-fast
nextest run did not execute the nested proof, which was then run from the existing red binary.
Their development source state was not frozen and they are not performance evidence.

Formal review `u26-construction-storage-7u16w6og` has seven Codex reviewer results and one independent
validator. Its original complete report retains one confirmed P2 coverage gap. The existing
complete-placement lifecycle test was extended; a separate bounded follow-up confirms that fix
and the three borrow moves with no new finding. No actionable finding remains. Original artifacts
are preserved, all handles are closed and no external-provider job ran.

This is not a full-workspace, differential GPU pixel, release baseline, allocation-byte or complete
live-set result. Successful new-source actual-GPU export and observer overhead remain unverified.
The [slice report](../../U26_PROGRESS_2026-10-29_CONSTRUCTION_STORAGE.md) defines the measured domain;
[U26 admission](../U26_MEASUREMENT_PROTOCOL_V1.md) and U29 remain open.
