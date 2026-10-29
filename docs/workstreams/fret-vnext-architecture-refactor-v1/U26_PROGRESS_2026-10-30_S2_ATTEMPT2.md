# U26 S2 source-author attempt two — 2026-10-30

Status: **Failed; preserved as an immutable trial.** The public consumer compiled and its one
nextest behavior regression replayed successfully, but an independent evaluator found that the
required surviving-panel state proof was not actually exercised. The author report and evaluator
both keep this result separate from any future S2 attempt.

This fresh trial used source commit `3723861b35769b8f3fd22b37e43cedb628bf2433` after the explicit
public Keymap supply landed. The consumer used only the public `fret` path dependency with default
features disabled. Its real Tab/Shift+Tab bindings routed through the App `KEYMAP`; focus entry,
Dialog Escape, ordinary close and focus restoration were independently replayed. No maintainer
assistance, external model or internal owner import was found.

The evaluator's blocking behavior finding is precise: the test incremented panel 1 and then closed
panel 1. Panel 2 survived but was never changed to a non-zero count, so the later `panel-2-count-0`
assertion cannot distinguish identity/state preservation from reconstructing a new panel with its
default state. The test also only sampled one modal outside coordinate; it does not prove complete
backdrop-only geometry or keyboard containment.

The protocol record has additional limits: the author did not have a trusted monotonic start
sample, and the canonical command log ended with 45 entries while the raw/snapshot materialization
contained 43. UTC wall time remained within the 90-minute bound, and the exact replay passed, but
these gaps prevent accepting the trial. The independent evaluator wrote the final `FAIL` decision
without repairing the author artifacts.

See the [raw trial and evaluator evidence](evidence/u26-source-author-s2-2026-10-30-attempt2/README.md).
The next S2 attempt must receive a new trial identity and retain this failure unchanged.
