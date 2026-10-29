# U26 progress: actual native GPU integration

Status: Integration implemented and locally verified; full U26 remains open.

Date: 2026-10-29

Parent contract: [ADR 0345](../../adr/0345-incremental-window-products-and-scene-execution.md).
This receipt covers the first U26 slice, not U26 completion or a U29 verdict.

## Slice requirements

- R-probe-1: compose the existing native lifecycle and actual wgpu backend without a host-to-renderer dependency.
- R-probe-2: publish a dynamically created child Entity and a later child update after real layout/paint.
- R-probe-3: observe every presented frame's GPU completion, an admitted resize, and acknowledged close.
- R-probe-4: keep detailed host timing off by default and preserve phase order, bounds, and failures when enabled.
- R-probe-5: retain raw observations and explicit clock/scope limits; expose complete-root authoring rather than claiming locality.
- R-probe-6: register the internal package, enforce boundaries, and wire an actual-GPU CI command.

## Implementation and discovered correctness gaps

`apps/fret-vnext-render-probe` owns the concrete composition, workload, backend observations, and
receipt. `fret-host-winit` adds default-off phase timings and generation-checked redraw scheduling.
The host still imports only the backend-neutral render contract.

The actual probe exposed a legitimate child update rejected as `PlacementPlanMismatch` after
layout/paint. Ordinary application-wide observation records make the preserved shell's retained
inventory incomplete. A scalar `LegacyGlobalId` alone does not prove its provider attribution;
the existing conservative observation checks remain unchanged. The selective path now returns
ineligible before placement authoring and uses the existing complete-root transaction. This keeps
the inventory incomplete and preserves its Extension-departure restrictions. Invalid publication
identity and base-root mismatch still reject. This is correctness fallback, not U27 locality.

Ordinary layout also populated a solve profile containing static diagnostic labels. The retained
profile now uses closed enums and scalar DTOs in `layout/engine/solve_profile.rs`; only the debug
output boundary maps them to the existing strings. Exhaustive field classification remains.
Diagnostic records that still contain other unowned pointers remain incomplete.

The headless workload regression first failed at the child publication after layout/paint and
passes with the fix. It keeps the real native lifecycle/UI phases and replaces only GPU submission.

## Executable evidence

```text
cargo nextest run -j 1 -p fret-vnext-render-probe
cargo nextest run -j 1 -p fret-host-winit
cargo run -j 1 -p fret-vnext-render-probe -- --rows 100 --frames 8 --warmup 2 --diagnostics --output /tmp/fret-probe-diagnostics.json
cargo run -j 1 -p fret-vnext-render-probe -- --rows 100 --frames 8 --warmup 2 --output /tmp/fret-probe-timing-only.json
```

Initial local execution used Apple M4/Metal on macOS and the current wgpu 29.0.0 lock graph.
Both actual-GPU modes completed 14 presented frames, 10 child updates, one renderer metrics
update, and one acknowledged surface release. Recovery-session reruns reproduce both journeys;
each receipt includes frames at metrics revision 2 and the requested 1000 × 700 physical size
with GPU completion observations, rather than accepting independent frame/resize counters. Every presented frame received a GPU-completion
observation. The diagnostic run records 12 root and 11 child authoring calls: local changes still
take the complete-root path. These short development runs establish integration only; no latency
percentile, comparison, memory budget, or acceptance threshold is claimed.

The initial hidden-Window run acquired a Metal device/surface but failed drawable acquisition
with `SurfaceAcquireFailed { source: Other }`. The pinned wgpu Metal source rejects occluded
Windows; Fret currently collapses `Occluded` into `Other` and recovers instead of deferring a
transient frame. The probe defaults to a visible Window. Correct native occlusion/deferred-frame
handling remains U13 work, distinct from this integration receipt.

## Review correction and focused validation

Adversarial review found that an old-size redraw followed by an asynchronous resize notification
could satisfy two independent counters before rendering the new size. The probe now binds metrics
revision, physical size, and GPU completion to the same presented frame. The regression
`resize_requires_a_completed_frame_at_the_new_metrics_and_size` first fails with the old counter
predicate, then passes with the per-frame predicate. Wrong-size, uncompleted, old-revision, and
pre-request frames cannot satisfy it.

The recovery-session host/probe nextest run passes 85 tests after review fixes, and the complete diagnostics-off UI
library run passes 1,575 tests; the diagnostics-on library run passes 1,584. Strict Clippy
passes for UI, native host, and probe across all targets. After simplification, all 82 host/probe
tests and both actual-Metal modes pass again. The display-backed injected-backend normal-close,
release-timeout, and device-loss/rebind commands also pass; those three modes remain distinct from
actual-wgpu evidence. Layering, topology, ADR, retained-state debt, workstream state, skill anchors,
23 focused tooling tests, changed Markdown links, and diff checks pass.
Seven Codex review lenses and a separate findings validator completed. Three confirmed findings
were fixed: synchronous/asynchronous GPU bootstrap now retains the first original error; GPU polling
panic is contained without dropping an untrusted panic payload; and close completion rechecks
runtime recovery even after the native Window has been released. The new asynchronous-error,
polling-panic, and released-close regressions each failed before the fixes and pass afterwards.
The existing lifecycle tests also verify timing cache clearing after disable or a later failed frame.
The invalid `FRET_WGPU_BACKEND=bogus` native run first lost the original error and now exits nonzero
with a valid failure receipt naming `InvalidWgpuBackendOverride`. These injected boundary tests do
not establish physical device-loss recovery or reproduce a real driver panic.

The final-source actual-Metal diagnostics and timing-only runs each pass with 14 completed frames,
10 child updates, the exact new-size frames, and acknowledged close. They ran under the temporary
macOS `caffeinate -d -u` child-process assertion. Three preceding unasserted runs failed at first
drawable acquisition with `SurfaceAcquireFailed { source: Other }`; all three failure receipts are
preserved, not relabeled as passing samples. The display was unlocked; temporary display wake
made the next runs pass, but the exact native occlusion/power cause was not independently observed.
The macOS CI probe command now makes the same display assertion. This integration evidence is
separate from any admitted comparison campaign.
The [raw integration archive](evidence/u26-integration-2026-10-29/README.md) keeps both successful
receipts, all three drawable failures, both invalid-backend failures, and their source/lock/binary
identities. The implementation source is `e7b7224e4f`; hosted CI execution is not established here.

No performance threshold is inferred from these debug-profile integration runs.

## Subsequent input-stamp correction

The probe previously kept its pending input clock/revision until the next click or resize. An
extra redraw could therefore inherit the same trigger and become a second latency observation.
`ProbeState::record_presented` now consumes the matching pending clock/revision when its frame is
successfully presented. The recorded frame keeps its clock for the later GPU callback; a later
render reads no old trigger. A presentation carrying an older stamp leaves a newer pending input
intact. Rendering/discarding alone does not consume a stamp, because those paths do not record a
presentation. This changes only internal probe attribution, not UI dispatch or frame scheduling.

The new extra-redraw regression first failed because its second frame still had an input clock.
With the correction, host/probe passed 88 tests, including both new input-stamp proofs and all
existing out-of-order completion/resize/recovery assertions. Strict all-target probe Clippy passed.
The focused correctness and independent Codex adversarial review returned no findings; it did not
run a new GPU campaign. Existing raw receipts remain unchanged. Successful actual-GPU
export for this source, explicit phase/trigger outcome accounting and admitted release timing are
still required; this fix alone does not complete the measurement protocol.

## Remaining U26 and later work

- Freeze source/lock/toolchain/machine/build tuple, workload scales, deadlines and memory budgets before a campaign.
- Add separate publication/validation/layout/paint work and byte counters; native phase timing is only coarse attribution.
- Collect predetermined paired runs with sufficient warmup/samples and diagnostics-off observer overhead evidence.
- Run source-level cold-author trials, then package-isolated consumer/Extension proof at U24a.
- Remove ordinary application-wide observation dependence and complete-root fallback costs through U27's owned products.
- Prove native scene/resource and pixel behavior through U28/U18a before any Continue verdict.

No dependency upgrade, public startup support, device recreation, physical scanout claim, or
complete host/release gate is established by this slice.
