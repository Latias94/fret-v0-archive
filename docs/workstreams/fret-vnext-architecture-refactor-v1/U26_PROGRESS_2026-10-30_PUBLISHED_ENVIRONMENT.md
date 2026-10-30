# U26 published kernel environment cutover — 2026-10-30

Status: Production cutover and correctness validation implemented; structural scaling follow-up open.

Source base: `588b586aa7`, with this change applied. This continues the
[scoped value/identity foundation](U26_PROGRESS_2026-10-30_SCOPED_ENVIRONMENT.md) and
[portable text-tag ownership correction](U26_PROGRESS_2026-10-30_TEXT_TAG_OWNERSHIP.md).
It does not close U26 or implement U27 physical product sharing.

## Ownership and invalidation

Every detached published Window captures the nearest Runtime-provided `THEME` and
`TEXT_FONT_STACK` through its exact pending publication, retaining immutable owned Theme data,
font identity, request scope and both complete `ResourceDependency` values. Absence uses framework
defaults without consulting or populating legacy globals. The capture is installed before mount,
and authoring, measure/layout, prepaint/paint, Canvas and text-input phases consume it. Complete
and nested placement patches carry the original authoring capture through composition rather than
recapturing a possibly different value.

`ViewCx::new` records both optional dependencies through the existing render attempt. The graph
therefore invalidates every affected current placement, even when the View never explicitly reads
either Resource. This is placement-local and respects nearest-provider shadowing when one Entity
appears in different Windows. Resource provide/update/remove and same-value slot replacement
preserve their normal revision/generation semantics. The published path stops adding Theme/font
legacy observations; legacy retained callers keep their original behavior. No production
observation index is cleared to obtain admission.

Candidate validation rejects a capture changed during authoring or between patch authoring and
mount. Presentation layout, prepaint, paint and render entry reject stale, missing or wrong-Window
captures before their callbacks. Dispatch and its explicit input-geometry layout finish a coalesced input batch
against its immutable current product snapshot; otherwise Input-before-Publication ordering would
strand an event after an earlier event changed a Resource. The next publication boundary consumes
the invalidation before strict layout/paint. Rejection preserves the old head, physical storage
and retryable invalidation rather than rendering with an obsolete environment. Paint/prepaint keys
compare complete dependencies;
existing text/View content fingerprints incorporate the scoped identity. Fingerprints remain
hashes and are not exact authority tokens. The cost of embedding complete dependencies in every
paint key has not been measured or admitted.

## Virtual-list validity

An environment mismatch rejects active and archived row-kernel handoff, including equal Theme
revisions/font numbers from replacement Resource slots. Normal source retirement releases the
untransferred custody. Resource-bearing rows remain active-only.

Render seeds separately validate environment identity before adopting measured/known extents or
requested ranges. On change, normal authoring computes fresh metrics and a bounded range while
preserving the previous viewport/offset as hints. Exact placement receiver watermark and
last-consumed command survive independently: an old reveal must not replay, and a pending new
command must remain consumable exactly once. Equal numeric extent revisions do not justify reusing
known heights from the old environment. Same-environment warm reuse keeps its existing contract.

## Input snapshot boundary

The initial strict entry check exposed an ordering bug during independent review: Native drains a
bounded batch of input before runtime polling and publication. An Up listener can change Theme/font
before the next Down, and host-level Task polling can change it before an input batch starts. A
strict Dispatch check would return `Rejected`, retain the event at the queue front and prevent the
frame from ever reaching publication. Native's application adapter treats that frame error as exit.
TestApp also performs layout before Down/KeyDown, so relaxing Dispatch alone was insufficient; an
executed consecutive-press regression returned `Rejected` before the input-layout correction.

Input now has explicit current-product snapshot semantics. Dispatch and the narrow
`layout_window_for_input` owner seam use the captured data already belonging to the current head;
ordinary presentation layout/paint and candidate validation remain strict. Wrong scope and normal
runtime/current-head/recovery guards are unchanged. The facade test issues two complete presses
before `frame()`, observes both Resource mutations, then one publication. Native coalesced-input
and exact exit verification are recorded with the final checks below.

## Existing reconstruction admission

The first full diagnostics library run exposed 29 conditional-reconstruction regressions:
ordinary Resource APIs correctly rejected environment capture during `ExtensionClosing`.
The repair uses the draft's already-issued admission, not a new bypass in ordinary Resource APIs.
The trusted owner bridge rejects foreign Applications, non-Runtime declarations, revoked/consumed
drafts and sealed cleanup; it checks exact Window/draft admission before and after the existing
counted slot reader. A positive owner test supplies actual scoped Theme/font values while ordinary
dispatch remains closed. This maintains existing conditional substrate without enabling it in V1.

Independent read-only review found no must-fix in the current trusted-owner call sites. Its limits
are explicit: the generic reader can execute arbitrary framework-supplied closures on Runtime
Resources, and provider identity is not a code-free proof for arbitrary payloads or results.
Only separately classified Theme/font data is retained here. Pending draft validation does not
reject every expected-head conflict before reading; commit preparation remains authoritative.
Post-check rejection cannot roll back reader side effects. No real dynamic unload or cross-epoch
production reconstruction result is claimed.

## Verification scope

Focused Runtime/publication/environment validation passed 202 tests before the subsequent four
virtual-list regressions were added. The earlier full diagnostics run was 1,580 passed / 29 failed;
those failures are preserved as the reason for the admission repair, not relabeled as a pass.
After repair, the complete Runtime/UI diagnostics library run passed 2,391 tests, including both
deep-stack regressions. Following the input-snapshot and absent-hook corrections, the UI diagnostics
library passed another 1,611 tests; the three already-passing stack-safety tests were excluded from
that repeat. The public no-default-features facade and ordinary probe passed 105 tests across ten
binaries, with only the explicit manual scaling test skipped. No timing conclusion follows from
these test-profile runs. The final default UI repeat passed 1,602 tests with the same three stack
tests excluded. A subsequent focused production test installs a real legacy pointer-down callback,
dispatches Down, observes exactly one call and retained callback custody, and requires both
`LegacyTypedState` inventory and shell refusal; it passes. The optional-lookup correction therefore
does not classify real callbacks as code-free.

The native lifecycle/input and render-driver boundary suite passed 35 tests across three binaries.
The new case queues two complete clicks in one native input phase, observes font keys 8 and 9,
drains all four events, performs one new publication and strict layout/paint/render/present, and
completes close plus explicit final exit. It uses an injected backend, not an actual device. Task
completion before input and strict PlatformTextInput rejection remain source-reviewed boundaries,
not newly executed scenario claims.

The executed final commands use serial Cargo and the existing target directory:

```text
cargo nextest run -p fret-runtime -p fret-ui --lib --features fret-ui/diagnostics \
  -j 1 --config profile.test.package.fret-ui.opt-level=0 --no-fail-fast
2,391 passed before the final input/hook corrections; no skips.

cargo nextest run -p fret-ui --lib --features diagnostics -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 \
  -E 'not test(tree::tests::stack_safety::)' --no-fail-fast
1,611 passed; 3 skipped.

cargo nextest run -p fret-ui --lib --no-default-features -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 \
  -E 'not test(tree::tests::stack_safety::)' --no-fail-fast
1,602 passed; 3 skipped.

cargo nextest run -p fret-vnext-render-probe -p fret --no-default-features -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 --no-fail-fast
105 passed; 1 manual scaling test skipped.

cargo nextest run -p fret-host-winit --test lifecycle_frame --test lifecycle_application \
  --test render_driver_boundary -j 1 --config profile.test.package.fret-ui.opt-level=0 \
  --no-fail-fast
35 passed; no skips.

cargo nextest run -p fret-ui --lib --features diagnostics -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 \
  -E 'test(existing_legacy_pointer_hook_stays_executable_and_refuses_shell_sharing)'
1 passed; remaining tests filtered out.
```

Strict all-target Clippy passed for Runtime, UI, facade, native host and probe in default-off and
UI-diagnostics configurations. Targeted formatting, whitespace, layering, workstream state, ADR
graph, topology and the existing shrinking retained-state debt check passed. No dependency version
or toolchain changed in this slice; the extra UI opt-level override applies only to test builds.
Read-only console observation at `2026-10-30T04:46:38Z` reported both `IOConsoleLocked` and
`CGSSessionScreenIsLocked` true. No actual-GPU retry or result is claimed for this cutover.

The public facade fixture configures Theme/font through `fret::resource`, updates each Window by a
real press, republishes only that Window, and completes close plus explicit final exit. Its listener
also mutates an Entity, so it cannot independently prove Resource-caused invalidation; the private
direct-Resource tests supply that causal evidence. This is maintainer verification, not a cold-author
trial, package-isolation proof or actual-GPU measurement.

The first ordinary native lifecycle probe run still passed its old full-rebuild assertions after
the environment cutover. Source review identified another concrete blocker: querying absent legacy
Pressable/hover callbacks created default `Box<dyn Any>` state during real pointer dispatch.
Inventory then correctly rejected `LegacyTypedState`. Those lookup-only paths now use the existing
optional accessor, preserving actual legacy callbacks without creating empty typed state. No
inventory condition was weakened. The subsequent probe rejected its old assertion because the
full-root lower/mount count became zero; the fixture now requires exact selective counts and keeps
physical shell construction in its observations.

Re-run the immutable structural workload before selecting U27 storage. Stable phases still perform
full inventory, and eligible nested shells still clone/remount preserved records. Real-GPU, fixed
release tuples, per-owner bytes/live sets, remaining workload scenarios and U29 remain open.
