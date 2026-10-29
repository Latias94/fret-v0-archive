# U26 allocation-tool feasibility attempt

Result: failed; no usable allocation evidence. This is neither an actual-GPU run nor a U26
baseline. Raw files are immutable; `EVALUATION.json` defines the outcome and limits.

The local `xctrace 16.0 (17F113)` installation lists the `Allocations` template. One launch-mode
attempt targeted the existing UI record-store test with ten thousand records. The command requested
a 20-second recording limit; the recorder did not finish within the separate 55-second supervisor
bound and was stopped. Its log confirms recorder startup only, not target test execution. A later
standard table-of-contents export exited 10 with `Document Missing Template Error` and produced no
TOC. A process check found no remaining matching recorder or target process.

The incomplete raw trace is preserved in `raw-trace.zip`. No private trace parser, allocator
framework or automatic retry was added. The reference desktop was locked, but the cause of the
recorder timeout remains unresolved; this attempt does not establish a lock-screen explanation.

`manifest.json` retains the exact command, executable digest and development worktree status at
start. The binary came from owned, uncommitted work at `58ebf29f82`; no later instrumentation
commit or frozen benchmark tuple is assigned to it retrospectively. Compiler-backed normal test
results are separate from this unconfirmed profiler launch.

No allocation/free event totals, live/peak bytes, allocating-thread classification or UI-owner
accounting can be inferred. Even a successful process allocation trace would not alone prove
exclusive current/candidate/retired ownership or physical copy bytes. The
[measurement protocol](../U26_MEASUREMENT_PROTOCOL_V1.md) therefore still lacks required byte/live-set
evidence. U26 and U29 remain open.
