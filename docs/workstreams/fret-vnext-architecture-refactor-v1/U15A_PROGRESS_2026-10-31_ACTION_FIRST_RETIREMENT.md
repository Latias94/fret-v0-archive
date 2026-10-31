# U15a: extract action-first behavior and retire one old View lesson

Date: 2026-10-31. Source intake: `82f6a2c502`; integration base: `b5c40f0d08`.
Status: one bounded lesson retired after passing extracted behavior, focused source review,
strict lint and repository gates. This is not complete facade isolation.

## Consumer disposition

The Command gallery's `action_first_view.rs` is its only implementation of the facade-owned old
`View`/`AppUi` runtime. Its useful contract is two action controls sharing one cohesive count and
last-action value, saturating updates, persistence across frames, one stable Ping identity and
explicit availability. Its native-only embedding and old local-state/runtime machinery are
obsolete teaching substrate under U15a. The wasm branch only displayed a desktop-only message.

The lesson and its Command-page section are retired together with their exact direct references.
The other Command sections, gallery pages and unrelated consumers remain. This does not move the
old View/LocalState runtime into a new owner, introduce a compatibility adapter, or remove the
facade implementation before accounting for its other consumers.

The source-only disposition identifies no existing dedicated Ping interaction regression. The
old direct assertions protect source spellings and the section's presence; an existing rendering
case checks the section title's bounds. Existing public counters, keyboard tests and emitted
command observations do not by themselves prove the complete shared-state/recipe command path.
The extraction therefore adds the missing behavior tests rather than claiming that unrelated
green tests replace it.

## Separate evidence destinations

The existing facade-only, no-default downstream corpus adds a neutral public TestApp journey.
Two real pressables mutate one View-owned count/last-action pair and emit the exact stable
`ui-gallery.command.action_first.ping.v1` command. Real pointer presses, explicit Tab/Enter/Space
policy and idle frames check exact state-derived published IDs, command cardinality, saturation
from `u32::MAX`, Window close and final exit. This proves public state/activation/emission and
publication through the vNext lane. It uses no raw runtime or direct owner dependency. It does
not claim that TestApp consumes the emitted command or hosts the old shadcn recipes; its listeners
perform the mutation themselves.

Two tests in shadcn's existing Badge owner harness retain the actual Button/non-link Badge path.
Both native `.action(...)` slots emit the same Ping. The test observes exactly one emitted
command, proves activation has not yet mutated the shared model, explicitly routes the observed
ID, then checks the exact count/last-action pair and both republished text readouts. Pointer
presses and complete Enter/Space cycles on both controls, repeated rebuilds, an idle rebuild and
the saturation boundary cover the extracted outcomes. Explicit availability is queried without
focus and with either control focused before/after rebuild; registered metadata also exercises
the existing Window availability snapshot. No production recipe API or dependency changes.

These are direct owner tests using the existing Application/UiTree/FakeServices harness, not
public vNext Button/Badge or native OS acceptance. Commands are explicitly routed and frames are
explicitly rebuilt. Readout evidence is text semantics, not GPU pixels. Metadata serves the
availability observation and does not establish command-palette discovery. The two destinations
retain different supported contracts and are not reported as interchangeable coverage.

## Precise retirement and custody

The deleted lesson is archived with its original hash. The patch removes only its module/render
registration, DocSection/description/body entry, one obsolete title target, direct facade
`include_str!` assertions, source-spelling cases and Python curated-path entry. Existing source
policies and behavioral cases for all surviving snippets remain. No reverse deletion/import test,
new parser or whole-gallery deletion is introduced.

## Validation receipt

All 14 existing/new Badge-owner cases pass, including the two extracted interaction/availability
oracles. All four public no-default corpus cases pass with no skipped tests, including the new
shared-state saturation journey. Five Command-page behavior regressions and five affected gallery/
facade source-policy cases pass. The remaining Command follow-up test still checks all three
surviving section titles. Filtering of unrelated cases is retained in the raw logs and is not
reported as complete gallery/shadcn/workspace acceptance.

Strict all-target Clippy passes for shadcn, gallery and facade together, and the standalone
no-default library/tests pass strict Clippy separately. Package formatting, the changed public
fixture library's formatting, teaching, layering, topology, ADR, workstream, skill and whitespace
gates pass. Independent source review identifies no P0-P2 issue. Its optional keyboard suggestion
is applied as an empty command observation immediately after Tab and before Enter; no assumption
that a focus-only frame must be Idle is added. Source comparison records the small rustfmt-only
delta. Four unrelated negative-case files formatted by the standalone cargo-fmt invocation are
captured and restored to their exact pre-format bytes; their contracts remain unchanged.

Cargo is serial on Rust 1.92 with one build job, the shared repository target, `--locked --offline`
and two test threads. Twenty-seven scoped behavior/build inputs, including manifests, both lockfiles
and the unchanged negative cases, remain unchanged through final validation. Capacity housekeeping
removes only older generated incremental caches and retains every source, binary and evidence
artifact; a freshness guard rejects a recently refreshed candidate before deletion. No manifest,
feature, lockfile, public API or production recipe implementation changes.

`evidence/u15a-action-first-retirement-2026-10-31/raw-validation.zip` retains the exact deleted
source, original/final source custody, disposition, worker/source reviews, parent follow-up,
formatting comparisons and raw argv/command streams. Its adjacent README records the digest and
entry count. The existing old View runtime and other consumers remain in place. U15a facade/
defaults/diagnostics, public native/web adapters, package proof, U26-U29 and their resource/cost
gates remain open.
