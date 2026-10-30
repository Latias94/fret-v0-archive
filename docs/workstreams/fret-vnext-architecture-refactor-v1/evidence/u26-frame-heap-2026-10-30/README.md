# U26 structural frame heap evidence

Source: `ca8f077e12c8866917401cc8d0a2ed844d85c146`.

One ignored manual test executes the unchanged version 2 workload at 100/1,000/10,000 requested
rows. The backend is injected and uses `NullRenderServices`; UI publication/layout/paint and
explicit final exit are real. Each of the seven frames per scale now carries optional process
heap snapshots before enqueue/drive and immediately after return. Local edits allocate
9,360,112 / 86,955,512 / 1,029,180,896 bytes within that boundary while root/child authoring is 0/1.

`raw-validation.zip` preserves the commands, raw receipt/output, standard DHAT profile, selected
source/configuration, executable hash and clean-source provenance, plus a scalar summary.
`manifest.json` hashes the ZIP and all 16 entries. The
[progress note](../../U26_PROGRESS_2026-10-30_FRAME_HEAP.md) states exact boundaries and limits.

This is one-pass structural/process-allocation evidence, not exclusive owner allocation, copied
bytes, a per-edit peak, actual GPU, release timing or U26/U27/U29 admission. Previous whole-cycle
profiles remain immutable and are not relabeled with the new observation format.
