# U26: fence reported Device loss before initial CPU publication

Date: 2026-11-01. Base: `0e83b775901e53ca1c29e690182e3b213dffbc40`.
Status: original hardware/host and nonterminal-recovery failures retained; focused terminal
owner/hardware GREEN PASS. Complete affected correctness, strict lint/format, independent source
review and final byte custody PASS. The raw archive is sealed below. U26-U29 remain open.

The prior reported-health slice checks normal input/republication/layout/frame work. Its independent
review identified an earlier gap: an already bound pending target could run its first CPU authoring
and head commit after Device loss was reported, before any guarded frame recorded recovery. Initial
publication does not borrow GPU UI services, so this was not evidence of initial GPU upload. This
slice moves admission to the existing lifecycle's initial batch transaction.

The required hidden ApplicationLifecyclePort check borrows only the exact prepared WindowTarget.
Native forwards the original backend health classifier and port code0x130f; non-GPU test ports
explicitly return Ready. There is no default healthy implementation. Runtime checks immediately
after prepare transfers the target and before scope/root allocation for that member. After staging
all members, it checks every target again before creating publication authorization or invoking
the entire publication continuation. Homogeneous and heterogeneous static families share that
transaction. No new Application, authority, prelude, phase scheduler or Device/Renderer family
rebuild is added.

Early Fatal returns the original author value and precise member TargetPreparation(Fatal0x130f),
retaining the exact target and original lease before a Window/publication exists. Late Fatal retains
its original Publication(error)/member even if existing rollback encounters secondary cleanup
failure. Sticky UiPlacementWorkFailed is the existing code-free startup recovery reason; no fake
publication ID is needed. Normal Transient uses acknowledged rollback and permits real target
re-registration/retry. A callback after the final synchronous check remains a race, not an atomic
physical-health guarantee.

## Original failures and reviewed state correction

V1 adds the required trait/explicit implementations and tests while leaving runtime admission call
sites absent. Host01 initially fails compilation because the new const-generic View capture must
include KIND. Only that test signature changes to use<KIND>. Old-host03 then executes all four
regressions and all four FAIL: original authoring ignores Fatal/Transient/panic admission.

Required M4/Metal hardware02 completes A's actual text UI frame and synchronous readback, leaves B
bound/pending, calls actual Device::destroy, and boundedly observes the real Destroyed callback.
Without any intervening normal frame guard, B's initial publication callback runs once instead of
zero. This actual RED is retained with its original source and streams. It is intentional destruction,
not an uncontrolled physical reset, native Surface or supervisor replacement experiment.

Design review D1/P2 finds pre-publication hook panic using the post-publisher unknown-state helper;
D2/P2 finds a later member's early hook panic losing its typed primary error to cleanup. The fixed
candidate keeps hook checks separate from actual publisher execution. Before the continuation runs,
publication is known None even if target custody is uncertain. Actual publisher panic retains the
existing Unknown behavior. The exact primary error/member is restored without discarding cleanup's
returned values or retained Window/root/target custody. Four private Runtime tests04 and four host
tests05 pass, covering these distinctions, heterogeneous roots, actual clean rollback/retry and
backend panic containment.

## Terminal fatal-target custody

Hardware06 passes early callback-zero, original author-value return and typed Fatal assertions but
FAILS its bounded recovery handoff: the early Fatal target was stored as Retryable, and its already
quarantined native binding can never certify release. Final exit repeatedly returns Pending. This
new executed failure remains retained; the callback guard alone is not accepted as full recovery.

Contract revision2 records a terminal private AdmissionFailed target entry. It retains the original
target plus Fatal code in the same lifecycle. Explicit release retry returns that typed admission
failure without backend calls. Final exit finishes unrelated sibling cleanup, records the genuine
failure, and returns the existing retained process-boundary outcome with the entry still owned.
It does not mint release acknowledgement, leak an invented Window coordinate, or increment a
blocked-Window count for a target whose scope was never allocated. Existing genuinely Retryable
and unknown/panicking target protocols remain unchanged. Private Runtime07 passes all five tests,
host08 passes all four, and actual M4/Metal09 passes the unchanged bounded terminal handoff.
Observed acknowledgments and target Drops are [1,0]: A completes safe original cleanup; B retains
its original target, renderer and lease. blocked_windows=0 is accurate because B has no scope.
The primary startup reason remains UiPlacementWorkFailed; the first secondary teardown diagnostic
may describe A cleanup under sticky recovery, without replacing B's exact typed Fatal error.

## Evidence boundaries

The one-member static hardware journey and ordinary/heterogeneous mock cases prove their own
initial-publication boundary. Counter-based zero continuation/render and actual absent head/state
are recorded separately; no independent source-activation fixture is claimed. Pending registry
emptiness is transfer into runtime custody, not zero live set. A's safe original offscreen cleanup
and B's retained unacknowledged target must be recorded separately. No physical reset, native OS
surface/rebind, native handler returned-owner/supervisor child, idle wake, complete allocation/copy/
live-set, frozen diagnostics-off release tuple/five pairs, or U26-U29 admission follows.

Normal-work polling and the new initial checks change the exact source/observer tuple. Their cost
is unmeasured and must enter the eventual frozen campaign. Historical opt-level=0 eight-root stack
failure and inherited fourteen-category workstream surface debt remain open. Raw sealing and final
owner/UI/consumer/hardware/strict-lint/source-review acceptance are pending.

## Execution and independent review

Independent Codex design/source review retains D1/D2 and the v3 terminal-custody P1 finding, then
closes them against final v4 bytes and the native returned-slot consumer. This is source review,
not an independent GPU replay. All eleven Rust deltas match the frozen manifest; parent finite
byte custody separately checks all1,144 named inputs and every source/read snapshot. No compiler
front-end or semantic safety resolver is added to a script.

The read-only console preflight at 2026-11-01T08:22:21Z reports locked=true. No OS surface operation
is attempted. Actual offscreen GPU completion does not change native display/surface admission.
Full Render/Runtime/native10 passes1,327 with no skips (38 render,1,100 Runtime,189 native host).
Complete UI default11 passes1,809 with one manual skip; explicit diagnostics12 passes1,818 with one
manual skip. Historical combined UI builds enabled the nine diagnostics-only tests through feature
unification; the exact name difference and all nine cfg guards are recorded, with no removed test.
Both complete consumers13/14 pass122 each with19 manual skips each. Hardware15 is rejected before
execution by duplicate --test-threads values. Corrected serial hardware30 passes all15 required
M4/Metal font/manifest cases, including both reported-loss journeys, with40 unselected. The CLI
failure and a failed pre-Cargo correction attempt remain recorded; only the duplicate option changes.
Both plain16 and heap/diagnostics17 strict all-target lint pass; format18 passes. Final document/source gates pass except inherited surface policy; the raw archive is sealed below.


A separate source-only next-cost intake identifies the broader critical path: the current native
CLI still has no versioned dynamic two-Window transfer/device-recovery script; exact physical
mounted-element scales differ from --rows, and complete owner/copy/live-set/five-pair costs remain
unadmitted. Existing offscreen correctness receipts cannot close them. The next integration must
reuse the existing lifecycle/transfer owners in one bounded versioned native receipt, including
full startup/churn/cleanup and destructive recovery outside steady percentiles, before another
round of isolated cache/proof optimization. The intake is planning evidence only, not execution.


| Parent-executed check | Outcome |
| --- | --- |
| Original host01 | Const-generic test capture compile FAIL, retained |
| Original hardware02 | Actual Destroyed followed by B authoring callback1; FAIL retained |
| Original host03 after capture fix | Four executed FAILs, retained |
| Initial owner04/host05 | Four PASS each |
| Initial guarded hardware06 | Admission assertions pass;64-poll recovery FAIL retained |
| Terminal owner07/host08 | Five Runtime/four host PASS |
| Terminal hardware09 | Same actual-GPU assertions PASS |
| Complete owners10 | 1,327 PASS/no skips |
| Complete UI11/12 | Default1,809/diagnostics1,818 PASS;one manual skip each |
| Complete consumers13/14 | Heap/plain122 PASS each;19 manual skips each |
| Hardware15 | CLI rejected before execution, retained |
| Corrected hardware30 | Fifteen required cases PASS/40 unselected |
| Strict lint16/17 and format18 | Both configurations PASS;format PASS |


Final candidate v4 preserves the exact source accepted by the independent review and all tests;
no lint-driven production or assertion changes follow. Layering20, topology21, own-base surface22,
retained-state24, ADR25, workstream26, skills27, teaching28 and whitespace29 pass. Inherited surface23
remains FAIL with the same14 categories. Final finite custody and document checks are repeated
before packaging, with raw results retained. No dependency, toolchain, policy rule or budget changes.


Final custody31 verifies all1,144 named inputs,11 final Rust deltas,42 source-version snapshots and
40 unique captured review snapshot hashes (50 checked records); every final delta matches reviewed
bytes. Layering32, topology33, own-base34, retained-state36, ADR37, workstream38, skills39,
teaching40 and whitespace41 pass. Inherited surface35 stays FAIL in the same14 categories. All41
original commands are terminal and preserve argv, controlled environment, stdout/stderr and exit
status. The [raw receipt](evidence/u26-initial-device-health-2026-11-01/README.md) preserves both
prospectively frozen contracts, original failing candidates, design/production review and final
candidate identities. The sealed ZIP contains 297 entries/2,860,717 bytes,
SHA-256 `61a627454df34711a811378b4986f822efc028b0678dc1bb354aecf7434e0b2f`. CRC and every
content entry's bytes/SHA-256 match its embedded manifest. Four packaging-only checks beside it pass own-base policy, ADR graph, workstream state
and whitespace.
