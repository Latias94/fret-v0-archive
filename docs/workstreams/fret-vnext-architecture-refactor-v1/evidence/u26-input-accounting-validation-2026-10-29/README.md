# U26 input-accounting validation evidence

Source: `74d04f290f` (schema 3 ledger/scenarios), following the input-stamp fix in `4d275aa8ab`.
Result: **91 host/probe tests passed**, strict probe all-target Clippy passed, no actual GPU run.

`raw-validation.zip` retains the red input-stamp and missing-phase assertions, intermediate failed
fixtures, final successful runs, CLI help, both review directories and the committed probe source.
`manifest.json` hashes the bundle and each of its 57 entries. The final follow-up logs cover the
two advisory proof improvements and corrected input-source description in the committed source.
The earlier CLI help build establishes scenario options only; it is not that final source's GPU run.

The focused stamp review and six-lens ledger review have complete receipts. The ledger report
leaf wrote complete review/metadata artifacts before its still-running handle was closed; the
archive does not assert an in-band terminal return. No external provider was used. The two
advisory test gaps were resolved in existing tests; no primary review finding remained.

The receipt records phase/request identity, each admitted request's final outcome and its matching
frame, extra redraw roles, and completed-over-deadline counts with admitted denominators. It also
adds unchanged-present and pointer-only scenarios. These internal behavior proofs do not admit
the frozen cost protocol, establish performance improvement, close U26 or decide U29. The locked
display condition and all remaining campaign requirements remain explicit in the
[progress report](../../U26_PROGRESS_2026-10-29_INPUT_ACCOUNTING.md).
