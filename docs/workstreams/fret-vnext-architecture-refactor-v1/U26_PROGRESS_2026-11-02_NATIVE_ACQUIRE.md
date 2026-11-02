# U26: preserve native acquire causes before changing owner behavior

Date: 2026-11-02. Diagnostic source base: `7dba695d8ebb1b592f91fc8b4f0f9fd20938b680`.
Status: actual frozen native attempts fail before the first frame. A bounded diagnostic-only
source change passes 649 affected tests (23 manual skips), both strict lint profiles, the executable
build and completed focused source review with zero confirmed P1/P2. The new diagnostic OS
execution is pending; native idle proxy, public startup/restart and U26-U29 remain open.

The later [admitted frozen run](U26_PROGRESS_2026-11-02_NATIVE_MANAGED_RUN.md) supersedes the
pending execution status of this source checkpoint: the diagnostic tuple passes its finite native
route without an acquire error. Original failures below remain unchanged; their Other cause is
unknown. A separate successor Occluded owner is not used by that successful binary.

## Original actual executions

Fresh passive IOConsoleLocked/on-console checks admit each OS execution; no wake, unlock,
caffeinate, activation-policy edit or other session intervention is used. The managed executable
is the previously frozen 58,013,880-byte binary with SHA-256
`f189aeac7e6ed58a66de9d5444aac0d25c01f4b27356dd0446a77670fb2d4730`.
The old fixed 21-row campaign retains its distinct c12d binary and original protocol.

| Execution | Actual result |
| --- | --- |
| Managed attempt one, 01:01:56Z | Exit1 before OS entry: the prospective protocol omitted required FRET_TEXT_FONT_TRACE_ALL=1. No receipt or surface is produced. The earlier ioreg reader's dictionary/array error is retained separately; it starts no child. |
| Managed attempt two, 01:02:38Z | A new directory and prospectively corrected font environment use the identical binary, arguments, ten checkpoints and success predicate. Exit1 in 0.964s, actual M4/Metal surface1, no presented/completed frame, backend SurfaceAcquireFailed Other. |
| Old fixed21-row campaign, 01:05:30Z | Its unchanged functional protocol starts row1 local-edit100 and stops on exit1 with the same SurfaceAcquireFailed Other, surface1 and zero presented frames. The remaining twenty rows are unexecuted. |

Managed attempt two records release acknowledgement1, root destruction1, successful executor
drain, dispatcher idle, background0, script join and proxy disablement separately. It still ends
as ExitedWithFailure with runtime render recovery, not a clean lifecycle exit or completed script.
Two native redraw callbacks are not two actual backend render/acquire attempts. Its startup
publication is Committed1 while final custody is RetainedForRecovery; the composite
startup_committed=false must not be described as no initial publication. No font-resolution
trace can be inferred before successful rendering.

The earlier source-only native receipt remains historical and is superseded for execution status
by these actual failures. These runs do not prove idle proxy delivery, Task checkpoints, native
pixels, physical input, latency, memory, packaged authors or U29 acceptance. The old fixed campaign
is not replaced by the managed route or by any subsequent diagnostic executable.

## Diagnostic-only source contract

Pinned wgpu, wgpu-core and wgpu-hal are 29.0.0 in the lock; matching source paths in the frozen
binary support that attribution without claiming complete compiler provenance. An initial
diagnostic prompt suggested 30-series sources; that hypothesis is corrected, not used to justify
a dependency upgrade.

SurfaceState previously collapsed CurrentSurfaceTexture Occluded and Validation into Other.
The diagnostic change preserves them as distinct SurfaceAcquireError variants. Existing backend
classification, render recovery, rebind/device-loss priority, presentation, Window attributes,
activation, scheduling, cleanup, workload, ten checkpoints, success predicate and deadlines stay
unchanged. There is no retry, sleep or success substitution.

Behind managed-validation-native, only the managed route enables a trace with a 64-event tail and
an explicit backend-render invocation count. It observes selected Window callbacks, registration,
recovery/exit state and backend render entry/error/preparation in one sequence. Registration is
not labeled Open; prepared is not labeled presented. The backend count is not a raw-acquire count
when health admission could reject first. Feature-off compilation contains no new trace, and
ordinary routes leave it disabled even when the feature is compiled.

The next OS experiment is one prospectively recorded execution of a newly hashed diagnostic
binary after affected checks and source review. It retains the same managed arguments, three
font environment variables, internal 60/external 90-second bounds and fresh passive admission.
Its first question is whether the raw cause is Occluded or Validation. A successful new run
cannot retroactively identify old Other; a failure is retained without repetition until green.
Any later normal-drawable deferral would require a separate owner contract and tests; the
current generic Transient classification alone does not permit skipping a lifecycle failure.

## Validated source and frozen diagnostic executable

The affected renderer/native-host/probe suite passes 649 with 23 manual skips. In particular, the
existing lifecycle render-rejection regression still stops before present and requests recovery.
Managed-feature all-target strict Clippy and ordinary default-feature probe strict Clippy pass.
No source changes follow the completed focused Codex review; five primary identities bind that
review separately from execution evidence.

Build05 succeeds and its 58,063,640-byte development executable is copied off-tree with SHA-256
`14038f5f92a5e0a898776be0179dd85d2d131423b55986f096b5fa23491542ca`.
It is a new source/feature tuple, not a replacement for either old frozen binary. The build precedes
the precise source commit; each subsequent OS run must first record exact source/configuration
and post-commit source equality. Complete compiler provenance and release cost are not claimed. The
[source evidence](evidence/u26-native-acquire-diagnostic-2026-11-02/README.md) retains all original
failures, the diagnostic contract, reviews, checks and binary identity without embedding the executable.

Final workspace format, layering105, topology106, ADR supersession, five workstream states,
teaching policy, own-base surface and whitespace pass. The inherited surface comparison retains
the same14 rule/root/count messages as the independently replayed baseline in the earlier runtime
archive; it remains FAIL14/exit1. No checker, baseline, ref or budget changes admit this slice.
