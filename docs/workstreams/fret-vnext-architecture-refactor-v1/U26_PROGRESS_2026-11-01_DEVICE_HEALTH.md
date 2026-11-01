# U26: reported Device health and the existing recovery owner

Date: 2026-11-01. Base: `bc5bbfc57c74fb8e74da6a4e4302fe86976a1935`.
Status: focused custody RED/GREEN, complete affected owner/consumer and required M4/Metal
hardware and strict lint/format checks PASS. Independent source follow-up and final byte custody
PASS. The raw archive is sealed with per-entry byte/hash verification.
U26-U29 remain open.

The context now installs a single loss callback immediately after each successful Device request.
Context clones share a first-reason-sticky atomic observation; the callback captures only that
observation, not a Device, Queue, UI, target, or lifecycle. Private Arc identity anchors reject
unsupported Device or Queue allocation replacement. The raw handles remain available through
their shared allocations; existing consumers that need an independent raw handle copy use
as_ref().clone(). An empty observation and successful nonblocking poll report only the checked boundary; neither proves physical health or eliminates a concurrent fault.

The required backend health hook uses the existing error classifier. The coordinator authenticates
a presentation ticket before checking health, and checks while it still owns the pending prepared
frame, surface and lease. Fatal errors and panics quarantine that custody without discard, release
acknowledgment, or a false zero. Late consumed Wgpu prepared custody is retained at the process
boundary if a subsequent check fails. Original cleanup services remain available; image upload
admission rejects reported loss while image/SVG/text disposal keeps the original namespace.

The native frame port checks before the input turn and queue removal, before normal republication,
and before layout/paint/render/presentation. Direct lifecycle dispatch and republication classify Fatal
separately from reversible rejection and request sticky, exact Window/publication/phase recovery.
The existing ApplicationLifecycle remains the only owner. This selects ADR 0338's quarantine and
native restart handoff; it does not add in-process Device/Renderer family reconstruction.

The two required Wgpu hardware tests complete actual startup work before intentional destroy,
observe its real Destroyed callback within a deadline, verify shared typed Fatal loss and original
resource disposal, and reject independent Device or Queue replacement. The separate lifecycle test
first completes two real text UI readbacks, destroys their shared Device, retains the next two input
events before dispatch, and consumes recovery from the same ApplicationLifecycle. Its expected
handoff is RetainedAtProcessBoundary with the exact Dispatch failure and honest blocked custody.
The executed result has one blocked Window and final release acknowledgments [0,1]: A stays
quarantined, while B completes its own offscreen texture cleanup. This is not a family-wide zero
acknowledgment claim.

Intentional Device::destroy is not an uncontrolled physical reset. The direct lifecycle fixture
does not execute the native ApplicationHandler returned-owner slot, a supervisor restart, or a
replacement child's first frame. Callback latency/races, idle wake, native OS surfaces and default
bootstrap rebind remain separate obligations. No release-cost, full allocation/copy/live-set or
complete U26-U29 verdict follows. Historical opt-level=0 eight-root stack failure and inherited
fourteen-category workstream surface debt remain open.

## Identity failure and correction

Initial hardware04 passes the real destruction/cleanup case but fails the distinct-device fixture
precondition: independent Instance requests produce raw Device and Queue values that compare equal.
Pinned wgpu 29.0.0 delegates native equality to registry-local IDs. Candidate v2 removes that invalid
fixture assumption, keeps original production unchanged, and prints both equality observations.
Hardware04b then reaches the actual substitution and fails because check_health incorrectly returns
Ok. Both original failures remain retained.

Candidate v3 stores Device and Queue in shared Arc allocations and authenticates them against
private original Arc anchors. Clones preserve those allocations and the one callback. No backend
HAL access, unsafe representation inspection, process-global identity table, extra GPU owner or
compatibility facade is introduced. The same independent-instance raw equality still reports true,
but both substituted handles now return DeviceIdentityChanged/Fatal. Hardware04c passes both cases;
05b repeats the actual same-lifecycle destroyed-device handoff successfully. Infallible constructors
explicitly panic before Renderer allocation on rejected admission; a fallible typed startup API is
not added in this slice. The minimal Windows-only legacy raw-copy adaptation is source-reviewed;
it is not a Windows compile or runtime claim.

Parent source inspection also narrows the outer target-access error match: reversible Protocol
errors remain rejected, and existing runtime/panic recovery keeps its original reason. Only an
actual Fatal health error requests the new exact backend-health reason. The current publication
guard already excludes pending presentation, retirement and pending Extension operations, so no
reachable original defect or runtime RED is claimed for that classification cleanup. A proposed
extra test remains an unexecuted raw draft and is excluded from acceptance counts.

## Review corrections and remaining initial-publication gap

The independent source review confirms two custody defects in the initial candidate. F1: a Wgpu
late-loss path deliberately retains an acquired surface, but ordinary bind rejection returned its
lease and the native host aborted it, allowing target disposal before the retained surface. Fatal
creation now quarantines the original lease and returns BackendFatal/BindFatal with coordinates,
recovery action and error; neither native bind path receives an abortable lease. Reversible
creation errors continue to return a lease only when no surface/raw-target custody survives.

F2: consuming present lost its ticket on Transient/Rebind health failure while leaving the pending
frame inaccessible. Nonfatal health now authorizes the existing exact-frame discard before returning
the original error. Transient can admit a later frame, and Rebind can enter real release/ack/rebind.
Fatal/panic still retains the pending frame, surface and lease. In11, the original bind/present
bodies yield six PASS/three FAIL; native12 yields two FAIL. New enum shapes remain only to compile
the regression tests, so this is an explicit original-behavior extraction rather than an unmodified
old candidate. After a guarded byte check restores the complete fixed file, the same assertions
pass all nine coordinator13 and two direct/async native-bind14 tests. The saved source, exact
mutation/restoration hashes and both original streams remain retained. Final owners15 pass 1,318
(38 render, 1,095 Runtime, 185 native host) with no skips; broad owners06 remain pre-review evidence.

The review also identifies an explicit remaining gap: an already bound pending target can perform
its first CPU authoring/commit after loss is reported but before the lifecycle records recovery.
This initial path does not borrow GPU UI services, so it is not evidence of a first-publication GPU
upload. The current slice guards normal input, republication and layout/frame work; it does not
claim initial CPU publication admission. Early initial-target/publication health and typed sticky
startup disposition remain a U26 follow-up. ADR wording and TODO preserve that boundary rather than
using the later guarded first frame as proof. No fake publication ID or second lifecycle is added.

The outer ManuallyDrop guards retain successful resources returned to the adapter. They cannot
protect custody that a consuming Wgpu callee destroys internally before returning Error or panic.
This remaining concurrent-fault boundary is not an all-destruction atomicity guarantee. The F1
lease correction applies whenever the adapter itself has chosen retention; internal limitations
do not excuse releasing the target underneath that retained resource.

## Executed validation

| Check | Outcome |
| --- | --- |
| Coordinator01 | Five mock custody/identity/Transient/panic/cleanup tests PASS |
| Native host02 | Five early-admission/direct-dispatch/publication/render/cleanup tests PASS |
| Wgpu shared reason03 | One pure first-reason-sticky unit test PASS |
| Initial hardware04 | One PASS/one fixture-precondition FAIL, retained |
| Original admission04b | Actual replacement incorrectly accepted; FAIL retained |
| Strong identity04c | Two required M4/Metal hardware tests PASS |
| Same-lifecycle05 and05b | One required M4/Metal journey PASS per candidate |
| Complete renderer07 | 275 PASS/two manual hardware skips |
| Original custody11/12 | Coordinator six PASS/three FAIL; native two FAIL, retained |
| Fixed custody13/14 | Nine coordinator and two direct/async native-bind tests PASS |
| Final Render/Runtime/native15 | 1,318 PASS/no skips (38/1,095/185) |
| Complete heap/plain facade-probe16/17 | 122 PASS/eighteen manual skips each |
| Complete renderer18 | 275 PASS/two manual hardware skips |
| Final required fonts/native-manifest19 | Fourteen PASS/forty unselected |
| Final Wgpu destroy/identity20 | Two PASS/275 unselected |
| First strict lint21/22 | Both FAIL on one new test-only range loop; retained |
| Strict lint35/36, format37 and final test-source GPU38 | Both plain and heap/diagnostics all-target lint PASS; format PASS; one actual GPU journey PASS |

The focused independent Codex follow-up closes F1/F2 in captured source and leaves the initial
CPU publication gap explicitly open. It does not attest runtime PASS. Parent finite custody24/39
checks all 1,141 named inputs, 26 Rust deltas, 176 exact source-version snapshots and 80 unique
recorded review versions across 65 paths. V7 changes only an equivalent two-line test loop after
the original lint21/22 failure; source review confirms unchanged assertions/production and GPU38
repeats the journey. Layering40, topology41, own-base surface42, retained-state44, ADR45,
workstream46, skills47, teaching48 and whitespace49 pass. The inherited surface43 stays FAIL in
the same fourteen categories. All 49 original commands are terminal and keep argv, controlled
environment, streams and exit code. No policy/toolchain/dependency/font budget changes occur.
A full UI rerun is not claimed: its production source is unchanged here, and the earlier complete
UI default/diagnostics 1,818 results remain historical at their own exact scope. The resource-only
NativeResourceBackend fixture keeps its explicit always-ready mock health; it is not evidence that
all GPU service wrappers forward health. Only the real submission wrappers are claimed to forward.

The [raw receipt](evidence/u26-device-health-2026-11-01/README.md) retains complete identities,
commands and original failures. The sealed ZIP contains 519 entries/3,268,018 bytes,
SHA-256 `d08eeb39d3ed56d6afc0873e89627d0afe5c549ccb465b20ea289c924e4d553c`. CRC and every
content entry's bytes/SHA-256 match its embedded manifest. Four packaging-only checks beside it
pass own-base policy, ADR graph, workstream state and whitespace. Polling admission adds work at
the checked boundaries; its net overhead has not been measured. Every later cost comparison must freeze the
new exact source/observer tuple. These correctness results cannot supply the release sampling,
five pairs, display target, allocator/copy attribution or full live-set budgets required by U26.
