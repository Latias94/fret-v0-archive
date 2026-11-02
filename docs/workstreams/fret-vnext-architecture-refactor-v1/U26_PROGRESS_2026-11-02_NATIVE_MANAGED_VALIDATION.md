# U26: opt-in native managed validation

Date: 2026-11-02. Source base: `811cf06f736ead78238d6e76b33c5f34fddbdf7e`.
Status: source integration, affected native-free acceptance and bounded source review PASS.
The [later actual executions](U26_PROGRESS_2026-11-02_NATIVE_ACQUIRE.md) fail before the first
presented frame after native surface creation. A subsequent [frozen diagnostic run](U26_PROGRESS_2026-11-02_NATIVE_MANAGED_RUN.md)
passes the finite managed route; broader public/package/native acceptance remains open.
The inherited surface gate remains FAIL in 14 categories.
U26-U29 remain open.

The [prospective native contract](U26_NATIVE_MANAGED_VALIDATION_CONTRACT_2026-11-02.md)
extends the accepted [real-worker fixture](U26_PROGRESS_2026-11-02_MANAGED_VALIDATION.md)
with one explicit `--managed-validation` route behind the default-off `managed-validation-native`
feature. Existing native and destructive lifecycle handlers remain byte-identical to the base.
The new route rejects explicit old scenario, rows/scale, frame/warmup, direct-reference and heap
selectors, requires bundled fonts, and validates feature support before reaching an OS constructor.
Old defaults do not become implicit inputs to its fixed ten-checkpoint script.

The route constructs one real Tokio worker outside the consuming event loop, binds the existing
TokioSpawner and shared probe Dispatcher before UI attachment, and retains the same concrete
controls/Workbench Views. It does not transplant a test executor, create a second Task registry,
expose mutable Application or add a generic host scheduler. The native notification guard owns only
the winit proxy; it has no cycle back to dispatcher or author state.

Portable typed input explicitly requests each ordinary frame. The final result path first waits
for request three's Pending frame to present and complete on the GPU, then enters AwaitIdle.
That phase preserves owner Yielded/Poll, pending main work and earlier deadlines. A complete idle
host turn arms the worker gate release and enters AwaitResult. AwaitResult has only the overall
timeout: no millisecond heartbeat, GPU polling, repeated frame request or ordinary idle runtime
poll may hide missing proxy delivery. The proxy boundary must observe the actual worker result
before the first typed callback, accept it once on the UI thread, resolve the current binding and
request the ordinary result redraw. Unrelated work or early callbacks fail that finite proof.

Closing keeps the fourth gate closed after Window/root release while independently awaiting the
App-domain controls capture's cancellation/destruction. Lifecycle final exit, successful Tokio
drain, script-thread join, dispatcher/background quiescence and notification disablement retain
separate receipts. Failures retain original custody and receive no clean acknowledgment. The
post-loop cleanup has an explicit five-second budget and uses existing coordinators with a real
thread-unpark Waker. A retained runtime is decided before fallible evidence I/O.

## Source review and execution boundaries

The first formatted candidate passes eleven focused native-free controls, ordinary native build,
strict all-target combined lint, default consumers145 and native/combined consumers150. Existing
current/direct M4-Metal literal controls pass with the new feature enabled. These are build,
unit and offscreen results; no native OS surface or idle proxy delivery is certified.

Parent source inspection first preserves actual attachment and native-constructor rejection
causes before retaining rejected custody. The subsequent independent review finds two P2 issues:
the startup handback still omits typed Uncalled/publication errors, and a pending-only maintenance
wake can request an unnecessary redraw. Finalization now stores closed startup diagnostics
separately without replacing the first failure or formatting/dropping author values. A focused
control verifies reading diagnostics preserves continuation custody. The generic maintenance
redraw branch is removed; input and accepted result retain their explicit redraw boundaries.
The original source, review and result identities remain separate from those fixes.

Final focused17 passes twelve controls, build18 and strict all-target combined lint19 pass, and
the final complete combined suite20 passes 151 tests with 24 manual skips. Earlier default145,
offscreen current/direct07/08 and layering/topology10/11 retain their exact selected-source scope:
the final changes affect only the opt-in native handler's diagnostics and non-result redraw branch.
They do not change the default compilation path, GPU fixture, workload or dispatcher behavior.
Final format21 and own-base policy22 are checked separately after documentation updates.
Both pass. Frozen inherited policy23 retains the same 14 violations; debt, ADR graph, workstream,
skills, teaching and whitespace24-29 pass without checker/rule/baseline changes.

Final independent Codex review resolves both P2 findings without changing the success predicate,
terminal receipts, idle proof or pixel/counter expectations. Six primary input hashes and the
reported bounded supporting reads are verified separately by the parent. Reviewers do not read
execution logs or certify tests. This finite inventory does not prove all dependency/shader/binary
provenance. Rust 1.92, locked/offline, one build job, disabled incremental and the shared target are
used; the same fret-ui test/dev debug-symbol override remains explicit.

Fresh passive preflight at `2026-11-01T22:46:59Z` observes locked=true and on-console=true:
native admission is false. No OS child, Window/surface attempt, wake/unlock/caffeinate or session
intervention occurs. The prepared route is not a successful native execution receipt. Existing
offscreen literal pixels are its separate rendering evidence, not native screenshot comparison.
Physical input, arbitrary multi-Window async scheduling, live OS candidate/IME, complete memory,
release latency/cost, packaged consumers and the frozen old native campaign remain open. The
U15a proposal and separate uncommitted migration candidate are unchanged.
The final passive repeat at `2026-11-01T22:55:34Z` observes the same locked/on-console state and
again admits no OS attempt.

The build18 executable is copied to a separate temporary location with SHA-256
`f189aeac7e6ed58a66de9d5444aac0d25c01f4b27356dd0446a77670fb2d4730`.
Its prospective run protocol requires a new output directory and fresh passive admission, keeps
the ten logical checkpoints separate from compositor redraws, and preserves the old fixed-native
campaign as a different executable/protocol. At this checkpoint the binary is built, not
OS-executed. Its 58,013,880
bytes remain off-tree; the [raw receipt](evidence/u26-native-managed-validation-2026-11-02/README.md)
archives identities, commands, review revisions and admission facts without embedding that binary.
