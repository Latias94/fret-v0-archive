# U15b Unit 1: bounded native initial-batch owner

Date: 2026-10-31. Base: `eb7e37ad25`.
Branch: `refactor/u15b-native-static-batch`.
Status: bounded host capability validated with independent source reviews, serial correctness
checks, release regressions and required-hardware offscreen tests. Original failed artifacts remain.
This is the host capability unit, not U15b acceptance.

## Owner contract

`NativeLifecycleApplication` accepts the one already-prepared
`ApplicationLifecycle<NativeLifecyclePort<B>>`. Private composition owns Resource/Extension
startup, execution-port selection, concrete root families, and Spec decoding. The host neither
constructs another Application nor depends on `fret` or a concrete renderer.

The initial input is a finite family of one through eight native target descriptions plus one
move-only generic `FnOnce`. Each description identifies its logical platform Window and native
attributes; it contains no root. The continuation captures the concrete heterogeneous family.
It receives a mutable borrow of the same lifecycle and an ordered borrowed slice of exact native
bindings, platform Windows, validated metrics, and logical bounds. Composition calls the existing
runtime `open_initial_window_static_batch` and UI `publish_initial_window_static_batch` under
their single authorization. There is no host batch trait, root erasure, or ordinary author hook.

The callback returns a host control decision together with an arbitrary concrete typed result.
The host retains that result without decoding or discarding rejected/recovery root values.
Before invocation, failure retains the uncalled continuation. Terminal handback also retains the
same lifecycle and target cleanup disposition; it must not imply that installed Resources or
Extensions were rolled back. Callback panic has uncertain custody and follows recovery policy.

Each member retains its exact binding, pending bootstrap, metrics, installed receipt, logical
lifecycle Window, and pending rebind. A ready member remains `Pending` until every target is
installed and the one callback commits. Afterwards each member's next installation poll takes
only its own authentic receipt. The last-ready member also returns `Pending`, so it cannot return
a sibling's receipt. Acceptance is the event loop's existing open/redraw boundary. Duplicate or
stale-generation callbacks cannot invoke the continuation or regenerate receipts.

On clean pre-publication rejection, installed targets still require the existing exact release
protocol. They cannot be returned as pristine `Rejected`. Pending release resumes; failed or
uncertain release retains/quarantines its target and closes admission. Operational recovery
preserves the runtime coordinator's first-fault selection. Input, frame, close, and rebind route
by exact member binding; closing A leaves B usable.

The internal probe migrates construction and keeps its typed return slot across `run_app`; it
does not yet consume the returned owner into the complete native final-exit scheduler. Abandoning
that slot retains unresolved lifecycle/backend custody by design. Its existing event-loop-return
heap observation is not proof that those owners were disposed. This unit cannot supply a frozen
full-lifecycle heap baseline or a successful native final-exit receipt through that probe.

## Original worker scope and validation

Only the authorized native owner/event-loop/port files, focused tests, probe constructor, this
progress record, and ADR 0338 may change. Shared index/alignment documents remain parent-owned.
Existing bootstrap, metrics, rebind, panic, and release assertions must remain effective.
New source regressions cover heterogeneous roots, the maximum static family, the pending
barrier, exact installed receipts, member-two rejection, typed failure custody, stale native
generations, and A-close/B-live routing, using opaque fake targets without an OS.

The original implementation worker was not authorized to run Cargo, formatting, builds, tests,
commits, or subprocess agents. Its validation was source inspection, `git diff --check`, and write
scope inspection only. Subsequent parent compilation, review, and execution are attributed
separately below.

## Explicit remaining integration gaps

Accepting a prepared lifecycle preserves composition's execution-port startup; it does not prove
that the public native adapter installs those ports. The existing native owner lacks complete
consuming `ApplicationLifecycleFinalExit`, Extension deadline scheduling, and supervised
operational-recovery handoff. This bounded unit must retain those runtime meanings and expose
custody for subsequent integration, rather than claim a boolean is final teardown. Public Spec
composition, facade/dependency cleanup, packaged/native journeys, and U24a remain out of scope.

## Frozen implementation

- `NativeLifecycleApplication<S, F, T>::new` consumes the prepared lifecycle, root-neutral
  descriptions, injected bootstrap, and generic `FnOnce`. Empty, duplicate, or greater-than-eight
  descriptions return the same lifecycle and uncalled continuation in a typed constructor error.
- Per-member state retains the exact binding, pending bootstrap, metrics, authentic installed
  receipt, lifecycle Window, and rebind. Publication waits for every installed target. The
  last-ready member returns pending too; subsequent polls authenticate each member's own receipt.
- The callback uses existing static runtime/UI publication in the internal probe and owner tests.
  The host stores its concrete `T` unchanged. The typed return slot rejects `take()` before loop
  exit. A consuming handler transfers the same typed lifecycle owner into that slot before field
  destruction; a borrowed/headless driver can call `event_loop_exited()`. Abandoned custody is
  retained, never dropped to manufacture rollback. `Released` describes native targets only, not
  complete runtime teardown.
- Initial targets still in the native registry share one restricted cleanup handle with the
  original port. Targets already consumed by runtime stay under runtime close/quarantine custody.
  Release uses the existing driver ticket/ack/deadline path. Pending runtime rollback release
  remains subject to runtime's existing recovery classification; this unit does not rewrite it.
- `ReleasedAfterInstall` is a narrow event-loop outcome for an authenticated installed receipt
  after release. It never opens/redraws a rejected batch. Pristine `Rejected` still rejects an
  installed identity. Operational failures retain exact target failure values and the runtime's
  sticky first-fault arbitration. Complete supervised handoff remains an explicit integration gap.
- Per-Window event, frame, close, and deferred metrics/rebind routing uses the full native binding.
  The old root-specific constructors are removed; all real source callers were migrated.

Two focused files beyond the original named list were authorized during implementation:
`src/window_install.rs` adds only prepared-target transfer to the original registry for cleanup
after a sibling failure; `tests/hidden_window_smoke.rs` migrates a real old-constructor caller and
retains its display-backed behavior assertions. At the original worker handoff, no manifest,
facade, runtime, renderer, shared documentation index, or other worktree was changed. Necessary
parent owner corrections and index updates are attributed below.

## Authored evidence and limits

The owner suite retains bootstrap, metrics rejection, pending bootstrap, rebind, and release
assertions. Its root-destructor rejection case now verifies that the host returns an uncalled
continuation without executing root Drop; composition explicitly takes that custody and contains
the destructor panic. Successful installation has one additional poll for receipt delivery.
An invalid initial metrics case now distinguishes sticky recovery from authenticated later target
release, rather than assuming installed targets can never be drained.

New source cases cover two different roots; the all-target barrier and reverse receipt delivery;
member-two scope rejection with exact typed values; backend rejection with an uncalled concrete
family; pending release and uncertain timeout retention; A-close/B-live frames and metrics; stale
captured native generations; invalid-family constructor custody; eight concrete root types in one
static batch; and manual reuse of that same released lifecycle for runtime final exit. Focused
event-loop and port cases cover sibling receipt rejection and exact pre-publication release.

At the original worker handoff, only source inspection, `git diff --check`, and explicit path-set
review were performed. No Cargo,
formatter, build, test, application, commit, or subagent was run. Generic inference, borrow checking,
runtime rollback classification, poll counts, and display/GPU behavior remain unverified. The
eight-root/manual-final-exit case is authored evidence, not complete native final-exit integration.
The handoff artifact is `/tmp/fret-u15b-native-static-batch-implementation-20261031.md`.

## Owner review corrections (2026-10-31, source only)

- Publication projection is reconciled with actual current lifecycle identities and the existing
  target-install admission check. Recovery-fenced absence is uncertain. Mismatched rejection or
  recovery projections retain the real lifecycle/targets; Missing plus NotQuarantined never proves
  release. The original receipt's crate-private `target_released()` observes the target owner's
  authenticated CloseTarget fact for completed runtime rollback and released-member transfer.
  No reported recovery ID replaces an actual current Window identity.
- `NativeInitialWindowStartup<S, F, T>::take_owner()` recovers the same
  `NativeLifecycleApplicationOwner<S>` after consuming handler Drop. It retains the lifecycle,
  members, pending futures, typed failures, and original native registry cleanup handle. There is
  no owner-to-slot reference or Rc cycle. Composition takes unresolved futures/errors before
  extracting the lifecycle for existing consuming teardown. Callback invocation and F/T disposal
  remain outside RefCell borrows; abandoning the slot is only the fail-closed fallback.
- Already-issued, untouched queued members retain their exact binding and cancel without backend
  bootstrap or a secondary recovery fault. Started siblings keep polling their original cleanup.
  OS creation failure records that no target was created for that member.
- Close intent is separate from lifecycle close start. A normal pending rebind resumes its exact
  release/rebind and deferred metrics before lifecycle close. Other members remain admitted;
  actual rebind/metrics/deadline failures preserve global first-fault recovery.

Nine additional uncompiled test functions cover the wrong publication projections (including a
recovery-fenced lookup), callback panic after actual commit, consuming Drop with clean rejection,
normal release, pending bootstrap, and typed failure, both queued-tail counterexamples, and actual
pending rebind release with sibling input/metrics/frame plus genuine rebind failure. Existing test
assertions remain in place. No Cargo, formatter, build, test, commit, or agent spawn was run.

The owner correction writes only its three owner source files, `tests/lifecycle_application.rs`,
this record, and ADR 0338. The release-proof finding is independently assigned to the target owner;
no event-loop/port/window-install file or target test is edited by this correction. The owner still
calls `released_after_install` only from a genuinely Released member with the original receipt's
authenticated release fact, using the same installed receipt API. Full final-exit scheduling,
execution-port, supervisor, and public-facade integration
remain deferred. Correction handoff: `/tmp/fret-u15b-native-batch-owner-fixes-20261031.md`.

## Parent custody and compilation corrections

The target review rejected installation identity alone as release proof. The original receipt now
shares the registered target's exact target ID/generation and observes release only after the
driver completes terminal CloseTarget. Missing entries, pending release, and acknowledged Rebind
cannot certify release. The event loop checks the same original Rc identity before accepting
`ReleasedAfterInstall`; a live receipt cannot authorize native destruction.

Follow-up review found that a never-bound released driver could return an actual target owner
capable of issuing another lease. `SurfaceTargetOwner::close_unbound` now closes that owner
terminally before the driver certifies CloseTarget. It rejects active/pending bindings and leaves
the ordinary Rebind path intact. This necessary parent correction adds the render-contract file
and the native driver to the original implementation scope. Its owner and installed-receipt tests
exercise lease/thread/recreation rejection after terminal close.

Owner follow-up O-F2a found that extracting a bare lifecycle could discard the restricted cleanup
handle for installed targets never consumed by runtime. Both extraction paths now refuse while
the exact original registry is nonempty. The returned owner can poll unpublished target release
through the original installed Rc identity and existing driver protocol, including while runtime
recovery fences ordinary target installation. Callback panic before publication and consuming
Drop at the initial barrier have dedicated regressions. Runtime-owned Windows and quarantines
remain eligible for existing consuming teardown; no recovery-fenced missing lookup certifies
registry emptiness or target release.

Strict parent compilation exposed large error variants, complex return types, an incomplete
const-generic capture list, and a test `expect_err` requiring Debug on the successful owner.
Corrections box returned custody, name the private constructor result and test-only signatures,
capture `N`, and inspect the test error without imposing a new Debug implementation. Failed
commands remain distinct from later results. None of these corrections weakens the lifecycle,
release, rebind, or existing test assertions.

The first focused runtime attempt ran 44 of 70 selected tests: 42 passed and two failed; fail-fast
left 26 selected cases unexecuted. Both failures were newly authored test premises. The callback
panic regression tried to bind a target already bound by `PendingNativeRenderBootstrap`; its
repeated bind was removed while retaining the real pending/ack/drop assertions. The typed
bootstrap-panic handback regression incorrectly expected clean `Exited`; it now requires exact
`ExitedWithFailure`, `RuntimeRecovery(UiPlacementWorkFailed)`, and zero runtime-tracked unknown
targets. That zero says nothing about the explicitly returned external bootstrap failure's
unknown target. Both corrected cases pass in the isolated two-test rerun. No production source
changed for these corrections, and the original failed output and before/after source receipts
remain distinct. The complete no-fail-fast owner/render run is recorded separately below.

That first complete run executed all 140 tests: 139 passed and the maximum-eight-concrete-root
case aborted with stack overflow. LLDB stops inside the recursive UI static-family preparation;
the retained executable's three non-inlined preparation frames reserve `0x81240`, `0x8e5a0`,
and `0x9b900` bytes plus saved registers and callers. This is an observed default-test-stack failure,
not evidence of unbounded recursion or a measured cross-platform stack budget. The earlier
public eight-Window fixture only compiled construction of a Spec and did not execute this path.

The parent correction stores each concrete prepared UI sibling in a `Box` within the private
static family. It preserves the same `V`, root restorer, runtime candidate, product, cleanup guard,
publication ordering, and existing abort/forward-recovery operations. The public family syntax,
maximum-eight test body and stack configuration are unchanged. This adds one transient heap
allocation per prepared static initial Window, including the single-Window case; no update-loop
or release-performance benefit is claimed. The UI publication owner file is the necessary added
scope. The existing failed binary/backtrace/prologues and the exact small source patch are
retained; its executable and independent review results are attributed below.

With that correction, the unchanged maximum-eight case passes publication and frame assertions
on the default stack, then fails during simultaneous pending closes. A source-line LLDB breakpoint
confirms the actual renderer timeout branch. Optimized debug information cannot expose the local
`now` value; that diagnostic command exits 1, not a passing test. The port's shared synthetic clock
advances once for every sibling poll, allowing the other seven targets to exhaust an early target's
eight-tick release grace before its next real completion poll.

The parent correction moves that existing deterministic counter into each exact native target.
Unpublished cleanup, normal retirement and rebind advance only the addressed target; transfer into
runtime, quarantine or terminal handback keeps its counter. Configured grace and existing timeout/
acknowledgement checks remain unchanged. The unused shared-port clock accessors are removed.
Maximum-eight close assertions now also reject exit directives and recovery while draining every
original target. This is poll-opportunity budgeting, not measured wall time or complete native
deadline scheduling. The earlier close failure and debugger output remain immutable.

Independent budget review also records an inherited liveness gap: continuous release-start
rejection keeps the original ticket but does not enter the coordinator's timeout poll. This
correction neither refreshes that ticket nor closes that branch's outer deadline. Complete native
deadline/wake scheduling remains required before U15b acceptance. The four focused post-correction
tests pass, including maximum-eight close/final exit and a real non-cooperative release timeout;
those passes do not certify that continuous start-rejection branch or wall-clock latency.

## Parent validation receipt

All Cargo operations use Rust 1.92, `--locked --offline`, one build job, the existing repository
`target`, and at most two nextest test workers. No stack-size override is set. This is correctness
validation in the repository's optimized development/test profile, not the frozen U26 release-cost
campaign.

- The final complete `fret-ui` + `fret-host-winit` + `fret-render` default run passes 1,902 tests;
  one pre-existing manual retained-kernel layout test stays ignored. Both 20,000-node small-stack
  cases pass. All 29 native lifecycle-application cases pass, including the eight distinct roots,
  exact per-member barrier/receipts, actual committed-result misclassification, pending rebind,
  queued-tail cancellation, callback panic before/after publication, and consuming owner handback.
- The migrated internal probe's default suite passes 15 tests with six pre-existing manual skips.
- The facade plus heap-feature probe run passes 144 tests with seven pre-existing manual skips.
  Its public Spec/TestApp behavior and old migration suites retain their existing scope; passing
  those suites does not establish facade isolation. Both default and heap-consumer strict
  all-target Clippy profiles and the whole-workspace format check pass.
- Four focused release tests pass: default-stack eight concrete roots through close/final exit;
  the heterogeneous all-target barrier and exact receipt routing; unpublished-registry handback
  after callback panic; and typed bootstrap failure preserving its runtime first fault at exit.
  Release compilation retains six pre-existing unused-variable warnings in unchanged UI files;
  the strict lint results above apply to the development profiles, not a strict release lint run.
- Both required-adapter authored offscreen modes pass on Apple M4 / Metal with system fonts and
  released-blob caching disabled. Separate Devices and one shared Device/Queue retain real
  text/chrome/overlay pixels, 1x/2x metrics, same-ID text isolation, B pixels after A renderer
  destruction, exact release and final exit. These tests use the existing native port/driver and
  homogeneous initial path; the heterogeneous static owner is covered by the mock contract
  suite. This is not actual OS-surface/static-family GPU acceptance.

The final correctness source receipt covers 26 explicitly named files: changed Rust owners and
callers, unchanged release/lifecycle context and mock backend, manifests, lockfile and toolchain.
Every file matches after the full UI/native/render run. This is scoped local source custody,
not an exhaustive third-party/tool input attestation or performance tuple. Source snapshots,
initial compiler/test failures, debugger output, reviews and raw validation commands remain
separate. Only the parent ran executable validation; each independent Codex report is source-only.

The console preflight at `2026-10-31T09:37:08Z` reports a locked session. No OS surface operation is
attempted in this unit. The migrated harness-false hidden-Window smoke is compiled, but its actual
display/resize/rebind/timeout run remains open. Offscreen required-adapter evidence, if recorded,
does not close that native display gate. No full-workspace test, new public native authoring,
packaged journey, supervision, complete memory measurement or U26/U29 acceptance follows here.

## Retained artifacts

`evidence/u15b-native-static-batch-2026-10-31/raw-validation.zip` retains original/corrected source
snapshots, 26-file correctness receipts, all command argv and raw streams, four focused follow-up
reviews, earlier implementation/finding handoffs, debugger/backtrace/prologue evidence, and the
explicit final write set. `archive-integrity.json` checks every entry against its original bytes.
The original and intermediate failing executable copies remain local and are excluded from the
repository archive; their identities and limitations are retained. No historical failed verdict
or source freeze is replaced by a later passing run.

## Main-branch integration

The reviewed source commit `844b2e8981` is integrated as `efb5ca6262` on
`refactor/fret-vnext-architecture`. The sole alignment-document conflict is resolved by taking
only the candidate ADR 0338/0344 rows and preserving every other main-branch byte, including the
newer ADR 0345 NodeStore disposition. All 26 named correctness inputs match the reviewed source;
all five intervening nonoverlapping files remain byte-identical to `691340ce4d`.

The integrated host plus default probe suite passes 129 tests with seven pre-existing manual
skips, including the newer observer-disabled CPU behavior regression. Integrated strict all-target
Clippy also passes. These are additional correctness gates, not new performance measurements.
`evidence/u15b-native-static-batch-2026-10-31/integration-validation.zip` retains conflict resolution,
source custody and raw integrated commands; `integration-integrity.json` checks every entry.
The original 181-entry implementation archive remains unchanged.
