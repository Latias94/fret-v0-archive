# U18a: Authored offscreen Windows on one Device and Queue

Status: Bounded test implementation with required-hardware execution, reviewed source and final
artifact custody. U26/U27/U28/U18a/U24a/U29 remain open.

Date: 2026-10-31 (Asia/Shanghai).
Source baseline: `8c07d39bb3b03c0c29690722d890c50085c51a4c`.

## Tested ownership and visible behavior

The previous authored offscreen bridge creates two independent Devices. This test-only follow-on
initializes one WgpuContext and clones its exact Device/Queue handles into two separately owned
WgpuBackend/renderer instances. Equality assertions establish the shared handles; no second device
request occurs in shared mode. Each renderer still owns its own atlas and resource namespace.
The original separate-device test keeps its existing behavior and pixel thresholds.

The new ignored required-adapter case follows real View authoring, pointer events, native lifecycle,
UI-owned complete manifests, real GPU command submission, queue completion, map/readback and
validation. Actual initial manifests contain the same `TextBlobId(1v7)` in both renderers on the
recorded Apple M4 / Metal run. The test prints both actual sets and their intersection and requires
a collision; it does not construct or rewrite resource IDs.

A authors white M glyphs and B authors pale-yellow W glyphs. Independent footprint and ink-color
witnesses supplement the original chrome/child/backdrop/overlay pixel checks. B submits new
unchanged frames after A opens an overlay, changes to 2x metrics and closes. Each B frame must
match its initial frame in every RGBA byte, metrics, target/binding coordinates and TextBlobId set.
This checks newly completed GPU work rather than rereading a saved frame.

A's actual renderer reaches zero Text blobs before the output texture is dropped and release is
acknowledged. Target Drop still requires that acknowledgement. A drop-observation field follows
the owned backend in Rust field destruction order and records only after renderer ownership is
destroyed. B's renderer is sampled through its live service port immediately before and after A
close; its Text must remain live and its release/target/renderer counts must remain zero.

After A's renderer destruction, B submits and reads back another identical unchanged frame, then
opens its own W overlay, remains at 1x, closes and reaches explicit final exit. A/B complete
four/five frames in shared mode. Both have exactly one acknowledged release, target drop and
renderer destruction. The original separate-device mode still completes four/three frames.

## Validation and evidence scope

The original and new ignored hardware tests both pass on Apple M4 / Metal with system fonts and
released-blob caching disabled. Missing hardware, ID collision, glyph resources, completion,
readback or pixel correctness fails the test. No skip-success branch or relaxed tolerance is added.

The heap-feature probe suite passes 15 tests with seven existing/manual skips; the default probe
passes 15 with six manual skips. Both strict all-target Clippy profiles pass. Parent source review
finds no must-fix in the worker's frozen bytes; parent formatting preserves the intended checks.
The original implementation and review records remain. Full workspace and unrelated owner suites
are not rerun for this test-only change.

A cached heap test artifact is selected from the successful compiler JSON receipt. Its SHA-256 is
`8c8513c520395e87a60eeda7f75d9e434bc8b067b1277772bb804ff543019e71`.
Both exact hardware tests execute successfully again directly from that binary. The executable
and all 1,145 explicitly selected source/WGSL/font/config/lock files match before and after these
two final runs. The final test-source SHA-256 is
`db100e741585a2d533495e76dcef47d31a2b66785a4dff4fd23298363fcbe96c`.
This is scoped local custody of a development test artifact, not an exhaustive external-input
attestation or frozen release performance tuple. Raw stdout retains the actual ID collision.

The present helper waits for GPU completion and readback before returning. This proves neither
in-flight retirement nor overlapping frame lifetime. The case uses textures rather than OS
surfaces and establishes no native acquisition/present/scanout acceptance. Shared GPU handles
with separate atlases do not validate a shared-atlas implementation, device loss/recovery,
producer lifetime, physical GPU-memory reclamation, complete live set or release cost budgets.
No production source or renderer/shader behavior changes in this unit.

## Repro and retained evidence

The required-hardware command is
`cargo +1.92 nextest run -p fret-vnext-render-probe --features heap-profile --locked --offline --run-ignored only --no-capture --no-fail-fast -E 'test(native_manifest_two_windows)'`
with `FRET_TEXT_SYSTEM_FONTS=0` and `FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES=0`.
Final direct executable commands, exact source bodies, compiler receipt, input/binary hashes,
review and validation outputs are retained in
`evidence/u18a-shared-device-2026-10-31/raw-validation.zip`. Its companion
`archive-integrity.json` checks every entry against its original bytes and digest.
