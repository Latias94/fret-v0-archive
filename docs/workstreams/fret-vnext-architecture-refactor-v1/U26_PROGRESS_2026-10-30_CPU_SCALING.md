# U26 injected-backend structural scaling — 2026-10-30

Status: Executed structural and Rust heap evidence; actual-GPU and release timing campaign remain open.

## Workload and observations

The probe's existing UI lifecycle regression is now a shared test helper, with an explicitly
ignored manual scale test at 100/1,000/10,000 requested rows. Production workload content and
version 2 remain unchanged. Each scale executes startup, child creation, one local child edit,
two all-dirty changes, unchanged/pointer frames, Window close and explicit final exit. Input is
queued through `NativeLifecycleFrameDriver`; costs are read after actual publication/layout/paint
using that driver's frame sequence. The backend is injected and its text/resource services are
null. Initial batch publication remains outside the cost API and is reported as unavailable.

One profiled test completed all three scales and every final-exit assertion. Results for the
single local child edit at each scale were:

| Requested rows | Actual mounted records | Root / child render calls | Frame records written | Layout / paint calls | Inventory calls / incomplete |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 408 | 1 / 1 | 408 | 408 / 408 | 4 / 4 |
| 1,000 | 4,008 | 1 / 1 | 4,008 | 4,008 / 4,008 | 4 / 4 |
| 10,000 | 40,008 | 1 / 1 | 40,008 | 40,008 / 40,008 | 4 / 4 |

These are real operation counters, not a row-to-element estimate. Local edit used the counted
full-root fallback at every scale, with one completed retirement and no pending/failed retirement.
Unchanged and pointer frames authored no View and wrote no new records. Every named inventory
node/record visit count was zero even though the inventory was incomplete, so early/nested work
cannot be inferred from those four visit counters. Source inspection identifies the default
layout Theme/font legacy-global observations as a concrete candidate: nonempty legacy observation
indexes fail the retained-tree predicate before its node loop. The exact first failing field was
not exported by this run and requires a focused characterization before changing admission.

The corrected continuous DHAT run recorded 62,925,032 / 587,402,035 / 6,916,518,209 cumulative
allocated bytes within the respective cycles. These include startup, every exercised update,
close/final-exit, observation storage and standard reallocation accounting; they are not per-edit
or exclusive framework bytes. The exact profile-wide byte peak reached 867,763,109 bytes across
all three scales. Fixed visible bounds do not make this a virtualization campaign or establish
that every mounted row was visible.

Final cycle snapshots retained 17,181 / 24,629 / 32,077 bytes. The last two increments were each
7,448 bytes / one block; the standard heap stack records associate three retained allocations
totalling 22,344 bytes with the test's result-vector construction. Residuals are preserved, not
subtracted. The shared profile and one pass per scale cannot establish steady-state memory,
per-owner budgets, independent scale peaks, native/GPU memory, RSS, timings or a leak verdict.

## Failed measurement boundary and correction

The first trial exited zero on structural assertions but closed only the Window before allowing
`ApplicationLifecycle::drop`. That destructor deliberately retains connected runtime state unless
the consuming final-exit transaction has removed port, authority and Application custody. Its
after-snapshots therefore retained three runtimes; the former scope description was wrong.
The independent source review initially missed this custom Drop behavior. Its original report
and explicit correction are both retained.

The helper now requires `begin_final_exit`, at most 32 polls, the clean `Exited` outcome and handle
drop before returning. A retained/failed terminal outcome or exhausted poll bound fails the test.
One corrected full profiled run passed. The original source, raw output and heap remain immutable
as a rejected teardown boundary; they are not relabeled as completed runtime retirement or used
to manufacture the corrected numbers by subtraction.

## Verification and decision boundary

The ordinary regression passed 15 tests before the exit repair; the feature regression passed
15 tests after it. The single corrected manual test passed and proved all three explicit exits.
Strict default/feature all-target Clippy, format and layering pass. The manual test is deliberately
excluded from routine runs and must be selected explicitly. Both trial tuples, standard heap
profiles, source, commands and the review correction are in the
[immutable bundle](evidence/u26-cpu-scaling-2026-10-30/README.md).

This evidence strengthens the case for removing whole-Window fallback work and resolving kernel
environment ownership before adding renderer caches. It does not admit U26, authorize removing
retained-code checks, select a U27 storage representation, or establish a U29 verdict. Exact
100/1,000/10,000 mounted-element workloads, complete scene/resource/native gates and frozen
diagnostics-off release pairs remain required.
