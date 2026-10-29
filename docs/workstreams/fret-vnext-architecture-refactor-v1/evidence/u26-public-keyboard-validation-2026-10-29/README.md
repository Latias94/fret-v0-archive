# U26 public keyboard validation evidence

Implementation source: `ef64c3d844`.

Result: **73 no-default-features fret library tests passed**, strict all-target Clippy and
`cargo fmt -p fret --check` passed. A separate public-only maintainer consumer passed one
locked/offline test for type naming, key admission, stale rejection after close, and final exit.

`raw-validation.zip` preserves 48 independently hashed entries. It includes the original missing
method compiler failure, unbound-Tab failure, incorrect test import, successful configured key
and Escape proofs, 72-test initial run, 73-test recovery follow-up, review/validator/resolution,
public consumer sources/lock/commands/results, committed source and bounded metadata intake.
`manifest.json` states which source each proof covers; original failures and review results are
not rewritten. The consumer uses the existing facade fixture's package identity and copied lock.

The six-lens Codex review and independent validator confirmed one P2 regression-coverage gap,
not a production recovery misclassification. The existing panic proof now covers keyboard
activation and the overlay fixture covers Escape panic, recovery results, no callback re-entry
and failure-preserving exit. The original finding remains beside its successful follow-up.
No external provider or new event-counting test seam was used.

This is not a cold-author S1/S2 result, package-isolation proof, GPU receipt or performance result.
The original failed S1 and S2 preflight remain unchanged. Full public composition, fresh author
evaluation, actual-GPU scenarios and the U26/U29 cost gates remain open. See the
[progress report](../../U26_PROGRESS_2026-10-29_PUBLIC_KEYBOARD.md) for the API boundary and limits.
