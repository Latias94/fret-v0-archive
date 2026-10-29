# U26 borrowed-node-work integration receipts

Source: `ad29aaf572`. The source tree was clean at run start; `manifest.json` records the source,
lockfile, executable, toolchain, development profile, device and commands. Raw receipts are immutable.

Diagnostics and timing-only runs each complete 14 presented/GPU-completed frames, ten local child
updates, the exact new surface size/revision, and acknowledged close. Their root/child authoring
counts agree at 12/11. All diagnostic UI samples match their native frame sequence; the timing-only
run has no detailed UI/renderer/phase sample.

In the first local update, this 100-row workload has 408 current frame records and reports 408
layout calls/kernel executions, 1,712 measurement calls/kernel executions, 408 prepaint calls,
and 408 paint calls/non-replay executions. Counts include repeated/probe calls, not unique nodes.
No count is an inferred multiplier or a claim about actual heap bytes, CPU loads, or every cache
replay record. Calls minus performed is not generally a cache-hit count.

This is development integration, not an admitted runtime campaign or a performance improvement.
The [slice report](../../U26_PROGRESS_2026-10-29_NODE_WORK.md) records validation/review limits;
[U26 measurement admission](../U26_MEASUREMENT_PROTOCOL_V1.md) and U29 remain open.
