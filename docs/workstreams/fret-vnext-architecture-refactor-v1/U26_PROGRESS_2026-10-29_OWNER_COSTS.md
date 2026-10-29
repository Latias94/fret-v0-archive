# U26 progress: UI-owner costs and renderer upload observations

Status: Implemented and verified as an instrumentation slice; U26 remains open.

Date: 2026-10-29

Parent: [ADR 0345](../../adr/0345-incremental-window-products-and-scene-execution.md).
Preceding integration source: `e7b7224e4f`; preceding evidence/protocol source: `d6952e48ef`.
This is an instrumentation slice, not complete U26 cost-protocol admission or a U29 decision.

## Requirements and boundaries

- Measure real lifecycle UI operations and their existing post-phase retained inventories without
  enabling pointer-bearing tree debug telemetry or changing safety admission.
- Bind observations to the exact platform Window and admitted host frame sequence; disabled and
  failed host frames cannot reuse a previous successful sample.
- Expose full-root fallback lowering/mount, runtime preparation, retirement, and candidate frame
  records as named subsets of inclusive publication time.
- Project existing renderer work counters and actual named-stream upload bytes without mixing
  estimates, budgets, capacities, or overlapping aggregate fields into the byte total.
- Count the previously omitted render-plan path/composite quad buffer write at its actual write
  boundary. Preserve rendering, upload ordering, default-off behavior, and empty-frame semantics.

## Implementation

`publication/measurements.rs` holds scalar observations outside `WindowUiPublication` and its
retained-field proof. `LifecycleWindowUiStore` starts and queries one Window/frame sample. Dispatch,
layout, paint, and republish use the existing production operations and return or resume their exact
errors/panic payloads. The inventory count is an invocation count; its timer covers that inventory
call, not the later runtime downgrade. Operation costs remain inclusive.

`NativeLifecycleFrameDriver` starts sampling when frame timing is explicitly enabled, retrieves only
the exact completed frame's costs, and clears its outward sample on disable or frame failure.
The production probe requires UI and renderer observations for every diagnostic presented frame,
so a missing sample cannot become a successful diagnostic receipt.

Probe receipt schema 2 nests `ui_work` and `renderer_work`. The old archived schema-1 receipts stay
unchanged. `flat_scene_ops` is the actual flat scene operation count; `input_to_present_return_us`
separates CPU input-to-submit observation from input-to-GPU-callback observation.

Renderer upload observations cover eight named geometry streams, including paint buffers and
plan-quad vertices. Plan-quad bytes are recorded directly in the existing frame perf object after
the write. There is no second pending counter, delayed drain, or new persistent upload state.
Process-global SVG/image counters and text atlas diagnostics keep their backend attribution limits.
Detailed encoding-family timings still require their existing runtime profile gate.

The upload regression exposed an existing empty-composite bug: a missing material may legitimately
elide all group draws, leaving push and pop markers at the same draw position. The compiler flushed
only before the marker batch, so the new intermediate target could be read without initialization.
It now initializes newly entered scopes before subsequent read/pop markers and at the final
boundary, retaining the target-lifetime validator. Consecutive composite pushes preserve a pending
parent clear so the first composite write can initialize that parent in the same pass. The CPU
empty-group regression failed before the fix; the actual-GPU upload test also keeps a
visible solid path so its vertex-byte assertions exercise real writes rather than an elided draw.

## Evidence collected before final review

- The host cost sample regression first failed when the getter returned no UI observations.
- Host/probe tests passed after wiring the UI-owner sample; the existing real-click workload now
  proves publication subphase counts and rejects the wrong frame sequence.
- The publication-rejection test records a failed candidate plus its subsequent successful retry
  without changing the old head or bypassing ownership admission.
- The measurement helper test verifies original returned errors and panic payloads are preserved.
- Existing current-head primary/cleanup-panic and retirement-failure proof tests retain their
  assertions and now also run with measurement enabled. The enabled variants prove the original
  panic, exact first restart reason, carrier census, skipped activation, and failure counts.
- Renderer projection tests use distinct nonzero stream bytes plus very large estimates and prove
  the actual write-byte total does not include those estimates or double-count aggregate bytes.
- An actual Apple M4/Metal diagnostics journey and a timing-only journey each complete 14 frames,
  10 child updates, exact new-size frames, and acknowledged close. Their root/child authoring counts
  agree. These development runs are integration checks, not accepted release timing comparisons.

The initial 100-row real-host sample reports 408 mounted frame elements after panel creation, a
408-element full-root rebuild per child edit, one runtime prepare and retirement, and four
post-phase inventory calls on the clicked frame. These are observed counts for this workload;
row count is not physical element count, and the inventory count is not node visits.

The [committed-source raw archive](evidence/u26-owner-costs-2026-10-29/README.md) binds the two final
Metal journeys to `1f9b4f1e05`, including source/lock/toolchain/profile/executable identity. Four
preceding development receipts remain separately marked as uncommitted, unfrozen-source evidence.

The full UI runs passed 1,575 non-diagnostic and 1,585 diagnostic library tests. The later helper
test also passed without diagnostics, and six current-head/retirement proof tests passed in that
mode after adding the enabled variants; seven targeted tests also passed with diagnostics enabled.
The final renderer run passed all 258 library tests and seven composite/path pixel-conformance
tests (265 total), including both empty and nonempty nested-group regression iterations.
Host/probe tests passed 86 tests. Strict Clippy across UI, native host, renderer, and probe passed
with warnings denied after the review fixes. Format, layering, topology, retained-state debt,
workstream, ADR supersession, and skill-anchor checks passed.

Seven Codex review lenses completed against the initial slice, followed by independent validation.
The validator confirmed one P2: unconditional per-marker initialization introduced an extra clear
pass for nested composite pushes. The new regression failed with five rather than four passes for
the empty nested case; the nonempty case's reachability was established from the encoder/compiler
paths, not from a red test that stopped at its first assertion. The fix retains the empty-group
guard and checks both empty and nonempty nested groups with pass-count and load-operation assertions.
Testing/reliability review also led to the enabled first-fault/retirement proof variants above.
Review run `u26-owner-costs-z6w03cvm` completed its report with the original P2 retained, followed by
a separate independent review of the fix and added proof tests with no findings. The original
snapshot report is not rewritten to pretend it included subsequent fixes. No actionable finding
remains after the fix, proof additions, and final targeted validation. No external model or
provider job was used.

Final validation commands:

```text
cargo nextest run -j 1 -p fret-host-winit -p fret-vnext-render-probe
cargo nextest run -j 1 -p fret-render-wgpu --lib --test composite_group_conformance --test path_base_conformance --test path_material_paint_conformance
cargo nextest run -j 1 -p fret-ui --no-default-features -E 'test(current_head_primary_panic_wins_over_frame_carrier_cleanup_panic) | test(current_head_handler_primary_commits_before_captured_value_cleanup) | test(retirement_failure_skips)'
cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics -E 'test(current_head_primary_panic_wins_over_frame_carrier_cleanup_panic) | test(current_head_handler_primary_commits_before_captured_value_cleanup) | test(retirement_failure_skips) | test(measuring_does_not_replace_errors_or_panic_payloads)'
cargo clippy -j 1 -p fret-ui -p fret-host-winit -p fret-render-wgpu -p fret-vnext-render-probe --all-targets -- -D warnings
```

These commands are scoped validation of the affected chain, not a claim that all workspace,
renderer pixel, packaged-consumer, or release performance gates have passed.

## Remaining U26 evidence

This slice does not count every field/node visited, clean-shell clone, detached-row operation,
heap allocation/copy, directory/reference-maintenance byte, live resource envelope, or upload outside
the named streams. Render-space payloads, uniforms/effect parameters, and fallback/material texture
initialization remain outside the geometry total. It does not subdivide every selective publication
path; the full-rebuild subsets cover only the full-root fallback. Initial publication precedes the
first timed redraw. Host frames that fail before presentation do not create a successful FrameSample.

The [protocol draft](evidence/U26_MEASUREMENT_PROTOCOL_V1.md) still needs complete applicable
workloads, exact physical-element scales, release-profile tuple, owner work/byte/live-set coverage,
predetermined paired runs and observer overhead, and cold-author tasks/evaluators before admission.
U27/U28/U18a/U24a and the U29 decision remain open. No performance improvement is claimed.
