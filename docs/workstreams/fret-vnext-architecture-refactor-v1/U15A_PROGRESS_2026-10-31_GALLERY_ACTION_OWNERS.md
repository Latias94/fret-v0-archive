# U15a: direct action owners in two frozen gallery probes

Date: 2026-10-31. Base: `82f6a2c502`.
Status: one bounded consumer slice validated; this is not facade isolation.

## Bounded disposition

The checkbox checked-state and sidebar demo snippets use the existing UI/recipe owners instead
of the old facade's `AppRenderActionsExt` helpers. The exact `AppComponentCx = ElementContext`
alias and marker-only `UiChild: IntoUiElement` bound become their existing direct owner types.
This is dependency evacuation in frozen internal probes, not a new public authoring example or
a vNext recipe claim. The remaining gallery snippets, old View runtime, facade defaults and
diagnostics remain outside this slice.

The sidebar's native activation callback performs the same model update and redraw request as
the removed helper; both ignore the activation reason. The checkbox retains the exact stable
`ui-gallery.checkbox.toggle_snapshot.v1` identity and its native `.action(act::ToggleSnapshot)`
binding. Its current root installs one owner-scoped command callback using the existing set/replace
operation, so repeated rebuilding replaces this callback without clearing other owners. Only the
matching command updates the snapshot model; only a successful update requests redraw and calls
`notify`, exactly as the former notify helper did. Controlled and mixed siblings keep their own
models. The existing `fret::actions!` identity macro and `TypedAction` trait remain explicit
dependencies; no generic wrapper, forwarding crate, second prelude or new production API is added.

## Behavior and policy custody

Two new real-input regression tests pass on the original helpers before the migration. The
checkbox test observes false/true/false/true through three complete pointer presses and verifies
that the controlled sibling remains true and the optional sibling remains mixed. The sidebar test
selects Models, Documentation and Playground with complete pointer presses and observes each
republished active-selection readout across rebuilds. Both pass against the direct owners, along
with three existing sidebar shortcut/layout regressions. Focused review then identifies that the
sidebar's final default label could match another example; the final oracle restricts the label
to the actual demo subtree. This strengthened version is validated separately, without relabeling
the earlier baseline as having that stronger scope. Existing adjacent regressions remain applicable.

Only four exact cases in old facade-spelling policy lists are removed: grouped sidebar listeners,
sidebar render aliases, checkbox render aliases and the sidebar helper's context alias. Existing
checkbox constructor/action/control-ID, field-composition and sidebar text/layout assertions remain.
No reverse import-spelling assertion or new source analyzer is introduced. The original files,
exact baseline/changed sources, commands, streams and independent review are retained in the
bounded evidence archive after validation.

The gallery test helper explicitly rebuilds frames after input and drains commands. These tests
prove event routing, mutation, republication and sibling isolation under that harness; they do not
independently prove native invalidation-only scheduling, real OS input/presentation, wasm execution,
visual parity, performance gains, public facade isolation or a packaged journey. Redraw/notification
equivalence is also checked in the focused source review.

## Validation receipt

The original-helper baseline passes two tests. The first migrated run passes five, and the final
demo-scoped oracle plus all four adjacent/new cases pass again. Eight affected existing component
documentation and source-policy cases pass. Strict all-target gallery Clippy, formatting, layering,
topology, ADR, workstream and skill gates pass. Independent source review finds no P0-P2 issue;
its P3 label-scoping observation is addressed as described above. No complete workspace rerun or
new visual/performance campaign is claimed for this narrow callback change.

The first migrated build fails with ENOSPC before tests execute. The parent checks that no Cargo
process is running and removes only three generated incremental-cache directories, retaining all
sources, binaries and evidence. The identical retry passes. That failure, cache-cleanup receipt,
preliminary results, final results and exact scoped source hashes remain distinct in
`evidence/u15a-gallery-action-owners-2026-10-31/raw-validation.zip`; its adjacent README records
the archive digest and entry count.

Cargo uses Rust 1.92, the existing repository target, one build job, `--locked --offline` and two
test threads. All 18 scoped behavior/build inputs remain unchanged across final validation.
No manifest, feature or lockfile changes. U15a/U15b, U26-U29 and their outstanding native/package/
resource/cost gates remain open.
