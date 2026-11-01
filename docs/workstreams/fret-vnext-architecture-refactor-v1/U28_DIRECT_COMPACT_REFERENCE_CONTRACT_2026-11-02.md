# U28 direct compact reference contract

Date: 2026-11-02. Implementation base: `34700529646ad90be7d5f8c7f53d11487286d900`.
Status: prospective implementation contract; no comparison or product selection is established.
ADR 0345 remains partially aligned. U26 through U29 remain open.

## Fixed configuration and shared execution

Add the default-off `scene-encoding-reference` feature to the renderer and forward it from the
internal probe. The existing advanced `Renderer` gains feature-gated, hidden
`enable_direct_compact_reference() -> bool` and `direct_compact_reference_enabled() -> bool`
methods. Enable succeeds exactly once, before any `Renderer::render_scene` attempt. The existing
diagnostic frame index freezes the choice even if an attempt panics; toggling perf cannot reopen
it. There is no disable, per-frame strategy setter, constructor environment override, or new
ordinary authoring noun. Feature absence removes mode storage, methods, branch, and counters.
Feature present with no enable preserves the current assembly/cache strategy.

Every authoritative manifest in direct mode uses the existing `assemble_closed_manifest`,
including supported resource-free input and empty input. Preserve complete resource/closure,
finite-data, entry-origin, text-index, Scene, and shared-scope validation on every frame. Keep
text/SVG preparation, required SVG rejection, the same primitive encoder, RenderPlan, bindings,
geometry buffers, uploads, dispatch, and backend health checks. The optional debug Scene never
becomes manifest rendering authority.

Direct mode bypasses fragment context/key/payload construction and frame maintenance, both
whole-frame key builders and cache acquisition, payload-plan alignment, and reusable encoding
store. In particular, calling fragment maintenance with `None` is not bypass. Take and return
only the existing unkeyed `SceneEncodingState.scratch`; the shared primitive encoder clears it
once before re-encoding. Retained capacity and contents remain scratch-owned memory. Supply a
local default/empty payload alignment so the existing uploader performs full nonempty writes.
Keep resource/atlas/raster/pipeline caches and ordinary frame/upload scratch.

The same immutable bypass applies to literal `FlatCompat` input in differential tests. Literal
ops enter the original full-scene encoder directly and do not pass through manifest assembly.
This explicitly supersedes the intake proposal to reject FlatCompat: five existing hardware
fixtures alternate manifest and independently authored literal scenes using the same Renderer
and resource namespace. Bypassing all scene caches for both inputs preserves those oracles
without allowing a literal frame to populate caches before a later direct manifest. Preserve
actual source labels/counters. This test/reference allowance does not revive FlatCompat as a
supported host policy; its final removal remains U18 work. Separate literal-oracle Renderers in
probe fixtures retain their existing current configuration.

## Bounded observations and correctness

Use seven feature-gated scalar fields on the existing perf stats/snapshots, updated only with
perf enabled: `scene_encoding_direct_frames`, `scene_encoding_full_encode_calls`,
`scene_encoding_context_builds`, `scene_encoding_key_builds`,
`scene_encoding_fragment_maintenance_calls`, `scene_encoding_payload_alignment_calls`, and
`scene_encoding_reusable_stores`. They observe actual successful branch/call boundaries, not
requested configuration or manufactured cache misses. Count the full encoder in its shared
implementation; maintenance/alignment in their existing owners; context/key calls at their
sole production call sites; reusable store after the owner call. Move final perf publication
after frame-end scratch/cache storage so it observes completed stores. This changes no resource
admission or rendering order. Zero counters still require source review of the bounded bypass.

Reuse the eight `u28_new_input_` required-hardware fixtures in current and direct modes, retaining
their literal pixel/resource/order/scope assertions and failure/cleanup semantics. Configure
their main Renderer explicitly in test setup, never in the generic constructor/readback helper.
Keep current-specific cache-owner unit tests current. Extend the existing admitted-quad witness
to four identical frames: the fourth current frame must show a warmed resident-slot skip, while
every direct frame must show actual full encoding, no scene cache activity, and a full quad write
with identical visible pixels. Empty frames are separate clear-only controls. Retain failed
resource admission before preparation, including warmed input.

Add a small real-render control for first/repeated/late enable, including a failed first attempt,
and a private scratch-owner control verifying no reusable key/cache publication and retained
allocation reuse. Exercise the probe's existing fourteen manifest hardware cases plus its two
font controls under both selections; fonts alone do not prove either encoding route. Preserve
exact mounted, device-loss, multi-Window, retirement, and literal reference expectations. A
selection printed from a flag is insufficient evidence of executed encoding.

## Probe scope and run identity

Parse `--direct-compact-reference` in all builds. Before output creation, heap profiling, event
loop, or Window creation, reject a true request without the feature or outside the four static
scenarios (`local-edit`, `unchanged-present`, `pointer-only`, `all-dirty`) with exact
`--mounted-elements` 100/1000/10000 and bundled fonts. Configure the fresh main Renderer at
successful bootstrap and record observed applied state separately from requested state and
feature presence. Configuration failure is an error, never a fallback. Lifecycle bootstrap
passes false explicitly. Exact-mounted native receipts advance to schema 14 / workload 11;
do not relabel the existing CPU/GPU fixture-ledger schemas. Project the seven actual boundary
counts into renderer work only when compiled. All new source/build/mode observations form a new
cost tuple; old evidence stays immutable.

Under the reference feature, expose a hidden borrowed read-only surface configuration getter.
Record actual configured format, present mode, alpha mode, and desired maximum frame latency
after successful creation; verify those scalars stay fixed across successful metric updates.
Record the current and increment-time peak of the existing host pending-completion count.
These observations include callback/event-loop lag and exclude unrelated uploads and failed
presents: they are not physical GPU queue depth, scanout, or proof of an enforced queue limit.
Desired frame latency is configuration, not a measured or enforced bound. Do not add throttling,
extra redraws, input changes, or mode-dependent scheduling.

## Verification and remaining gates

First capture a real warm direct-bypass failure with only configuration/observations/tests wired,
then the same test passing after the execute branch is implemented. Retain all failed commands.
Run Cargo serially with the pinned toolchain, shared target, bounded jobs and no incremental
builds; prefer nextest. Check affected default/feature owners and consumers, required hardware,
strict Clippy and formatting. Perform a finite independent Codex review before exact commit.
Archive command bodies, stdout/results, source/binary identity and original failures.

Native execution requires a fresh passive unlocked/on-console preflight. No wake, unlock,
caffeinate, or session intervention is authorized. This supersedes the earlier protocol's
caffeinate preparation clause for future runs only; loss of the required environment stops
admission and retains the attempt. Complete the fixed functional native replay before timing.
Later release comparison uses one source/feature-enabled binary and font/device/surface tuple,
heap and storage diagnostics compiled out, perf and runtime trace/dump/profile activity off,
120 completed warmup and 600 measured requests, and five prospective AB/BA pairs. Current tracing
has no feature that proves its code absent; record the actual compiled/runtime facts. Freeze the
effective environment and outstanding-request admission separately before that campaign.

This slice proves a reference route and bounded correctness only. It establishes neither a
production strategy choice nor latency/peak/copy/RSS/full-live-set budgets, native acceptance,
publication locality, equivalent non-adjacent batching, packaged cold authors, or U29 Continue.
