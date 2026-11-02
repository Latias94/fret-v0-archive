# U15a: direct command support ownership

Date: 2026-11-02. Base: `ca91235dc4b510c607ff8405ea0fa0eed9ea172b`.
Status: bounded source correction accepted with public behavior, compiler rejection, retained
consumer compilation, strict lint and focused source review. Complete facade,
native startup, packaging and U26-U29 acceptance remain separate.

## Existing owner and preserved policy

The ordinary `fret::commands` support module obtained command metadata, registry, input context,
key chords, keymap service and shortcut formatting through `fret-app`. Those names are already
the actual `fret-runtime` types and functions; they now come directly from that existing owner.
Core keyboard values and UI command availability retain their original owners. This changes
neither type identity nor command/keybinding behavior.

The module also exposed `install_command_default_keybindings_into_keymap`, whose argument is
the raw mutable Application. That old startup helper is removed from the ordinary module.
Two retained cookbook lessons call the same existing `fret-app` implementation directly, using
their already-declared dependency. Their registration order, metadata, conditional bindings,
duplicate policy and selectors are unchanged. No replacement wrapper, automatic default
binding, new feature, context or prelude is added. The existing compiler-backed forbidden-import
fixture includes the removed helper.

Explicit App `KEYMAP` Resource provision continues to configure the public specification and
TestApp. Before this change, the unchanged downstream Tab/ShiftTab/activation/close/exit case
passes once; the other three cases are filtered out in that focused baseline.

This removes an old owner from one public source seam. It does not remove the old app/kit Cargo
dependencies: old root/cache, theme helpers, style exports and workspace menu installation still
have live consumers. New application/TestApp theme composition already uses the UI-owned scoped
Resource path, so no theme forwarding layer is introduced. Full U15a requires the remaining
consumer dispositions and actual package-edge removal.

## Executed verification

All four existing public-only downstream behavior cases pass, with zero skips. They include
explicit Tab/ShiftTab routing, Enter/Space state publication, command/focus observations, neutral
Dialog dismissal and final cleanup. The complete defaults-off facade suite passes all88, with
zero skips. The existing complete downstream contract harness passes, including its exact E0432
rejection of the removed raw helper; the raw diagnostic is retained independently. These are
source/path consumer results, not packaged or native author evidence.

The first own-base legacy gate fails because the two direct installer calls increase cookbook
old-app references from8 to10. Two genuine old-app data imports in docking/overlay now name their
actual Runtime owner; the overlay's real old-app policy call stays intact. The aggregate returns
to8 without changing the checker, comparison ref, budgets or any runtime code. Four actual old
command/undo/overlay/docking examples compile and pass strict Clippy. Facade defaults-off
all-target strict Clippy also passes.

The first cookbook run stops after12 passes/1 failure;25 cases remain unexecuted. A complete
rerun passes36 and fails2. A separate exact-source replay of the complete original std-only
policy module, exported from the clean base with all47 original cookbook inputs, reproduces
36 passes/2 failures. This replay is source-policy evidence, not a full baseline package build.
Both cases first fail a literal standalone Application-import marker in the old async example.
Splitting the same import exposes two later stale assertions demanding the now-forbidden raw
facade priority path. The retained old example already uses the Runtime priority/dispatcher.
Its source check now requires that exact existing owner import and Normal priority, and forbids
the retired facade path; all remaining behavior/source assertions stay intact. No raw facade
export is restored. Final complete cookbook38, actual async compilation and library/async strict
lint pass with zero test skips. The original failed checks and exact baseline sources remain.

Completed bounded initial and delta source reviews find no confirmed P1/P2; the source-policy
addendum is separate from their original snapshots. Package formatting briefly touches three
unrelated negative fixtures; their original bytes are restored exactly and they are absent from
the final change. A later documentation own-base check also rejects an extra old-package spelling in the active
usage guide. The guide now teaches only the focused target module; migration details remain in
this progress record. The original failed check is retained and no scanner/rule/ref/budget changes.
The affected negative fixture's formatting passes. Full workspace formatting
also passes; no production data, handlers, metadata or owner implementation changes for the
consumer corrections. The [source artifact](evidence/u15a-command-owner-2026-11-02/README.md)
retains the exact commands, raw original failures, current sources and review identities.

Final own-base legacy policy, layering105, topology106/23app profiles, retained debt9/9,
nineteen strict skill contracts, teaching, ADR, five workstreams and whitespace pass. The original
teaching command typo exits2 before execution; the actual canonical teaching gate passes.
Inherited surface remains FAIL14/exit1, with exactly the same fourteen rule/root/count messages
as the earlier sealed clean-base comparison. No gate rule, reference or debt budget changes.

## Separate native admission

The preceding explicit-Occluded owner is committed as the base above. Its frozen development
binary SHA-256 remains `a4fcd3ae9ea32baa77d8f1a2ed939639068c3dbd3ec6147c58e5e76d79acdff4`.
All recorded non-documentation source/configuration files match that commit and the binary
hash is rechecked before the new passive preflight at `2026-11-02T03:34:48.712305+00:00`.
A second fresh preflight at `2026-11-02T03:50:29.601124+00:00` also reports locked with the
current user on-console. No child is launched and no session
intervention occurs; this is not a native execution failure or an Occluded branch observation.

An earlier identity reader stops before admission because it includes the final evidence README
in a pre-seal snapshot. That is the sole differing recorded path; the complete committed file
and both hashes are retained separately. The corrected reader still requires exact equality for
every non-documentation source/configuration input. Both no-child records remain distinct from
the earlier successful 8511/14038 native tuple and from all original failed native campaigns.
