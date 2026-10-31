# U26: separate editing data before the controlled text receiver

Date: 2026-11-01. Integration base: `48f959fd451b35d1710e285d35dc1b3788eca4f1`.
Status: bounded state-owner foundation validated. This note describes the first state-owner
slice; it does not claim an implemented ordinary controlled text field, IME continuity, or U26
completion.

## Missing connection and chosen ownership

The narrow owner intake finds that the existing single-line field still binds a legacy Model.
The Region hook path retains legacy callbacks and is not a replacement ordinary receiver.
Runtime Entity listeners, exact receiving-site association and atomic Window publication already
exist. The missing connection belongs to `fret-ui`, with a neutral primitive/facade composition
over the same mechanism. Entity/View will own the committed String; kernel state will own the
working buffer and text interaction. No Model/AppUi bridge, new prelude or broad public noun is
introduced.

The intake's proposed idle-preedit patch is insufficient for a connected Workbench whose
unrelated ordinary publication must preserve ongoing composition. The amended contracts choose
same-epoch exact editor-kernel custody with authenticated new bindings and timer/clipboard route
ownership. They keep structural/cross-epoch reconstruction's payload-free Idle/Active barrier.
This continuation and the typed receiver are not implemented by the state extraction below.

ADR 0341 fixes expected/proposed committed bytes and acceptance after fresh invocation admission.
Only staged kernel changes and their effects depend on acceptance; an entered Entity update still
advances its revision and invalidates placements on refusal/panic. ADR 0342 separates pure editing
data from resource custody. ADR 0344 distinguishes stale old-publication bindings from eligible
preserved HandlerIds with fresh membership, and requires execution fencing for any failure after
head swap, including before the first kernel move. The original two contract-review P2 findings
and their corrections remain separate evidence; focused follow-up closes both with no P0-P2.

## Private state extraction

The existing TextInput now holds one private EditingState containing only its eight former
fields: working text, base revision, caret, selection anchor, preedit, preedit cursor, composition
replacement range and IME deduper. Its borrowed adapter supplies the same six references to the
existing TextEditState helper. Algorithms, default values, public methods and Debug output remain
the same; existing tests only receive the required private access-path changes.

Blobs, pending releases, metrics/caches, timers, clipboard/primary-selection tokens, geometry,
offset/drag state and styles remain uniquely owned by TextInput. EditingState is cloneable owned
data, not a clone of the resource-owning kernel. No retained-inventory predicate, legacy Model
interface, handler slot or current publication eligibility is broadened. A clone does not itself
prove code-free provenance, epoch safety, or transfer authority.

Two new helper-level regressions exercise independent proposal data. One replaces a combining/CJK
selection with a joined emoji, deletes that grapheme and proves the original text, selection and
composition remain intact. The other preserves real same-tick IME/TextInput deduplication through
cloning while rejecting neither other text nor another tick. Its reverse-event-order check uses
the real Deduper predicate, not a new end-to-end widget dispatch claim.

Independent six-file source review finds no P0-P2 and no editing/IME/filter/UTF/platform/paint
algorithm drift. Worker originals/final bytes and the parent's formatted files are frozen
separately; original worker WIP remains intact.

## Validation boundary and initial infrastructure failure

The first ordinary-profile focused nextest attempt fails during code generation with ENOSPC
before any test runs. Rust 1.92 panics after it cannot write the named pre-LTO bitcode file.
The exact failed invocation's temporary `-working` cache is inventoried and removed, recovering
812,408,832 allocated bytes; older caches, binaries, sources and other worktrees are preserved.

The retry uses the same toolchain, locked graph, test optimization, debug assertions and features
with `CARGO_INCREMENTAL=0` and `profile.test.package.fret-ui.debug=0`. These explicit build-only
changes reduce disk demand; they are not a release/performance tuple or an ordinary-profile
success. The focused text suite passes 79 tests. The complete UI default and diagnostics suites then pass
1,764 and 1,773 tests respectively, each retaining one unexecuted manual test. Both 20,000-deep
small-stack tests execute in both full suites. These are the explicit low-storage test tuple,
not a retroactive PASS for the failed initial ordinary-profile build.

The minimal facade plus heap-profile probe consumer run passes 104 tests, retaining eight
unexecuted manual cases. All-target strict Clippy passes for default UI, diagnostics UI and the
same minimal consumer configuration. Format, layering, topology, ADR, workstream, skills and
whitespace gates pass. All 1,291 explicitly scoped local source/build inputs remain unchanged
through remaining acceptance, including the six Rust files and three final ADRs that match their
independent review freezes. This is scoped source custody, not an exhaustive external build or
exact-binary performance attestation. No new hardware execution is claimed by this state-only
slice; its consumers retain their separate prior offscreen/native evidence.

Worker originals/final snapshots, frozen design inputs, contract/code reviews, the initial
ENOSPC/ICE, exact own-cache cleanup inventory, low-storage tuple, raw argv/streams and all final
checks are archived in
[`evidence/u26-controlled-text-state-2026-11-01/`](evidence/u26-controlled-text-state-2026-11-01/README.md).

## Required next behavior

Implement the controlled value and typed receiving boundary over these pure proposals; every
committed mutation path must participate or reject. Preserve equal echoes and multiple edits
before publication without overwriting the accepted buffer from stale props. Then prove exact
same-epoch editor/focus/selection/preedit custody, pending routes, abort/stale/head-swap faults,
external replacement disposition and close before removing text from the focus-only exclusion.
Connect the actual Entity draft/mirror to the existing Workbench and reuse real portable input
and the required-hardware pixel backend for string-specific oracles.

The earlier native scroll surface attempt remains failed before its first frame; this state
slice supplies no OS text client, keyboard/IME translation, successful native presentation,
five-pair release measurement, complete allocation/copy/live-set, packaged author or U29 verdict.
