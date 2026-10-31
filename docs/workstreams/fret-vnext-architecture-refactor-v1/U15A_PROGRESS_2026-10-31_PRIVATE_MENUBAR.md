# U15a: private gallery ownership of the legacy in-window menubar

Date: 2026-10-31. Base: `fda8f59f9f`.
Status: one concrete legacy implementation evacuated with passing library/oracle, teaching-policy,
strict lint and repository gates. This is not complete facade isolation.

## Ownership disposition

The only in-repository consumer of the old facade's concrete in-window menubar implementation
is the internal gallery driver. The existing implementation moves from
`ecosystem/fret/src/in_window_menubar.rs` into the private gallery module at
`apps/fret-ui-gallery/src/in_window_menubar.rs`. The facade's public module declaration is
removed, the gallery registers a private module, and its sole driver import uses that module.
There is no forwarding export, compatibility feature, wrapper, second prelude, or policy move
into the UI mechanism layer. Other ordinary/frozen facade and gallery callers remain unchanged.
This fulfills the explicit U15a consumer disposition for this one concrete composition.

Production code is byte-identical except its module description. The destination is private;
its existing `pub` members do not create a new externally reachable gallery API. Runtime menu
values, command gating, focus groups, timers, overlays and rendering remain under their original
owners and behavior. This changes source ownership and the old unsupported facade export, not
input/focus or rendering contracts.

## Oracle custody

All eight original tests move with the implementation. Six test functions are byte-identical
in the worker snapshot. Two replace only `crate::shadcn::themes` with the same existing
`fret_ui_shadcn::facade::themes` export. Four test-only shadcn cfg attributes are removed because
the gallery already has a mandatory direct shadcn dependency. Default facade previously selected
those tests; the new private module continues compiling them without adding a new feature.
Parent rustfmt reorders/wraps only the two changed test imports. Exact before/after source
comparison retains every production statement, test assertion and control-flow branch.

The existing mnemonic test returns early outside Windows/Linux; that return remains. A macOS
pass does not execute its platform-specific mnemonic assertions. The Escape/submenu/focus
restoration and other mock tests are not real OS menu or Window evidence. No live display run
is part of this source move.

One gallery source-policy assertion requiring the retired facade import is removed. Its other
legacy-prelude/authoring assertions remain; no reverse import-spelling policy or new parser is
added. ADR 0173 and the maintained input-dispatch checklist update only their implementation
path to the private module. Their behavior decisions are unchanged.

## Validation and boundaries

The worker retains the complete original file and parent/worker path custody before moving it,
and runs source/hash/whitespace checks only. The parent verifies the whole moved source against
that predecessor, records the two formatting-only import changes, and seals eight focused
source/build inputs after formatting. Cargo validation is serial on Rust 1.92, uses the existing
repository target and one build job, and uses `--locked --offline` without changing any manifest,
feature or lockfile. The moved oracles plus retained facade/gallery library tests, relevant
existing source-policy case and strict all-target Clippy results are recorded after completion.

This evacuates only one actual facade-owned implementation. Remaining old View/AppUi/action,
component/recipe and teaching consumers, full vNext facade/defaults/diagnostics, public Spec/native
startup, consuming final-exit/deadline/supervisor integration, U24a and U29 remain open.

## Parent validation receipt

The complete current facade/gallery library run passes 229 tests with three existing manual
skips. All eight moved menubar test functions pass under the new gallery owner, with the macOS
mnemonic early-return limit described above. The broad notes-section scrolling regression is
retained and passes in 128.098 seconds; the suite reports one slow case rather than excluding it.
The relevant existing gallery teaching-policy case passes separately, with 376 unrelated cases
filtered out. Strict all-target Clippy, format, ADR/workstream/skill validation and layering/
topology checks pass. The original implementation and all unchanged build manifests/lockfile
remain identified by exact hashes.

`evidence/u15a-private-menubar-2026-10-31/raw-validation.zip` retains the pre-move snapshot, worker
report, exact source/format comparisons, focused source custody, argv and raw command streams.
Its integrity receipt checks every archived entry. The parent runs executable gates; the worker
claims source checks only. No new external native journey, OS menu proof, wasm/Windows/Linux
execution, performance gain or packaged facade acceptance is inferred.
