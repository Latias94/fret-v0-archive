# Authored native manifest offscreen GPU receipt

Date: 2026-10-31. Source baseline: `b8e3141295b66e3c6c06f5bdf63af027cf3fd07c`.
See the [scope, implementation, outcomes and remaining gates](../../U18A_PROGRESS_2026-10-31_AUTHORED_OFFSCREEN.md).
This is test-only evidence bridging actual UI/lifecycle-produced manifests to actual offscreen
GPU submission/completion/readback. U26/U27/U28/U18a/U24a/U29 remain open.

The [raw archive](raw-validation.zip) has **86 entries / 2,783,093 uncompressed bytes**;
archive size **742,718 bytes**, SHA-256
`3b3ca25fcca329d71754e3ab88c20dc68ead6d4744c42fbc8109880479d96c4d`.
Every decompressed entry was checked against its manifest length/hash and original bytes;
[integrity metadata](archive-integrity.json) records the result. This packaging paragraph is
added after archive construction, so the archived README precedes it. No measured or tested
Rust input changes after packaging.

The final required-hardware test passes on Apple M4 / Metal, with two logical Windows using
independent `wgpu::Device`/renderer namespaces and opaque texture targets. Actual publication,
pointer activation, overlay dismissal, 1x/2x metrics, exact frame tickets and UI retirement run
through the native lifecycle. Real chrome/Text/overlay pixels, independent overlay/base glyphs,
unchanged B-frame equality, exact A/B frame counts and stable per-Window target/binding coordinates
all pass. Every frame submits commands, waits for queue completion and readback mapping/polling,
and checks validation. Each close observes zero Text blobs before texture drop and exact target
release acknowledgement; B stays interactive after A closes, and final exit returns `Exited`.

The first strengthened-source probe default and heap suites each pass 15, with five/six explicit
manual skips respectively. Both strict all-target Clippy modes pass. The original unequal hex
grouping lint failure is retained and fixed with the same numeric value, without an allow.
Independent source review closes the original overlay-glyph false-pass concern, finds no
remaining must-fix and preserves all scope limits. A later log-only wording change clarifies
the separate logical devices; the review verifies its sole literal difference and the actual
clarified binary is recompiled and executed again.

Final executable SHA-256:
`9a06e6db74ea6fba626a36d00b701d8942b278b85dc5312f97db7663807d4202`.
Final test source SHA-256:
`69e5d64532fdd9ee1bfe00ef018a85eb9b3a9a1236b539feb3b0e3a8ddfd4285`.
All 1,144 explicitly selected local source/WGSL/font/config/lock inputs and executable hashes
match before/after the direct clarified run and after validation. This is scoped custody, not
complete external build-input proof or a release profile tuple. Earlier source snapshots and
their successful runs remain distinctly identified; they are not relabeled as final execution.

The archive includes source snapshots, command/env/output/exit receipts, compiler artifact
identities, before/after per-input custody, independent review and final docs. It excludes
executables and target/OS/GPU captures. Original external root:
`/var/folders/tg/q14b6w8d35d06hr_g4n7t8vw0000gp/T/fret-u18a-native-offscreen-20261031-u60r6h0x`.

There is no OS surface creation/acquisition, native compositor present/scanout or winit event
translation. Independent devices do not prove shared-device/shared-atlas isolation. Synchronous
completion before close does not prove pending-presentation, asynchronous release/rebind,
device/atlas replacement or external-producer lifetime. Zero Text blobs is not zero GPU memory;
retained CPU pixels are test observations. No new timing/profile/memory budget, full workspace
run or native U18a acceptance is claimed.
