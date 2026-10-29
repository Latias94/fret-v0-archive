# U26 input accounting and steady scenarios — 2026-10-29

Status: Internal probe behavior implemented; actual-GPU export and campaign admission remain open.

Authority: [U26](../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md#u26-establish-the-actual-gpu-workbench-and-cost-baseline)
and the [draft measurement protocol](evidence/U26_MEASUREMENT_PROTOCOL_V1.md).

## Ownership and behavior

The input-stamp fix in `4d275aa8ab` first prevented extra redraws from repeating a click latency.
The probe now replaces that pending clock/revision pair with one request ledger in
`apps/fret-vnext-render-probe/src/report/inputs.rs`. The ledger is internal process observation;
no runtime, retained publication, renderer policy or public authoring API changes.

Schema 3 records frame phase, role and request ID, plus a request outcome ledger. Setup, warmup,
measured requests and resize bind to their corresponding presentation and completion callback.
Extra redraws remain raw frames without input latency. Discarding a rendered frame leaves the
request pending. Resize requires both newer metrics and the exact requested physical size before
it can consume the request. An older-size extra frame cannot complete the resize journey.

The script admits its next request only after the previous request and every presented frame have
completed. It performs no coalescing. A failed process finalizes unpresented/in-flight requests as
dropped; the probe's overall deadline instead marks them timed out. Both retain any known frame
ID and fail the run. Completed, dropped and timed-out counts retain the admitted denominator.
The measured deadline count compares completed input-to-GPU observations, truncated to integer
microseconds, with 8,333 microseconds; it includes the existing 1 ms polling cadence and scheduling.
The raw ledger remains the source for subsequent distribution analysis. It does not infer scanout.

`--scenario local-edit` remains the default. `unchanged-present` requests a fresh frame without
mutating state; `pointer-only` queues fixed mouse movement over the static rows. All three retain
the same startup, child creation, resize and close. `--warmup` and `--frames` now name completed
steady requests in the receipt; they are not a slice of every OS redraw. Each completed request has
its own completed rendered frame, satisfying the rendered-warmup accounting for these serial paths.
The mounted row count still differs from the mounted physical element count.

## Verification

The new first-frame export assertion failed before implementation: `phase` was null rather than
`startup`. Existing extra-redraw, older-presentation, out-of-order completion, resize and close
proofs were updated at the same report boundary. Ledger proofs cover phase denominators, matching
and duplicate completion, and dropped/timed-out requests before and after presentation. The existing
workload lifecycle proof now drives unchanged and pointer-only frames through real UI/layout/paint
with its injected backend, preserving both Entity revision and root/child authoring counts.

The first combined run exposed two test fixtures missing the now-required presentation observation;
both fixtures were corrected to model the backend's actual present path. The subsequent host/probe
run passed 91 tests. Strict all-target probe Clippy passed before those two test-only corrections.
The six-lens Codex review completed with no primary findings. Its two advisory test gaps were
addressed in the existing proofs: correct-size/stale-revision resize now isolates the revision
guard, and unchanged/pointer frames assert actual input dispatch progress. The final receipt's
input-source description also names explicit redraw/resize requests. Subsequent validation and
the immutable raw bundle retain the exact source and results; the review did not execute a GPU run.

After those follow-ups, host/probe again passed 91 tests and strict all-target probe Clippy passed.
The [immutable validation bundle](evidence/u26-input-accounting-validation-2026-10-29/README.md)
archives the input-stamp fix, schema 3 proofs, failures, final checks and review receipts against
implementation source `74d04f290f`.

## Remaining gates

The display session was still locked during implementation. No repeated drawable-acquisition
attempt or successful GPU result is inferred from these tests. Actual schema 3 export, equivalent
diagnostics-on/off runs, all other workload rows, complete allocator/copy/live-set observations,
font/source/profile tuple, frozen paired sampling and cold-author gates remain open. This slice
does not close U26, implement ADR 0345's target products, or establish a U29 decision.

## Subsequent actual-GPU observation — 2026-10-30

After a fresh console observation reported the display unlocked and active, all three scenarios
ran through actual wgpu in both diagnostic modes. The [six-run evidence](evidence/u26-schema3-gpu-2026-10-30/README.md)
contains schema 3 exports, exact request/frame joins, extra redraws, resize and acknowledged close.
This supplies the actual-export evidence for that recorded tuple without changing the earlier
locked-display attempts. The development profile, short samples and dirty unrelated facade/lock
state are explicit; full protocol admission and every other workload/memory gate remain open.
