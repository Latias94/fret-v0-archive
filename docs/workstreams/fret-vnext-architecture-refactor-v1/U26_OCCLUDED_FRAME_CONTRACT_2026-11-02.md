# U26: explicit occluded drawable deferral

Date: 2026-11-02. Source base: `6e06161e9c5b59e3756284165738c391d6bd30ec`.
Status: prospective source contract. Original native Other failures remain unattributed. The
diagnostic frozen8511/14038 tuple later passes one admitted native run without any acquire error;
it does not use or validate this successor owner implementation.

## Assumptions and scope

| Assumption | Evidence | Confidence | Consequence if wrong |
| --- | --- | --- | --- |
| A reported Occluded acquire produces no prepared frame. | Pinned wgpu29 API/HAL and current WgpuBackend acquire-before-render path. | Confident | Reject before adding a deferral that could lose GPU custody. |
| Generic Transient remains a failure. | Existing render-rejection lifecycle regression requests recovery and never presents. | Confident | Preserve it; do not interpret all transient errors as unavailable drawables. |
| An ordinary visibility event can arrive during installation. | The native core currently rejects ordinary Installing events before Open. | Confident | Retain only exact code-free visibility facts through authenticated acceptance. |
| Native readiness needs actual evidence. | Frozen Other failures and still-locked diagnostic admission. | Confident | Do not identify old causes, promise eventual drawable readiness or claim OS acceptance. |

Only exact typed SurfaceAcquireError::Occluded receives normal deferral. Timeout, Validation,
Other and generic Transient retain failure/recovery. Lost/Outdated keep rebind; reported device
loss, classifier panic and sticky recovery retain priority. No scheduler, second runtime, facade
feature or public authoring noun is introduced. The existing frame/lifecycle/host owners retain
their responsibilities; this is a scoped amendment to ADR0338.

## Render and lifecycle result

Keep BackendFailure's existing three failure meanings. Add a render-only disposition classifier
on the existing RenderBackend, defaulting to Failure(classify_error(error)). Wgpu specializes only
the Transient plus exact acquire-Occluded pair after sampling its existing health classification.
The coordinator invokes this classifier only for render errors inside its panic boundary; it
retains the original error payload in a dedicated Occluded variant and applies ordinary failure
handling exactly once for all other dispositions. Error custody/Drop and quarantine rules remain.

Occluded creates no prepared frame, presentation ticket, pending presentation or Present activity.
It does not consume successful-preparation frame identity, mark the binding unavailable or release
the current Window/publication. Native translates only this dedicated result into a render-only
port kind, and runtime emits an Occluded render outcome only if sticky recovery is absent. An
identical numeric port code with Standard remains an error. The runtime has no render-crate edge.

NativeFramePort::render returns Prepared or Occluded rather than a bool. Prepared alone invokes
present; Occluded skips that callback and continues Completions then SafePoint. Render/present
progress and present time are zero for a deferred turn. Other phases may progress. Later-phase
failure still wins. No success/frame/completion/IME first-presentation counter is invented.

## Exact drawable wait state

The existing lifecycle frame driver owns a small per-exact-Window gate: parked after explicit
Occluded, with at most one saved real positive visibility observation. A normal maintenance turn
can still admit health/input/runtime/publication/completion/safe-point work while parked; it
does not acquire or present and spends no new render sequence. Close/release works while parked.
Fatal health admission still causes recovery.

A real Occluded(false) grants one opportunity, not readiness proof; duplicate observations coalesce.
True revokes an unused observation. A timer, input, dirty UI, ordinary self-redraw or completion
does not grant a permit. Occlusion itself requests no recurring redraw, Poll or1ms acquire chain.
Independent runtime/close wakes retain their existing directive merging.

The event-loop core retains only the latest exact visibility boolean during Installing. After
authenticated acceptance it keeps that fact until the first non-close, non-destroy event admitted
in Open. Exact registry/state revalidation precedes handoff to the composition/frame driver, and
handoff precedes that event's dispatch or frame drive. Initial redraw may already be requested;
handoff still precedes the first Open frame drive. A newer visibility observation in that event
is applied after the saved fact. CloseRequested and Destroyed clear it without invoking the hook.
Open observations use the same hook. No author input runs while Installing.
The existing accepted-install initial probe is allowed. A saved real Installing false remains one
separate opportunity: initial Occluded may request exactly one further probe, even if no later
false callback occurs. Two Occluded results exhaust that opportunity and park. With no positive
fact, or latest true, initial Occluded waits for a new real signal. It does not fabricate false,
extend a deadline or promise liveness. Clear exact state on close, rejected installation,
destruction and authorized generation replacement; stale/sibling observations cannot transfer it.

The managed diagnostic observer must distinguish this new normal disposition from actual failure
while retaining its bounded raw cause/attempt trace. Its workload, complete success predicate,
ten checkpoints, original60-second deadline and cleanup remain unchanged. This follow-on uses a
new binary/source tuple; neither old frozen campaign nor old failure is relabeled.

## Required evidence

1. Render/wgpu tests prove no ticket/prepared/present/discard on Occluded and exact release remains
   possible; ordinary errors, rebind and reported-device-loss priority retain their dispositions.
2. Runtime/frame tests prove render-only tagging, sticky-recovery priority, no Present call or
   success increment, continued completion/safe-point/close, and no acquire loop while parked.
3. Event-loop/composition tests cover Installing false handoff without a later callback, one saved
   retry, exhaustion after two Occluded results, true/no-signal waiting and exact generation cleanup.
4. Serial affected nextest, strict lint, format and boundary/ADR/workstream/surface gates plus
   focused Codex review retain original failures and exact source/configuration identities.
5. OS execution remains a separate fresh-passive-admission gate. Neither injected success nor
   this contract proves the old Other cause, actual visible readiness, pixels, latency or U26/U29.
