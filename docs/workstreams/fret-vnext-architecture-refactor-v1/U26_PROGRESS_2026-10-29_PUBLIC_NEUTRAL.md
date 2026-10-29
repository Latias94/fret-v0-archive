# U26 public neutral composition and focus observation — 2026-10-29

Status: Maintainer-authored source fixtures pass; fresh cold-author evaluation and initial-state
observation remain open. This does not freeze U15a or close S1/S2/U24a.

The [first S1 trial](evidence/u26-source-author-s1-2026-10-29/README.md) could not compose old recipe
builders/callbacks with a vNext root. Existing neutral components already use the target typed
pipeline. `fret::authoring` now directly re-exports the current `fret-ui-primitives` structural,
text, pressable and Dialog builders/types. The composition root depends on that owner directly;
the workspace and isolated fixture lockfiles add only that edge/package, with no external version
upgrade. The twelve control-plane nouns and existing named support module remain unchanged.
No wrapper, new prelude, callback adapter or `fret-ui-kit` policy is introduced.

## Executed public behavior

The existing standalone facade fixture still has exactly one direct dependency, public `fret`
with default features disabled. Two new maintainer-authored tests use only its public authoring,
style, semantics, application and testing modules:

- A heading, increment Pressable and `Clicks: N` label execute real clicks and observe published
  revisions one and two, then acknowledged close and final exit.
- A controlled Dialog opens from an admitted trigger, publishes content, dismisses using public
  Escape input, removes content and restores the trigger's observed focus after the same rebuild,
  then closes/exits.

Before the re-exports, the fixture failed with unresolved public builder imports. The counter then
passed, while the Dialog revealed stale `TestApp::focused_test_id`: the cache updated after input
but not after rebuilding the Window. The core interaction had restored focus, but the public
observation remained on the removed content until another event. `TestPort::republish_window` now
updates the focused stable test ID from its already-authorized current snapshot alongside the
published test IDs. It clears the cached focus when that snapshot has none. No extra scan,
publication, input or focus policy is added.

Both downstream behavior tests then passed, and all 73 no-default-features `fret` library tests
passed. The existing facade gate now runs these library tests with serial Cargo test as well as its
compiler ownership/visibility cases, so positive behavior is not left compile-only. Strict lint,
the full facade gate and review results are collected with this slice's validation evidence.

The six-lens review identified a P1 tool-prerequisite regression in the initial nextest-based
helper step and a P2 missing `Some`-to-`None` focus regression assertion. Independent validation
confirmed both. The helper now uses Cargo's built-in `test --lib -j 1`, preserving the existing
Cargo-only Consistency Checks and `pre_release --skip-nextest` tool assumptions without a new CI
installation or fallback layer. Authoritative local owner/fixture runs continue to use nextest.
The existing Dialog test now exercises both a trigger with a stable ID and one without it: after
opening it observes the content's focused ID, and immediately after Escape/rebuild it observes
the restored trigger ID or `None`, without an intervening input. Both downstream tests and the
complete facade gate passed after those follow-ups; the original review findings remain retained.
The gate also passed under a controlled local PATH with no `cargo-nextest`; a clean hosted runner
was not executed. The [immutable validation bundle](evidence/u26-public-neutral-validation-2026-10-30/README.md)
retains the raw checks, original findings, successful resolutions and committed source `3a9948f72e`.

## Remaining scope

The counter fixture does not yet assert the initial published zero through `TestApp`: its current
test-ID cache is filled on republication, while initial publication can be followed by an Idle
`frame()`. Initial observation needs a discriminating proof and an owner-correct solution; an
extra authoring pass or synthetic input is not an acceptable substitute. The old S1 outcome remains
failed, and this maintainer fixture cannot become a fresh cold-author result retroactively.

The Dialog proof is one public open/Escape/restore journey, not complete dynamic-child/reorder,
nested modal/focus or S2 evidence. Old shadcn recipe conversion remains migration input. Complete
facade/default isolation, independent source/package authors, actual native GPU, all workloads and
the frozen cost protocol remain open. No U29 Continue/Simplify/Narrow verdict is inferred here.
