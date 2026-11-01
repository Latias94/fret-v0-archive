# U26 connected managed-validation contract

Date: 2026-11-02. Source base: `366f1309a1ce6d8d1c8cadd791ed3fea782dab26`.
Status: bounded test-only workload implemented; native integration remains open. U26 through U29
remain open. The original prospective text and its identity are preserved in the raw receipt.

The connected U29 workbench requires asynchronous validation. The current probe has dense
results, independent edits, text, overlay and lifecycle controls, but no View-initiated Task
journey. Its native lifecycle currently starts without execution ports; TestApp binds them.
Do not infer native async support from Task owner tests or fix this by running completion
callbacks synchronously in a listener.

## Workload and ownership

Add one internal connected validation root using the existing Workbench as a retained child
and an actual runtime-owned Entity Task for validation. Keep the old workloads and their
input/cost tuples unchanged. Concrete View state owns the Task handle, input generation and
visible status; observation cells never supply authoritative authoring results. Start/cancel
through actual typed UI activation. Validate a captured input value in the actual future and
commit its typed result at a runtime boundary. A newer generation or canceled handle must not
publish a stale result. Dropping the root/Task must release the pending future, with no result
callback after owner teardown.

The structural root retains separate controls and Workbench Entities. Child Entity allocation
resolves the App/Extension lifetime domain, so this fixture separately awaits controls capture
destruction after Window Closed; neither that Window receipt nor the payload count substitutes
for the independent successful executor drain.

Use the existing `UpdateCx::task`, runtime completion/admission/cancellation, shared lifecycle,
and existing `fret-executor::TokioSpawner` for real Send-future execution. Do not copy TestApp's
executor, build a second Task registry, introduce a compatibility host/prelude or put Tokio
in portable runtime/UI. A finite fixture-owned completion gate may make cancel/late-result
ordering deterministic; it is not a user-facing product control or a synthesized result.
The worker computes the result from its captured payload only after that gate admits progress.

Execution-adapter scope must remain explicit. First prove callback and GPU correctness with
bound process-lifetime ports; no test-local dispatcher or offscreen pass certifies the native
event-loop/proxy integration. Reuse an existing production dispatcher if its ownership fits;
otherwise stop and describe the missing host seam before adding a scheduler. The ordinary
native probe and facade must not silently gain old bootstrap or private TestApp machinery.

## Required evidence

Exercise actual input → Task start → Pending output → worker result → accepted runtime
callback → invalidation → republished output. Keep dense Workbench content visible and prove
an independent panel edit survives. Exercise cancellation while the future is pending, a
superseding request, and close with pending work. Require exactly one accepted completion for
the final request and zero canceled/late callbacks; observe future/captured-payload drop and
terminal Task/driver release before claiming quiescence.

CPU lifecycle controls use the real publication/layout/input path with an injected backend.
A separately ignored required-M4/Metal control must use actual GPU submission/completed
readback, visible text/status and preserved dense content with an independent pixel oracle.
Close/final exit use the same lifecycle and exact renderer/text cleanup. Missing adapter is
a failure for that manual control, never a green skip. No OS Window is admitted under the
currently locked console; no wake/unlock/caffeinate or session intervention.

Freeze expected action/result order and scalar counters before execution. Run focused owner
regressions and affected default/feature probe suites, strict Clippy and cargo fmt with
Rust 1.92, locked/offline after the minimal dependency-edge lock update, one Cargo job and the
shared target. Keep actual source, commands, failures and executor/resource limits. Do not
invent an async cost baseline, CPU/GPU latency or complete memory/queue proof from correctness.
Final native integration, full workload release measurements, packaging/cold authors and the
U15a admission proposal remain separate; this unit grants no exception to the existing gate.
