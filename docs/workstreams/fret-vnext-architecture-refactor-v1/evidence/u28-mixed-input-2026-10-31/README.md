# Closed mixed-manifest offscreen validation receipt

Date: 2026-10-31. Baseline: `93da91a563005e5ba48c57f4e6c61c496b922612`.
See the [implementation, evidence and remaining gates](../../U28_PROGRESS_2026-10-31_MIXED_INPUT.md).
This accepts one bounded authoritative mixed-input renderer path. U26/U27/U28/U18a/U24a/U29
remain open; native Window-directory submission still uses FlatCompat.

`raw-validation.zip` has **111 entries / 967,303 uncompressed bytes**; archive
size **234,796 bytes**, SHA-256 `fd7c97ddb3645a21f4b6e78389d28b5cc264a59ec918dad750491227d0d7d679`. Every decompressed entry
was checked against its `manifest.json` length/hash and original bytes. Executables, target
directories and OS/GPU captures are excluded. Original external root:
`/var/folders/tg/q14b6w8d35d06hr_g4n7t8vw0000gp/T/fret-u28-closed-mixed-input-20261031-aqf8exc5`.

The archive includes the gap audit, initial implementation, independent four-finding review and
source fixes, independent final review/P2 follow-up, prepared/final exact sources, scoped patch,
all recorded command requests/env/output/exit, exact compiler-artifact identity, toolchain and
458-input before/after/post-validation custody. Six final file hashes equal the final source
review; the only post-suite cleanup directly copies two Copy pass values in the new CPU test
and is followed by its own successful runtime regression.

Original failures remain: old production's actual M4/Metal unsupported-side-table rejection;
the common absolute-mask/local-destination validator and later obsolete recorder assertion;
the overstrict global-scope guard's legal effect/clip rejection; 18 older font-dependent failures
when the fixed-font env was incorrectly imposed on the full suite; and initial strict Clippy's
two redundant Clone calls. Exact restoration of the sole temporary own-file old-production
mutation is recorded. No historical failed run is rewritten as green.

Final ordinary-font renderer unit suite: **267 passed / zero skipped**. Final fixed-font owner
gate: **five required-hardware tests passed**, Apple M4 / Metal, all five logged system-font
policies false, actual command submission/readback/poll/map/GPU-validation. The additional
new scope test contains Backdrop/FilterContent × rect/rrect four cases. The final prebuilt
binary hash is `e1a31af1b520fb7a3dbc336a20c19677110c539ec36852b6a71f568a4e10f55d`;
458 explicitly scoped source/WGSL/font/config hashes and the executable hash match before and
after its direct five-test run, and again after final validation. This is not a complete external
build-input attestation or release timing tuple.

Eight neighboring conformance binaries report **21 passed / zero skipped**; they keep their
flat-input scope and older adapter-error early returns. Those counts are not promoted to the
stronger five-test hardware guarantee. Strict all-target renderer Clippy, format, targeted
post-cleanup CPU regression, layering105, topology106, ADR, workstream5 and skills19 pass.
Full workspace and release-profile timing are not rerun or claimed.

The manifest remains authoritative with no debug content, exact order/origins, current resource
availability and required SVG raster checks. Actual target/scissor/mask stack domains preserve
legal independent clip/effect lifetime and reject malformed crossings. Source checks establish
availability, not full Window/device/producer/lifetime closure. SVG failure can follow earlier
preparation work; it is not rollback.

All GPU evidence is **offscreen**. No OS surface acquisition/native present/acknowledgement,
full mixed-resource matrix, nonempty effect campaign, producer synchronization, complete
memory/copy/live-set, net frame cost or release performance result follows. Full compact replay
and validation still run on warm frames and can add temporary allocations; no optimization
claim or U18a/U28 completion is inferred.
