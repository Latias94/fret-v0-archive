# U26 actual-GPU allocation observation contract

Date: 2026-11-02. Implementation base: `c9c39599b5700b3269ff34283df58afd7a3348d9`.
Status: prospective bounded diagnostic contract, not campaign or full-memory admission.
U26 through U29 remain open. The native console is locked; this work uses existing offscreen
hardware and does not authorize session/display intervention.

## Scope and unchanged work

Reuse `native_manifest_gpu_tests/exact_mounted.rs`, its independent six literal reference frames,
three exact mounted scales, production Workbench/lifecycle, all nine original driven actions,
full-image/glyph/membership/source/work assertions, actual submission/completed readback and
close/final-exit/resource-release checks. Add only test-local optional allocation observations
and one ignored one-scale profile entry. Do not modify production publication, renderer, host,
input ordering, fonts, reference construction, GPU commands or frame count. There is no new
allocator, instrumentation feature, ownership registry, generic measurement framework or budget
waiver. Reuse the existing `heap-profile` allocator, `HeapSnapshot` and `HeapDelta` with DHAT 0.3.3.

The ordinary three-scale hardware test selects observation=false and never starts a Profiler or
calls HeapStats. The new ignored case requires both `heap-profile` and `scene-encoding-reference`,
an explicit exact scale100/1000/10000, explicit current/direct fixture selection0/1, fixed bundled
fonts and the existing required M4/Metal adapter. Missing/invalid configuration fails before
profiling. Keep source selection/setup explicit; never toggle a live Renderer. Preserve actual
seven-field route assertions and per-frame observations independently of the requested mode.

## Profile and snapshot boundaries

Create the selected Device/context and complete that scale's six independent literal renders,
readbacks and cleanup before starting the one Profiler. Start before the measured `run` constructs
its observations/signals/backend/runtime. Keep it active through initial publication, all nine
GPU-driven frames, every existing census/diagnostic/pixel assertion and receipt, Window close,
consuming final exit and function return. Capture the final cycle snapshot only after all
run-local owners have dropped. The borrowed Device/context and literal RGBA reference Vecs remain
outside and alive. This is a profile of a prepared-device workbench journey, not process startup
or a complete device-lifetime inventory.

Record before/after snapshots at actual initial publication, each existing drive, close and
final-exit boundaries. A drive starts before input packet construction or texture/metrics resize
and ends immediately after successful driver return/completed readback, before following full
projection/census/JSON construction. Preserve existing diagnostic wall clocks; observer overhead
remains real profile cost. Require monotonic cumulative counters before computing existing
deltas. Store only scalar snapshots in the original evidence records, not extra UI/Scene/GPU
owners, frames or copies. Emit additional fields only for active observations. Do not reset
statistics or label the running profile-wide maximum as an interval peak.

After the measured function returns, capture cycle totals/current/profile-wide maximum, then
drop the Profiler so the standard profile is written. Profile reading/parsing and final summary
construction occur afterward. Validate the ordinary DHAT JSON and positive allocation evidence;
keep the original file and actual output path. An assertion/panic retains the failed process
and any profile written during unwinding; it is never a successful complete-cycle result.

## Honest allocation meaning

DHAT totals are requested Rust allocation/reallocation bytes/events from the profile window,
including all process Rust threads and the existing harness, validation, diagnostics, JSON,
sentinel uploads, readback staging and retained nine-frame RGBA history. These remain gross costs;
do not subtract expected harness bytes to manufacture a production total. Per-drive boundaries
exclude following full projection/receipt work that remains included in the whole profile.
Inclusive intervals overlap and must not be summed into another total.

Already allocated context/literal/cache storage is initially untracked. DHAT ignores its later
deallocation; a reallocation during profiling imports the new allocation into the tracked family.
The pinned local allocator implementation establishes this rule. Shared driver/background work
may allocate during profiling or complete after the final snapshot. A completed GPU readback does
not prove all allocator writers quiescent, deep owner release or absence of deferred native work.
Profile-current and profile-peak values are not total process live memory, RSS, machine copies,
native allocator/Metal memory, GPU residency or exclusive current/candidate/in-flight/cache roles.
Do not require final zero or infer a leak from a remaining tracked process allocation.

## Runs, evidence and disposition

Use the same pinned source, Cargo.lock, effective feature-enabled development test executable,
fonts, adapter and diagnostic settings for both selections. Keep storage diagnostics off. Run
Cargo serially with one job/no incremental and the shared target. Each nextest invocation selects
exactly this one ignored test in its own process and one explicit scale/mode. Freeze six commands
before execution, alternating which selection runs first across scales. Each tuple has one
diagnostic sample; this is not the five-pair release timing campaign and supports no performance
or production-strategy verdict. Preserve failures and do not substitute favorable retries.

Archive base/final source, command/environment, executable hash, actual per-frame route/work/pixel
evidence, raw DHAT profiles, terminal results and finite independent review. Run the unchanged
ordinary hardware fixture for both selections, affected ordinary/combined-feature probe checks,
strict lint and formatting as appropriate. Validate the new profile with actual submitted/readback
work rather than a synthetic allocation-only example. Native functional replay, release timing,
complete memory/copy/live-role budgets and U29 remain independent unclosed gates.
