# U26 initial observation validation

Implementation source: `2c51aa158c`.

Result: **1,595 diagnostics-enabled UI library tests**, **6 non-diagnostics static-startup tests**,
**73 no-default-features fret library tests**, and **2 public-only composition tests** passed.
The final affected-chain and diagnostics UI strict Clippy, full facade compiler/runtime gate,
formatting and repository consistency checks passed. The first uninvalidated frame remains Idle;
initial IDs no longer require a synthetic event or a second render.

The six-lens Codex review and independent validator confirmed one P2 test-discrimination gap.
Distinct initial Window prefixes now detect swapped/reused observations. A bounded accepted-path
unwind test also exercises both UI and lifecycle outcome guards, preserving all roots/targets
under recovery. A separate finite follow-up review found no defect in those test changes.
Original review findings, resolutions and final command records remain separate.

`raw-validation.zip` contains 75 hashed entries, including the original public/owner red tests,
the incorrectly added store-loss assertion, disk-full diagnostics build, divergent-closure type
inference failure, successful retries, final sources, review and follow-up evidence. The manifest
states available timing/provenance limits. Only reproducible UI Cargo artifacts were cleaned;
no source or previous failure evidence was removed. Complete report/cost artifacts were collected
before closing its handle; no terminal in-band report response is claimed.

These are maintainer-authored source proofs, not a cold-author S1/S2 pass, package-isolation
evidence, new GPU receipt or performance campaign. Fresh authors/evaluators start from a new
committed source baseline with the original budgets; the first failed S1 remains immutable.
See the [progress report](../../U26_PROGRESS_2026-10-30_INITIAL_OBSERVATION.md) for the owner boundary
and remaining U26/U24a/U29 work.
