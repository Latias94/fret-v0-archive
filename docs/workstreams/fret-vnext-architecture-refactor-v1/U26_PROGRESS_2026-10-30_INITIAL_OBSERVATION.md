# U26 initial public test observation — 2026-10-30

Status: Initial publication observations, custody proofs and affected validation pass.
This is a source-level harness correction, not a fresh S1/S2 result or U26/U24a/U29 completion.

The [neutral composition slice](U26_PROGRESS_2026-10-29_PUBLIC_NEUTRAL.md) exposed the target
builders and proved event-created counter revisions, but its initial publication left the public
test-ID cache empty. A subsequent `frame()` correctly returned `Idle`; an author could not observe
the initial zero without an unrelated input or extra authoring. Strengthening the existing public
counter and two-Window owner regressions reproduced that failure before the correction.

The UI owner's existing sealed static initial publisher now accepts an explicit observation flag.
After authenticating the complete ordered Window/root family, it reserves a temporary directory
only when requested. Reservation failure follows existing clean rejection and returns the exact
typed roots. The atomic publisher still runs once. Its complete receipt/disposition guard is armed
before observations are gathered from each accepted current Window product. Only code-free Window
IDs and stable test IDs leave that boundary; rejected and recovery dispositions have no snapshot.
No Application, publication authority, typed root or new retained product is exposed.

`InitialWindowsAdapter` moves those observations beside its existing lifecycle outcome. Inside the
same initial-publication callback, `TestApp` moves them into its existing observation map while
retaining the named outcome guard, then returns that outcome to the lifecycle. Observation unwind
therefore remains within the existing startup custody boundary. Capture-disabled callers do not
collect Windows, traverse products or allocate an observation directory. No compatibility wrapper,
new prelude, synthetic event or second rendering pass is added.

## Behavioral evidence

- The public-only counter observes `counter.count.0` immediately after successful startup, sees
  `Idle` from the next frame, then observes one and two after real pointer activations and exits
  through acknowledged lifecycle outcomes.
- The existing two-Window Resource test gives each Window a distinct stable ID prefix, observes
  each initial `10`, keeps both render counts at one across the Idle frame, and retains the
  untouched Window's initial ID after updating its sibling.
- The existing heterogeneous three-View publisher test checks the exact ordered Window directory.
  Foreign coordinates and third-member lowering failure return no observations while preserving
  their original clean-rejection and exact-root checks.
- The postcommit store-loss test first observes the successfully accepted products, then destroys
  the store and retains both lifecycle records under recovery. Its original target/product custody
  assertions remain. An initially added `None` assertion incorrectly treated that accepted phase
  as rejection; its raw failing run is retained separately from the corrected passing run.
- One accepted-batch unwind proof exercises both the UI result before lifecycle conversion and
  the lifecycle result before callback return. After obtaining the exact observation directory,
  each deliberate panic preserves both Window records in recovery, returns no root, and causes
  no author-value destruction, product retirement or premature target release.

The final no-default-features `fret` library suite passed all 73 tests and the public consumer
passed both behavior tests after the review follow-ups. The final UI source passed all 1,595 library
tests with diagnostics and all six focused static-publication tests without diagnostics.
Strict all-target Clippy passed for the affected UI/facade/native-host/probe chain and separately
for diagnostics-enabled UI. The complete facade compiler/runtime gate, formatting, workstream,
ADR-graph, topology, layering and whitespace checks passed.
The first diagnostics-enabled compilation ran out of filesystem space before tests executed.
Only reproducible `fret-ui` Cargo artifacts were cleaned; the original exit-101 log remains and
the successful retry is separate. The new divergent panic test also required explicit existing
member types after an E0282 compiler rejection; both that failure and its correction are retained.
Neither failed compilation is a successful test receipt.

The six-lens Codex review and an independent validator confirmed one P2 coverage gap: identical
initial IDs could not distinguish swapped or reused Window snapshots. The existing test now
uses distinct prefixes while retaining all original Resource/isolation and Idle assertions.
The requested accepted-path unwind evidence is covered by the additional bounded proof above.
An independent finite follow-up review found no defect in either test correction.
The original review remains distinct from these resolutions. No external provider was used.
The [immutable validation bundle](evidence/u26-initial-observation-validation-2026-10-30/README.md)
retains 75 hashed entries and implementation source `2c51aa158c`.

## Remaining evidence

Start a fresh independent author and evaluator on the committed source baseline. The original
S1 failure remains immutable; these maintainer regressions
do not satisfy its no-assistance gate. Full S2 dynamic children/Dialog behavior, packaged authors,
native startup, complete measurement workloads, allocation/copy/live-set attribution and the frozen
release campaign remain open.
