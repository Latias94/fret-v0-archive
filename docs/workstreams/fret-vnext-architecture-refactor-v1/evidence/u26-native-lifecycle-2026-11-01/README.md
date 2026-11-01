# U26 native lifecycle implementation and validation receipt

Base: `6e9f0616ae0d099943747ed70c237f397cf4cabb`. Date:2026-11-01.
This receipt covers the versioned script implementation and CPU/affected correctness checks.
It does not record a valid native OS-surface script run or release/full-memory acceptance.

[Progress, contract and results](../../U26_PROGRESS_2026-11-01_NATIVE_LIFECYCLE.md).
The [sealed raw archive](raw-validation.zip) contains498 entries/2,268,353 bytes,
SHA-256 `fba34b9b040fce236fb4d62527c18cb549ca4f92fc68bd66f847117b69712760`.
CRC and every content entry's byte count/SHA-256 match the embedded manifest; independent archive
identity is in [archive-info.json](archive-info.json). It preserves both prospective contracts,
original compile/runtime/lint failures, source/read versions and all71 terminal validation commands.
Packaging-only validation remains beside the archive so the original ZIP is not rewritten.

Complete CPU37/A19B18 and five new dynamic host cases pass. Final full owners pass1,332, consumers
pass131 per plain/heap configuration, and15 existing required M4/Metal offscreen cases pass. Actual
wgpu device-health checks pass2. Strict lint both configurations, format and development CLI build
pass. Four invalid requests reject before output/heap creation or any native loop. Original F4
runtime RED and unchanged GREEN preserve the published-before-Accepted fault/first reason.

Final finite custody checks1,149 named current inputs,12 Rust deltas,95 source-version snapshots and
141 captured review records/53 unique hashes. This is byte custody, not a compiler front-end or
complete shader/external/binary provenance. Independent v6/v7/v8 reports retain all original findings
and close F1-F4 against final bytes; the v8 native size gate is compiled/reviewed but has no valid OS
execution here.

Both sanitized read-only desktop preflights report locked=true; no native surface is attempted.
The complete CPU37 journey uses actual owners with opaque mock targets;15 existing M4/Metal
hardware cases remain offscreen correctness evidence. Source-level approval, mock acknowledgements
and host GPU completion are separate from real OS destruction, scanout, physical reset or a
supervisor replacement child. Inherited14-category surface debt remains FAIL and unchanged.
