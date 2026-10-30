# U26 absence-preserving input hook reads — 2026-10-30

Status: Implemented and behavior verified for the covered input/command routes.

The [published environment cutover](U26_PROGRESS_2026-10-30_PUBLISHED_ENVIRONMENT.md) removed
implicit allocation from Pressable pointer and hover callback lookup. Keyboard, Timer and command
entry points had the same pattern: a read of an absent migration-only callback created default
typed `Box<dyn Any>` state and correctly made the published product incomplete afterward.

`event/hooks.rs` now uses the existing optional state accessor for Timer and Key callbacks.
`command.rs` does so for ManagedSurface command, action-route handlers and legacy command hooks,
keeping that execution order and short-circuit behavior. Command availability already used
optional lookup and is unchanged. Capture/focused/bubble key selection is unchanged. Registered
callbacks still record state access and return to their existing custody; no production map is
cleared or treated as code-free.

A new real keyboard regression initially failed even after those corrections. Enter's ordinary
stop-propagation path queried `LayerInteractionActionHooks` merely to classify the stopping node,
creating another empty typed value. That classification, the analogous scroll-observer read and
the legacy Escape fallback now use optional lookup too. Typed overlay dismissal still runs first;
its error cannot fall through to a legacy callback. Barrier break/continue and topmost order remain.

The final focused regression performs Enter Down/Up on a typed child View, observes one state
activation and the exact placement invalidation, dispatches a Timer with no handler and an
unhandled command, and requires complete inventory plus preserved-shell admission throughout.
A separate regression installs a real legacy Timer callback, executes it once, verifies it remains
retained and requires `LegacyTypedState` inventory. Existing legacy pointer, command, managed
surface, key propagation and overlay tests remain part of the owner suites.

Executed verification uses serial Cargo and the existing target directory:

```text
cargo nextest run -p fret-ui --lib --features diagnostics -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 \
  -E 'not test(tree::tests::stack_safety::)' --no-fail-fast
1,615 passed; three already-passing stack tests and the manual type-layout test skipped.

cargo nextest run -p fret-vnext-render-probe --features heap-profile -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 --no-fail-fast
15 passed; one manual scaling test skipped.
```

The first broad focused build failed before tests because the filesystem was full. Three known
task-generated UI incremental cache directories were removed; source, lockfiles and immutable
evidence were retained. The same build then passed 17 selected UI/probe tests, followed by the
full UI library run above. This environmental build failure is not a failing runtime test or a
passing measurement. Strict UI/probe owner lint and targeted format are checked before commit.

This change closes implicit typed-state creation only on these enumerated routes. Other retained
control families still have migration-only hook paths and do not receive a blanket sharing claim.
Complete inventory still scans every current product; physical shell clone/remount and the U27
mutation-proof work remain open. No dependency version, GPU result or release timing changed.
