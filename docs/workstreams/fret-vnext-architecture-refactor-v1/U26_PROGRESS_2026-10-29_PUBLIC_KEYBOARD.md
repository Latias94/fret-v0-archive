# U26 public TestApp keyboard ingress — 2026-10-29

Status: Source implementation and owner tests passed. Review follow-up and maintainer-authored
public-only smoke are recorded below. The S2 task is not declared passed or admitted by this report.

The [source-author protocol](evidence/U26_SOURCE_AUTHOR_PROTOCOL_V1.md) found no public keyboard
ingress on its original source baseline. That historical preflight remains immutable. The current
`fret::testing::TestApp` adds `press_key(window, key, modifiers)` through the same exact-current
publication lifecycle used by `press_at`. Callers use existing `fret::commands::{KeyCode, Modifiers}`
and receive the existing `TestPressOutcome`; no raw event, runtime or host authority is exposed.

One call sends non-repeating key-down followed by key-up and stops on the first rejection or
recovery result. `Pressed` means both events were admitted, not that a widget handled or activated.
Layout precedes key-down so first-input routing uses current geometry. Key mapping, activation,
topmost overlay dismissal and focus restoration stay with their existing owners. The adapter adds
no default key bindings: a plain Tab remains unbound unless the application supplies its Keymap
Resource. The targeted Tab proof explicitly installs `focus.next`; it does not teach an internal
Resource setup as a supported public startup path. Escape uses the existing overlay dismissal
route and does not require a keymap.

## Verification

The first compiler-backed proof failed because `TestApp::press_key` was absent. After adding the
entry point, the initial Tab assertion still failed because the test had no keymap; inspection
confirmed the existing `NoKeymap` path. Configuring the test's Resource made the same Tab focus
assertion pass without changing keyboard policy. A mistaken `Binding` test import was corrected
to its owning `keymap` module before the successful run; the failed command is retained.

Two owner proofs exercise:

- Tab into the current publication, Enter and Space activation across republication, and input
  rejection after acknowledged Window close without an extra activation.
- Escape dismissal without a keymap through the publication-owned overlay mechanism used by the
  neutral Dialog, content removal on republication, focus restoration and no repeated dismissal.

The second proof constructs the owner mechanism internally; it is not an external cold author
using public Dialog composition. Existing pointer, lifecycle, Resource and Extension tests remain
unchanged. `cargo nextest run -j 1 -p fret --no-default-features --lib --no-fail-fast` passed all
72 tests, and strict no-default-features all-target Clippy passed. Cargo fmt passed. No actual
native display/GPU execution, packaged consumer or IME/text-input behavior is claimed here.

Review identified one missing regression guard for the public recovery result. The existing
pointer panic test now also uses configured Tab/Enter, proves one callback invocation, verifies
`RecoveryRequired` on the triggering and subsequent keys, and checks failure-preserving final exit.
The overlay proof fixture also exercises Escape callback panic with no callback re-entry. No new
production error policy or event-counting test hook was added. After those test-only follow-ups,
all 73 library tests, strict all-target Clippy and a separate `cargo fmt -p fret --check` passed.
The six-lens Codex review and independent finding validation completed; the original P2 receipt
is retained with its subsequent resolution, rather than rewritten as an initial clean review.
The code's early returns preserve first-event failure short-circuiting; no low-level event-delivery
counter was added solely for tests, and that delivery count is not independently observed here.

A separate maintainer-authored consumer depends only on public `fret`, using the existing facade
fixture's unchanged lockfile and package identity. Its locked/offline nextest run passed one test
for public key types, key admission, stale rejection after close, and final exit. This is API and
runtime smoke evidence, not a cold author, an S1/S2 counter/Dialog solution, or package isolation.

The [immutable validation bundle](evidence/u26-public-keyboard-validation-2026-10-29/README.md)
retains these sources, failures, raw outputs and review/resolution records for implementation
source `ef64c3d844`.

## Remaining scope

This removes the specific source-level absence of a complete key-press operation. It does not
repair the failed S1 public recipe composition, expose all neutral components through the final
facade, prove the complete S2 task, or close U15a/U24a/U29. Fresh author/evaluator contexts must use
a new recorded API source baseline and demonstrate the entire required public journey. The prior
S1 failure and original S2 preflight cannot be rewritten into success.
