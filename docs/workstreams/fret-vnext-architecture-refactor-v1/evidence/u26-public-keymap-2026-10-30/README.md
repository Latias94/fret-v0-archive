# U26 public Keymap validation

Baseline: `3947a5aa25`, plus the saved public Keymap source diff. `raw-validation.zip` contains
the final facade and consumer sources, exact validation commands/results, source diagnosis and
independent Codex source review. `manifest.json` records every member's SHA-256 and archive digest.

| Validation | Result |
| --- | --- |
| Facade-only consumer library nextest | 3 passed, including real forward/reverse focus and activation |
| Public command-module `no_run` rustdoc | 1 compiled; no ignored example |
| Strict facade all-target Clippy without default features | Passed |
| Strict consumer library/test-target Clippy | Passed after unchanged item-order repair |
| Existing facade authoring contract gate | Passed |
| Workspace `cargo fmt` and edited consumer-source `rustfmt` | Passed |

The first strict consumer test lint failed because two existing public fixture definitions
followed its existing test module. Its failure log remains alongside the final result; moving
those definitions unchanged before the module corrects the order without suppressing the lint.
The broader standalone-manifest `cargo fmt --check` also reports existing formatting differences
in four untouched compile-fail case files. That failed check is retained; those files were not
rewritten, and the edited consumer library passes its direct formatting check.
The independent reviewer inspected source only; parent-collected compiler/runtime results are
separate. These checks do not constitute a new S2 author/evaluator trial, package-isolated evidence,
native/GPU proof or a release performance campaign.
