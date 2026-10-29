# U26 explicit public Keymap provision — 2026-10-30

Status: The ordinary facade supplies explicit key bindings through the existing App Resource path.
This closes one diagnosed S2 supply gap; it does not pass S2 or install default interaction policy.

The first S2 trial's `default-features = false` consumer could send Tab but could not construct
and provide the canonical Keymap through the ordinary facade. `TestPressOutcome::Pressed` only
reported event admission, while focus remained absent. The earlier trial still fails its complete
protocol, including the missing mandatory author report; neither its final behavioral replay nor
this correction changes that result.

`fret::commands` now directly reexports the existing `Binding` and canonical App-scoped `KEYMAP`
declaration. Authors build a `KeymapService::default()`, add explicit bindings through its public
map, and provide the service with `Spec::resource`. The command module's compile-checked rustdoc
demonstrates Tab and Shift+Tab. The empty default, Resource provider/scope checks, routing and
override order remain the existing owners' behavior. No installer, wrapper, new prelude, raw owner
authority or duplicate Resource declaration is introduced.

The facade-only downstream test
`public_keymap_resource_routes_tab_and_shift_tab_to_published_controls` executes actual keyboard
events against two real Pressables. It observes initial zero counts, Tab to the first control,
Tab to the second and Shift+Tab back to the first. Enter and Space each publish a new count while
the untouched control stays at zero and focus remains on the first. Close succeeds, a later key
press rejects, and bounded final exit succeeds. Its direct dependency remains only `fret` with
default features disabled. No internal dispatch, focus setter or pointer substitute is used.

This is a maintainer regression, separate from the fresh source-author S2 task. The broader S2
journey still requires event-created keyed children, preservation across reorder/removal, Dialog
modal/focus behavior, an independent evaluator and complete author records within the same budget.

Validation and the original fixture-lint failure are retained in
[the raw validation evidence](evidence/u26-public-keymap-2026-10-30/README.md). The two existing
fixture definitions after its test module were moved unchanged before that module to satisfy
strict test-target Clippy; no lint suppression or API change was needed for that ordering repair.
U26 runtime measurement admission, S3, package-isolated U24a and the U29 decision remain open.
