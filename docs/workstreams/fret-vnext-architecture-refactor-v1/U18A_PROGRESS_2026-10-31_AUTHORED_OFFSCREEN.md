# U18a: Authored native manifests through offscreen GPU execution

Status: Bounded test implementation with required-hardware pixels, reviewed source and exact
executable/input custody.
U26/U27/U28/U18a/U24a/U29 remain open.

Date: 2026-10-31 (Asia/Shanghai).
Source baseline: `b8e3141295b66e3c6c06f5bdf63af027cf3fd07c`.

## Missing composition proof

The preceding [complete native manifest cutover](U18A_PROGRESS_2026-10-31_NATIVE_MANIFEST.md)
has three separate kinds of evidence: authored native input observed by an injected backend,
actual renderer resource services without GPU submission, and manually authored mixed manifests
executed on an offscreen GPU. This test connects the real UI/lifecycle-produced manifest to
GPU encoding, submission, completion and independent readback pixels in one execution.

Only probe test code and its `cfg(test)` module registration change. The test backend retains a
real `WgpuBackend` for text/resource services, replacing its OS surface with a texture. Native
publication, input dispatch, layout, paint, metrics, frame tickets and retirement remain real.
`render` accepts only the UI's authoritative complete manifest, with `debug_scene: None`, and
uses the same direct `RenderSceneSourceSelection::chunk_manifest` constructor as the production
backend. `present` submits commands, copies pixels, waits for the GPU queue-completion callback
and successful mapping/polling, and checks validation errors. No Flat reference or diagnostic
scene supplies pixels. A magenta sentinel precedes every actual frame.

## Concrete scenarios and independent outcomes

Two logical Windows each have their own real hardware device/renderer and opaque target lease.
They paint distinct base/child colors and real bundled-font text. Pointer Down/Up opens the first
publication-owned overlay. Independent samples distinguish dimmed base and child colors from
the opaque yellow overlay, and visible-text checks require shaped glyphs outside that overlay.
The other Window renders again without the first overlay's content/state.

The first target receives an explicit new 640x480 physical metrics revision at scale two, while
logical size stays 320x240. The ordinary scale event traverses native input/publication/layout,
and pixels are checked again in logical coordinates. Escape dismisses the scaled overlay and
restores the original child pixels. Closing that Window disposes its UI resources through its
still-live real renderer, reaches zero Text blobs, drops the output texture before release
acknowledgement, then permits the opaque target's Drop. The second Window remains active and
opens its own overlay after the first closes, at its original scale. It then closes and the
explicit final-exit transaction must return `Exited` without recovery.

The initial required M4/Metal execution passes. The final fixture explicitly fixes both Text
colors to white rather than relying on the captured default Theme. Open overlays additionally
require white glyph pixels inside yellow content; base text must remain visible beyond it.
Two unchanged B readbacks must match byte-for-byte. A and B record exactly four and three frames,
with each Window's full surface coordinates stable across metrics and other-Window close.

Independent adversarial review identifies no remaining must-fix. Its original overlay-text
false-pass concern is closed by that new visible-glyph predicate; operation/resource counts
alone were insufficient. A default strict-Clippy run fails on unequal grouping of the scope's
hexadecimal literal. Correcting `0x18_a0_1000` to the same value `0x18a0_1000` passes both strict
lint configurations without an allow. The original failure remains in the receipt.

The final strengthened behavior snapshot passes required hardware, probe default (15 passed,
five manual skips), probe heap (15 passed, six manual skips), and strict all-target Clippy in
both modes. A subsequent log-only wording clarification explicitly says “two logical Windows
with separate wgpu devices”; independent source comparison proves that sole literal change.
The clarified final source is recompiled and its exact prebuilt required-hardware run passes
with the actual clarified output. The final executable SHA-256 is
`9a06e6db74ea6fba626a36d00b701d8942b278b85dc5312f97db7663807d4202`.
All **1,144 selected local Rust/WGSL/font/config/lock inputs** and that binary hash match before
and after the clarified direct execution. This is scoped custody, not an exhaustive external
build-input attestation or a release artifact. Earlier runs retain their distinct source hashes.

## Evidence limits

The test is explicitly manual/ignored in ordinary probe suites; its selected hardware command
requires an integrated/discrete adapter and does not skip adapter/device, font, render,
completion, readback or release failures. System fonts and the released-blob cache are disabled
in its parent process, and the bundled font profile is injected through the existing owner.

These are two logical Windows using independent devices and offscreen texture targets. They
do not prove OS surface acquisition, native presentation/scanout, shared-device cross-Window
aliasing, device/atlas replacement, pending-presentation recovery or external-producer lifetime.
Metrics are injected through the native target driver and the ordinary event, not delivered by
an OS display move. The readback wait is test synchronization, not a production frame-scheduling
recommendation or latency result. Retained CPU pixels are test observations, not a memory-budget
workload. No new release/profile measurement, full workspace result or U18a completion follows.
