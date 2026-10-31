# U15a: direct context and conversion owners in gallery pages

Date: 2026-10-31. Source intake: `309c7d8faa`; integration base: `06ccb0d935`.
Status: bounded page-owner preparation validated, including the two existing InputOTP policy
corrections and optional-profile compile repairs. Default behavior, final policy/AI source checks,
both strict profiles and repository gates pass in their stated scopes. This is not complete
facade isolation.

## Exact owner substitution

All 124 top-level gallery page modules and `ui/nav.rs` import the existing
`fret_ui::ElementContext` directly. Thirty-one of those files also replace the marker-only
`UiChild` bound with its existing `fret_ui_kit::IntoUiElement` supertrait. The facade context is
an exact alias; its empty child marker has a blanket implementation for every IntoUiElement.
No context authority, lifetime, concrete result, capture list, widget option, selector, text,
layout, route, action or component policy changes. The gallery already depends on both owners;
no manifest, feature or lockfile change is needed.

Every complete production file equals the saved original after precisely the two identifier
substitutions and direct import replacements. The final production files equal rustfmt of
those exact outputs. This is stronger source custody than selected-line comparison, but it
does not replace compiling the actual modules and running their affected tests. Existing star
imports, nested Material 3 pages, snippets, helper implementations and hosts remain frozen
inputs outside this write set. The internal pages do not become supported vNext authoring.

## Policy custody

The existing policy file retires one case consisting entirely of old context/child-marker
signature/import spelling. The alias migration narrowly updates nine other cases (three
renamings), while 366 complete cases remain byte-identical before the two existing InputOTP
policy corrections below. Existing helper implementations, content, DocSection,
layout, text, ordering, selector and raw-runtime boundary assertions remain. No reverse owner
import-spelling requirement or source parser is introduced.

Independent source review finds one P2 in the worker patch: the unchanged AI-page scan still
requires the old facade import and context signature for 59 migrated pages. The parent changes
that scan to call the same existing `assert_no_raw_app_surface` as the migrated non-AI/page
router scans, retaining its traversal and filter. Its adjacent typed-DocSection case remains
byte-identical. The worker's earlier 367-identical-case count is retained as source history;
the count immediately after that correction is 366. Final policy execution checks the further
constructor corrections below, and independent follow-up review closes the P2 without a new
must-fix finding in its three-file scope.

The complete default run exposes two pre-existing constructor spellings in otherwise unchanged
InputOTP required/invalid source policies. Both snippets already pass their model's `.id()`;
the policies still require `InputOTP::new(model)`. The parent corrects only those two constructor
markers to the existing `InputOTP::new(model.id())`, retaining required/control association,
invalid slot, caller-owned error text and page-copy checks. No snippet implementation changes.
The original policy baseline and final policy replay are recorded separately; the final custody
count is 364 byte-identical cases, eleven narrow adjustments and one pure-alias case withdrawn.

The original alias-only output preserves all 855 tracked Rust snippet files, 88 other test/support
files and seven nested Material 3 pages. Optional-profile validation then identifies the two
existing snippet compile errors below; final source custody retains 853 snippets exactly and
identifies those two minimal repairs separately. All 88 other test/support files and nested
Material 3 pages remain byte-identical. Their existing source checks retain original aliases and
expectations; no behavior, action route or source policy is silently withdrawn.

## Existing optional-profile compile failures

The existing `gallery-dev` all-target strict check exposes three E0599 errors in two unchanged
AI snippets. The real clean `06ccb0d935` library check under that same feature selection reproduces
all three. In chat, two `ActionCx::update_model` calls already return `Option`; the redundant
`.ok()` is removed while their saturating ID updates and `unwrap_or(0)` fallback remain. In the
workflow node graph, `ModelStore::read` returns `Result<Option<Rect>>`; `.ok()` is added before
`.flatten()` to retain the intended missing-value path and the same conditional bounds update.
No new model API, callback, invalidation, helper or feature is added.

The corrected all-target development profile passes strict Clippy and compiles all changed
top-level gated pages. This is compilation/lint evidence, not a claim that every development
page's interaction ran. Final default policy/affected AI source checks are recorded separately.

## Validation receipt and boundaries

The first complete default run executes 858 cases: 856 pass, two InputOTP source policies fail,
and three existing manual cases are skipped. All runtime cases pass, including the unchanged
notes scrolling regression in 131.577 seconds; it is retained and reported slow. The original
source-policy baseline, corrected complete policy suite, existing optional development-page
profile, strict lint, formatting and repository gates are recorded separately. The clean original
376-case policy binary reproduces both InputOTP failures; the corrected complete policy replay
passes 375 with no skips. After the two optional snippet repairs, the complete policy suite and
all 34 affected existing AI text cases pass again (409 total, zero skips). The initial full run's
483 non-policy cases remain passing evidence on unchanged default runtime code. No final single
858-pass rerun is claimed: only source-policy expectations and optional-only snippet compile sites
change after that run, and their affected scopes are checked separately.
The optional profile is needed because some changed top-level AI/chart/extras pages are not
compiled by defaults. The worker and reviewers run source checks only; the parent owns executable
validation. The first strict-profile failure, exact original-control result and corrected-profile
pass remain separate from alias-substitution source proof.

Strict all-target Clippy passes for both `gallery-dev` and defaults. Package formatting, layering,
topology, ADR, workstream and skill gates pass. All 137 scoped final behavior/build inputs remain
unchanged across final acceptance. The final no-must-fix source follow-up checks the exact AI scan,
both constructor-marker corrections and three optional compile edits without reinterpreting the
first source review as a passing build.

Rust 1.92 uses the existing target, one build job, `--locked --offline` and two test threads.
Original/full changed sources, exact substitutions, narrow policy disposition, review and
parent corrections, both real original controls, raw argv/streams and final source custody remain
in `evidence/u15a-gallery-page-owners-2026-10-31/raw-validation.zip`. Its adjacent README records the
digest and entry count. Only older generated incremental caches are reclaimed for capacity;
sources, test binaries and previous evidence remain.
No new visual, OS/native, GPU, performance, package or complete workspace result is inferred.
Full facade/defaults/diagnostics, remaining helper/consumer evacuation, public native/web
adapters, U24a and U26-U29 remain open.
