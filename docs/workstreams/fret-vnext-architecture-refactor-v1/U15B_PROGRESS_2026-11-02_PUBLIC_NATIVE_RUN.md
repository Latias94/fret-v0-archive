# U15b: public Spec native execution

Date: 2026-11-02. Base: `0bffdad482eddea6927c1c9b2470aa7a464c8fe4`.
Status: bounded source composition, CPU/compiler verification, strict lint and source reviews
accepted at the recorded scopes. Native OS/GPU admission is pending. U15b/U26/U24a/U29 remain open.

## Actual public composition

The existing desktop feature now supplies `application::Spec::run`. It consumes the original
public Spec through `application::startup::prepare`, the same production preparation used by
TestApp, then composes the existing native lifecycle owner and wgpu backend. The factory executes
once after App Resource/Extension acceptance and UI attachment. One concrete root or a flat tuple
of two through eight different roots keeps its existing static runtime/UI batch and one atomic
authorization. The continuation uses each actual accepted native target's logical bounds.

The host owns EventLoop creation and consuming execution through its existing Window owner.
Native wake handles contain only a revocable proxy and a sticky failure bit; disabling linearizes
with notification. Composition imports the exact existing callback data types through the host,
without depending directly on winit. The probe's tested main/deadline scheduler moves to the
existing Tokio executor owner, and the probe imports that same implementation. No second
scheduler, Application, native root trait, compatibility feature or prelude is added.

Each live boundary consumes the wake bit before main work and runtime results. Due work and
actual runtime progress schedule redraws for admitted Windows. The wait decision merges main
deadlines with runtime-ledger deadlines. The last Window close selects explicit exit before
pending retirement can fail; such failure stays a non-relaunching exit failure. Operational
faults instead enter the original lifecycle's recovery coordinator and return its original native
handoff. A handoff is distinct from a supervisor actually launching a new child.

## Returned values and terminal custody

Setup rejection returns the original Spec. Reversible Window rejection returns the complete
concrete Window family; committed failure returns only authenticated recovery positions. The
single move-only family slot also returns all original Windows when the native continuation was
never invoked. No F or W is erased. Handler Drop transfers the same native owner to its original
typed startup slot before composition attempts consuming teardown.

RunShutdown distinguishes Exited, ExitedWithFailure and RetainedAtProcessBoundary. Refused native
custody extraction, pending final exit/recovery, an unfinished managed drain and outstanding
background wrappers retain the connected original owner plus execution support. Its opaque Drop
fallback retains that unit rather than running unresolved destructors as rollback. Terminal polls
honor original runtime deadlines and continue bounded native release service, since renderer
release has no Waker argument. Absolute startup/cleanup deadlines are never refreshed by pending
progress. They apply at returning poll boundaries and cannot interrupt arbitrary synchronous code.

## Validation and original failures

The first locked compile rejects the three new facade dependency edges in the old lock. Cargo's
offline metadata refresh changes exactly those existing package edges without upgrading a
package. The first production compile passes. The first full native-host test compile finds an
overlapping Deref borrow in the new redraw scheduling; borrowing the original owner directly
retains the same logic and resolves it. These original command results remain in the raw evidence.

Complete execution-owner33, native-host208, minimal-facade92, desktop-only131,
default-desktop/workspace148 and runtime-without-Model1,079 suites pass, each with zero skips.
The thirteen final native composition/finalization cases pass after boxing the failure receipts;
113 unrelated library cases are filtered out. The earlier ten-case run predates the three added
oracles and skips99 unrelated cases. Overlapping profile counts are not distinct-case totals.

The independent source consumer compiles one through eight initial root arities and all public
failure branches while depending directly on fret alone. Its first compile correctly rejects a
const-generic `use<>` capture in the fixture; changing it to `use<N>` preserves concrete root
types. Its lock starts from the workspace lock before Cargo prunes it offline: all530 retained
consumer package identities match the workspace version/source/checksum tuple. The workspace
retains all1,029 package identities and adds only fret-to-executor/renderer/Tokio dependency edges.
These counts describe lockfiles, not the minimal selected normal graph or release admission.

The complete original facade compiler/behavior/negative harness passes. Initial strict Clippy
invocation incorrectly supplies an unqualified feature to multiple packages and stops before
compiling. Its corrected invocation identifies a144-byte minimum public error variant. Boxing
each existing shutdown receipt removes that cost without boxing/erasing F or W or changing
retained custody. Final all-target strict lint passes for the facade's desktop/workspace profile,
native host and Tokio executor. The focused thirteen-case rerun executes the final boxed code.

Independent contract review finds one scheduling P2: main deadlines and runtime repoll alone
do not discharge runtime-ledger deadlines or native poll-driven release. The actual lifecycle
projects its existing deadline, its native owner merges it, and terminal cleanup preserves a
two-millisecond service opportunity. An existing pending-uninstall regression asserts that the
projected deadline remains exact before and after async polling. Original report and corrected
contract remain separate. Initial and final-delta source reviews find no confirmed P1/P2 defect.

The final oracles execute production selection, finish and public result conversion to distinguish
the original operational recovery session from explicit exit with the same recovery reason.
Real second-root render Err returns the whole heterogeneous family before any root/Resource Drop;
actual uncalled-handler handback returns the original typed family through the public resolver.
A real Tokio send reservation holds the same drain Pending at cutoff, rejects a competing claim,
then completes only after permit release. A separate running-wrapper case observes whole-receipt
Drop retaining the connected execution unit. These tests deliberately leave native pending/error
handoff, partial recovery positions, retained-coordinator permutations and composed runtime-ledger/
post-Yielded async progress as explicit coverage limits; source review does not erase them.

A fresh passive console observation at05:37:59UTC is locked with the current user on-console.
It launches no child, changes no OS session state, and establishes no OS/GPU result for this source.

The first probe regression compile stops with an LLVM disk-full error before any test executes.
The local volume has only428MiB free. Cleanup removes exactly48 duplicate split-debug object
files generated by this turn's three identified successful UI builds, totaling2,625,391,816 bytes;
their archives, binaries, fingerprints, all source and sealed evidence remain. The unchanged-code
probe retry is recorded separately. This infrastructure failure is not a failing behavior oracle
and is never counted as an executed probe test.

That retry passes60 probe tests;21 manual/hardware cases remain skipped. Final probe, minimal
facade, runtime-without-Model and independent-consumer strict lint pass. The consumer's concrete
counter failure is208 bytes, so its own returning helper boxes that still-concrete error; no
`dyn Error`, erased author family or production behavior changes. This two-line storage adjustment
postdates the source review and is retained as an explicit exact diff with separate strict-lint
and format receipts. The reviewed production and thirteen-test identities remain unchanged.

Native-target normal/build metadata still contains the exact same72 packages as the prior
minimal consumer, including its root; new native owners, Tokio and the old App package are absent.
An initial metadata-reader comparison mistakenly used all-target metadata and omitted that root;
its assertion failure is preserved before the corrected native-filtered comparison. Minimal wasm
compilation also passes; native dependencies remain target-scoped. Format, own-base surface,
layering105, topology106, debt9/9, nineteen strict skills, teaching, ADR, five workstreams and
whitespace pass. Inherited surface remains FAIL14 with the exact previous rule/root/count lines.
No gate, reference or debt budget changes. The [source evidence](evidence/u15b-public-native-run-2026-11-02/README.md)
preserves original errors, final sources, raw commands, source review snapshots and limitations.

## Remaining gates

The independent source fixture depends on fret alone and compiles all supported initial arities;
its executable is a real counter using the public run operation. Compilation and CPU protocol
evidence do not establish an admitted OS/GPU execution, native pixels, complete service/default
supply, supervised relaunch, browser parity or packaged consumers. The existing desktop feature
still selects old aggregate dependencies for its other APIs; this slice does not claim their
physical deletion. Frozen older native binaries remain separate source tuples. Full release
costs, memory, five paired measurements, cold packaged journeys and the U29 product decision
remain open.
