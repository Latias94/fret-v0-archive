# vNext native GPU probe

Internal U26 integration evidence. This package is not a supported application starter or a
performance acceptance suite.

```text
cargo run -j 1 -p fret-vnext-render-probe -- --diagnostics --output /tmp/fret-gpu-probe.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario unchanged-present --output /tmp/fret-unchanged.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario pointer-only --output /tmp/fret-pointer.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario all-dirty --output /tmp/fret-all-dirty.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario scroll-results --rows 100 --output /tmp/fret-scroll-results.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario typing-ime --warmup 8 --frames 8 --output /tmp/fret-typing-ime.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario nested-overlay --warmup 16 --frames 16 --output /tmp/fret-nested-overlay.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario global-change --warmup 4 --frames 4 --output /tmp/fret-global-change.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario unrelated-image --diagnostics --warmup 2 --frames 4 --output /tmp/fret-unrelated-image.json
cargo run -j 1 -p fret-vnext-render-probe --features heap-profile -- --heap-profile /tmp/fret-heap.json --output /tmp/fret-gpu-profiled.json
cargo nextest run -j 1 -p fret-vnext-render-probe
cargo nextest run -j 1 -p fret-vnext-render-probe --features heap-profile
```

The manual structural scaling test runs the same UI workload at 100/1,000/10,000 requested rows
through an injected backend with `NullRenderServices`. It is explicitly separate from actual-GPU
and timing evidence. Invoke it once, with serial compilation and test execution:

```text
CARGO_BUILD_JOBS=1 cargo nextest run -j 1 -p fret-vnext-render-probe --features heap-profile --locked --offline -E 'test(u26_injected_backend_structural_scaling_evidence)' --run-ignored ignored-only --no-capture
```

Its one JSON object exports the existing UI work schema after each driven frame, actual mounted
record counts, authoring calls and ownership-boundary storage snapshots. Row count is not element
count. Initial batch-publication cost is unavailable and named `null`; startup frame costs begin
with layout/paint. With heap profiling enabled, all three scales share one profile; cycle snapshots
follow Window close, explicit final exit and handle drop while scalar result vectors remain alive.
The temporary profile path is printed and retained. No time threshold, independent per-scale
exact peak, native/GPU allocation or complete U26 memory claim follows from this test.

The native process creates a visible Window with the actual wgpu backend, renders static keyed
rows, creates a child Entity through a portable pointer action, applies child updates, resizes,
and closes through acknowledged surface release. Resize succeeds only after a presented frame uses
the requested physical size and a newer metrics revision and receives its GPU completion callback;
each raw frame records that revision, physical size, and scale factor. `--rows` counts mounted rows, not elements or
virtualized logical data. Extra OS redraws remain in the receipt. The first `--warmup` steady
requests precede `--frames` measured requests. Each request waits for its corresponding presented
frame's GPU completion, so each completed warmup request also has a rendered frame. The default
`local-edit` scenario changes the child Entity. `unchanged-present` explicitly requests presentation
without a state mutation; `pointer-only` queues a fixed movement over the static rows. Every steady scenario
retains startup, child creation, resize and close; the separate `lifecycle` script is described below. These two additional scenarios verify no child
revision changes; injected-lifecycle tests also preserve root/child authoring counts.

The existing four scenarios use workload version 3 and receipt schema 4. Version 3 submits the
complete UI-owned Window chunk manifest rather than the earlier flat-scene compatibility input.
`all-dirty`, introduced in workload version 2, retains its existing behavior: after setup, each click of the top control changes the root
scene revision and the child panel's scene revision through their real Entity update contexts.
Every row's label and text paint, the root/child labels and the root background change, while the
keyed topology and row count stay fixed. The child's independent local edit count stays zero.
Receipts include each request's `all_dirty` revision, the corresponding frame's `scene_revision`
and the total `scene_updates`. This is a whole-scene source mutation workload; it does not assert
that clipped content is drawn, that every layout node runs, or that a compact reference is proven.
Version 2 changed the shared text/paint content, and version 3 changed frame input. Earlier
receipts are immutable integration history; compare only matching workload versions, content,
input and observation modes.

`scroll-results` is an explicit opt-in with workload version 4 and receipt schema 5. It retains
one Window and the same setup/local panel, resize and acknowledged-close journey. Only this
scenario requires `--rows >= 32`; all rows remain physically mounted. The existing keyed 22px rows
are children of a neutral vertical Scroll with test ID `probe.results-scroll`, a nonshrinking 440px
viewport and explicit clipping, below the 80px setup/panel region. Layout computes the real
viewport/content extents; a nonpositive viewport or maximum Y offset below 64px fails the workload.
One external `ScrollHandle` binds exactly one viewport, with clones used only for observation.
This slice does not prove publication-owned interaction-snapshot restoration or virtualization.
The other four scenarios retain their content and scripted behavior and continue to emit
schema 4 / workload 3; the typed branch selects the existing unbounded rows when scrolling is off.
That branch changes internal authoring coordinates. Earlier non-scroll receipts do not provide
same-source performance controls for this slice, even though content and scripts are preserved.

`typing-ime` opts into the existing Workbench draft field and mirror, with workload version 5
and receipt schema 6. After child creation a setup click focuses the field at logical (20,100).
Each eight-request cycle types `a😀z`, sets a reverse UTF-8 selection and extends its focus with
Shift+Right, composes `文`, commits `文` with a matching text echo, composes `候`, cancels with
empty preedit, types `!`, then selects and clears the result. Cycles begin/end empty and accept
exactly four committed edits. Each preedit request also queues ordinary text `uncommitted`,
which active composition must consume without changing the draft/mirror or edit count; ignoring
preedit cannot pass this check. Both `--warmup` and `--frames` must be multiples of eight; the
ordinary default warmup of two is intentionally rejected for this scenario. The declared
120/600 campaign sizes remain unchanged and are multiples of eight.

Each typing request records its step and expected committed draft/mirror/edit count. Immediately
after its delegated redraw, the probe freezes the actual model observation, authored mirror and
accepted edit count as that single presented frame's `typing_observed`. Matching GPU completion
validates those exact values; wrong or missing observations fail and later state cannot repair
the earlier request. These values never feed authoring. Selection, preedit and cancellation are
checked through later behavior; this does not independently inspect marked ranges, caret or
pixels, nor prove live OS input-method/candidate behavior. The portable queue is deliberately
identified as injected input in the receipt. Existing required-hardware pixel tests are separate.
Snapshot allocation and validation contribute probe overhead, and older receipts are not
same-source timing controls after this shared reporting change. Other scenarios retain their
versions and scripted behavior. Neither this scenario nor an injected correctness test admits
native surface presentation, a frozen release baseline or complete U26 memory/workload gates.

`nested-overlay` uses workload version 6 / receipt schema 7. A separate child View owns two
controlled neutral Dialogs. Its sixteen-request cycle opens the parent, activates its autofocus
action with Enter, opens the child and activates its action, then tests Escape/outside-press
restoration at both levels and child control-close restoration through subsequent Enter reopens.
The cycle ends with an explicit parent close. Outside presses
land over lower actionable controls; their counters and scene revision must stay unchanged.
Both `--warmup` and `--frames` must be multiples of sixteen. The default warmup/frame counts are
intentionally rejected; the example above is a smoke invocation, not an admitted cost campaign.

Each request records its step and independent expected open/action/dismiss/close state plus
dismissal reasons. Only that redraw's single presented frame receives `overlay_observed`; its
matching GPU completion must validate the frozen snapshot before completing the logical request.
Wrong/missing state fails even if a later frame becomes correct. Observations never author the
View. Existing scenarios retain their versions and default behavior, but the additional scalar
storage and changed source require new frozen timing/memory controls.

The injected lifecycle test runs two cycles. The ignored required-hardware test independently
checks 32 absolute states, six literal action-label glyph references, overlapping content and
backdrop-only pixels, exact closed-frame restoration below the controls, actual frame identity
and zero-text-blob close/exit. Six renderer reference submissions are separate from 34 authored
lifecycle presentations. The shared renderer/fonts can produce common errors; this is a fixed
320x240/1x differential reference, not an external golden. Portable Down/Up packets, behavioral
focus and synchronous offscreen readback do not prove OS input/focus, native presentation,
Tab traversal, in-flight retirement, release costs or complete memory/workload admission.
The [workstream receipt](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-01_NESTED_OVERLAY.md)
records original failures, the typed outside-dismiss focus repair and final acceptance status.

`global-change` uses workload version 7 / receipt schema 8. An App-scoped existing THEME Resource
starts with probe-base (revision 2, 13px font/16px line height, foreground #d7dee9, background
#171b24). A real child-control click switches it to probe-large (19px/26px, #f4cd82/#34304b).
The four-request cycle is large Theme, resize to 800x560, base Theme, resize to 960x640.
Both warmup and measured counts must be multiples of four; the example is only a smoke size.
The actual Theme content revision advances once per transition. It is distinct from Runtime
Resource dependency revisions and the renderer metrics revision.

Workbench reads actual Resource values for its root/chrome/rows. Only this scenario gives rows
line-height-plus-six height and separates the bullet/label to the two edges. Narrowing the target
must reposition the right label rather than merely clipping a stale wide layout. Observations
never drive authoring; each presented frame freezes the actual Theme fields and authored control
count. Completion validates that exact snapshot. Resize stamping additionally requires the
expected physical size and a strictly newer metrics revision. An unmatched redraw remains an
extra frame and cannot acquire the pending request's input latency.

The [global-change workstream note](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-01_GLOBAL_CHANGE.md)
records the prospective contract and current acceptance. Same-Theme resize, font/row geometry
and fixed palette checks require actual GPU evidence; source/synthetic ledger proofs alone do
not supply it. No native surface, physical input/scanout, full workload, release timing or memory
admission follows from the scenario or a changed metrics number.

`unrelated-image` uses workload version 8 / receipt schema 9. The backend owns one unrelated
registered image and a separate fixed 64x32 quadrant target displayed by the Workbench. Two
requests replace the same ImageId with 128x32 green and 64x32 red textures. Actual aligned source
and write payloads are 16,384/8,192 bytes. Both warmup and measured counts must be multiples of
two. The example is a smoke invocation, not a frozen cost campaign.

The real upload/update runs before inner UI rendering and belongs to the native render/redraw
interval; `image_upload_cpu_us` separately records that operation. A pending request carrier
rejects another pending operation and moves one payload into the backend. Each RenderFrame freezes
the accepted input ID, sequence, actual image dimensions and upload bytes. Matching completion
must validate those exact values before completing the logical request. With diagnostics, current
owner registry generations require image delta N and fixed-target delta zero relative to startup.
Diagnostics-off receipts leave both generation observations absent. This distinction is separate
from process-global, best-effort renderer upload counters.

The required hardware UI case checks every Workbench pixel against setup, stable viewport
quadrants, no additional View authoring and actual registry deltas across four replacements.
Seven UI completion/readbacks include one final unchanged presentation control; seven separate
source-texture copies verify every byte without another Renderer call. A separate five-projection
test samples the actual registered ImageId after every replacement, proving registry view selection
without disturbing the UI/cache campaign. Final release unregisters both resources and requires
zero registered images/targets and text blobs before acknowledgment and explicit exit.

The current fixed 32-row observation retains a cost gap: image-generation-only whole-encoding
misses reencode 33 quads/66 texts/one viewport despite unchanged pixels. The unchanged control hits
the whole cache and encodes no ops, but both paths still request 48,848 geometry-buffer write
bytes. These uncensored test-profile observations are neither a zero-cost/locality result nor a
release timing or complete memory verdict. The fixed target is probe-produced on the same Device,
not a proof of external zero-copy ingestion. The
[workstream receipt](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-01_UNRELATED_IMAGE.md)
preserves exact evidence, failures, source review and remaining native/matrix/cost obligations.

`--scenario virtual-results` uses workload 9 / receipt schema 10. Only this scenario interprets
`--rows` as logical data count, accepting exactly 100, 1000 or 10000; other scenarios retain
their mounted/static-row meaning. For example, `--scenario virtual-results --rows 1000 --warmup 8
--frames 16` selects one warmup cycle and two measured cycles. Both request counts must be
multiples of eight. The workload creates an ordinary child Entity with a true placement-owned
VirtualList, twenty visible 22-DIP rows in a 440-DIP viewport, requested overscan two, keep-alive
zero and immutable complete keys. Key validation and its O(N) work remain included.

Each eight-request cycle wheels down 220, edits the local counter while scrolled, clicks End,
wheels up 220, clicks Start, wheels down 220, edits again and wheels back to the start. Portable
events target the actual controls; existing handle commands perform End/Start. Setup may use up
to sixteen extra redraws, each awaiting a new completed frame before another attempt. All setup
frames remain recorded. Steady requests have no catch-up allowance. Each presented frame freezes
its scroll geometry, actual row-builder indices and counter revision before matching completion
validates them. Callback observations describe construction, not raw committed membership.
The receipt leaves `mounted_rows` null and names the separate logical count under `virtual_results`.

The ignored required-M4/Metal test uses a 960x640, 1x offscreen target at all three logical scales,
independent literal glyph windows, translation/clipping checks, complete viewport restoration and
release/exit checks. It separately counts eight literal Renderer/readback pairs and every actual
UI frame/readback pair. Ordinary Text retains a local baseline through scene transforms to avoid
large-scroll f32 cancellation; the extra transform ops remain measured work. The
[virtualization receipt](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-01_VIRTUAL_RESULTS.md)
preserves the original wrong-request-frame, glyph-coordinate and fixture failures. Offscreen
correctness does not admit the native OS-surface, release timing or complete memory campaign.

`--mounted-elements 100|1000|10000` opts the four static scenarios (`local-edit`,
`unchanged-present`, `pointer-only`, `all-dirty`) into workload11 / receipt schema13. It requires
`--bundled-fonts`, rejects an explicit `--rows`, and does not change other scenario versions.
The entire unchanged committed-record complement of LocalPanel is exactly N after setup: one
synthetic Window scaffold, seven fixed authored chrome/heading/collection records and the existing
four-record mixed rows. Two meaningful results headings permit23/248/2498 rows at the three scales.
LocalPanel contributes two dirty records, so total frame records are N before setup and N+2 after
setup; authored records exclude the explicitly reported scaffold. All-dirty changes that same
non-panel partition's content and paint; it is not called unchanged content in that phase.

Every presented frame requests the exact accepted Window/head's actual record total. This O(1)
count path does not scan a tree or enable debug telemetry. With `--diagnostics`, the same source
also requests owned code-free element inspection, checks actual tree/record edges and attachment,
walks the complete root, and validates every shell/row/panel member and Text against the fixed
fixture. Orphans, missing/duplicate edges and unexpected wrappers fail even when a total happens
to match. Count-only frames leave actual subset membership and identity checks unobserved; they
never borrow proof from a preceding diagnostic frame. Full inspection storage, traversal and
validation are explicit observer work, included in redraw CPU observations.

The setup's logical membership baseline is fixed; ordinary local/pointer/present frames must
preserve it, while all-dirty permits new tree-local NodeIds with the same logical topology. Equal
NodeIds or element IDs do not prove no physical remount or kernel/allocation continuity; existing
owner handoff/construction tests and counters remain separate. The optional full-cycle allocator
case runs one scale per process, including initial publication and explicit final exit, and does
not provide exclusive owner/copied-byte/native-GPU/RSS or complete live-set admission. This
[exact-scale workstream receipt](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-01_EXACT_MOUNTED.md)
records current validation status. No valid native OS run, compact-reference performance comparison,
five release pairs or complete U26/U29 verdict follows from implementing or compiling this path.

Scene-assembly observation version2 separates logical op/index payload, newly constructed Arc-slice
payload, actual recording capacities, retained Recorded capacity/spare and actual chunk/entry
strides. A completed compact-conversion count includes empty output discarded by the manifest;
entry counts describe retained nonempty output. Shared slices have no observed Vec capacity. These
are shallow referenced quantities, not exclusive current/candidate/in-flight/cache or copied bytes.
The [bounded buffer experiment](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U28_PROGRESS_2026-11-01_SCENE_BUFFER.md)
keeps whole-cycle observer costs and the previous measurement tuples distinct. Other scenario
versions retain their authored semantics; the nested observation version still changes their cost
tuple, so earlier receipts are not current-source performance controls.

The [native diagnostic admission](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-01_NATIVE_DIAGNOSTIC.md)
records actual visible-surface journeys for all three exact scales and the four static scenarios
on one frozen development binary. The original dynamic campaign stops at a typing startup font-
trace rejection after scroll succeeds. Its empty-text correction preserves unknown/missing-family
rejection and requires positive resolved text; empty input/mirror runs legitimately have no glyph
family. Source and hardware regressions pass, while fixed-source native replay remains unexecuted
under its later locked-console preflight. Release artifacts alone do not establish performance.

Example requires a drawable native desktop and is not execution evidence:

```text
FRET_TEXT_SYSTEM_FONTS=0 FRET_TEXT_FONT_TRACE_ALL=1 CARGO_BUILD_JOBS=1 cargo run -p fret-vnext-render-probe --locked --offline -- --scenario local-edit --mounted-elements 1000 --bundled-fonts --diagnostics --output /tmp/fret-exact-mounted.json
```

The separately ignored `native_manifest_window_transfer_*` test exercises a dynamic second
offscreen target/Window and one Entity's occurrence moving between exact Window Resource scopes.
It opens A and handles setup before registering/opening B through the existing lifecycle owner.
Two cycles of child/local edits, transfer, old-source clicks and scoped changes retain every
intermediate frame: sixteen logical actions explicitly drive the input Window and its sibling,
without a cross-Window atomicity claim. Four startup/setup plus 32 action frames and one A frame
after B closes total 37 actual UI submissions/readbacks (A19/B18). Twenty-three independent literal
reference submissions/readbacks and every readback copy are separately counted. All 320x240 RGBA
bytes, real count/scope glyphs, the preserved Entity identity, actual handler-scope reads and final
zero-resource/drop/exit boundaries are checked. References freeze both the native default clear
and ordinary Text's FixedFromStyle policy; the original incomplete-reference failures remain.
This original required-hardware test remains a cfg(test) offscreen correctness fixture. The later
`lifecycle` CLI below reuses its ordinary authoring fixture but has its own version and receipt.
See the [transfer receipt](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-01_WINDOW_TRANSFER.md)
for exact scope, source review and costs. Surface rebind, actual device loss/restart, native CLI
integration, complete memory and release costs remain separate gates.

`--scenario lifecycle --warmup 0 --frames 16 --bundled-fonts` selects a separate, destructive
bounded script: workload 10 / receipt schema 11 / script 1. It reuses the existing native owner,
lifecycle, observed backend and ordinary two-Window transfer fixture. It requires
`FRET_TEXT_SYSTEM_FONTS=0`; `--rows` is recorded but does not scale this fixed fixture, and a
`--heap-profile` request is rejected before creating output. A feature-enabled binary remains
ineligible for timing comparisons even without an active profiler. Example (requires a drawable
native desktop; this is not evidence of execution):

```text
FRET_TEXT_SYSTEM_FONTS=0 FRET_TEXT_FONT_TRACE_ALL=1 CARGO_BUILD_JOBS=1 cargo run -p fret-vnext-render-probe --locked --offline -- --scenario lifecycle --warmup 0 --frames 16 --bundled-fonts --diagnostics --output /tmp/fret-lifecycle.json
```

A completes its first/setup GPU frames before B's OS creation request. B uses the first
surface-compatible context's original Device/Queue and loss latch, with an independent Renderer
and a fresh surface. Four startup/setup frames, sixteen actions driving the input Window then its
sibling, and A's interaction after B's acknowledged close/destruction require 37 script frames.
Every extra OS redraw remains recorded separately. Completed script frames must actually contain
the fixed 320x240 logical fixture at their observed physical size and scale. Each pair validates the two corresponding
requested frames' frozen observations, preserving the Entity identity from A setup; later redraws
cannot repair their state. Startup/publication, setup, close and recovery boundaries are recorded
separately from frame work. Initial CPU publication precedes redraw timing; those boundaries are
inclusive script durations, not isolated publication CPU costs or steady latency samples.

After all submitted work completes, the script intentionally destroys the actual shared Device,
boundedly observes `Destroyed`, queues two A input packets and requests redraw. Known loss must
retain both packets and produce zero ordinary frames. Consuming event-loop Drop returns the same
native owner through its original startup custody. The same lifecycle must yield the typed retained
process-boundary handoff with its original Dispatch failure. No replacement Device, supervisor
child or physical-driver reset is claimed. The
[lifecycle receipt](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-01_NATIVE_LIFECYCLE.md)
separates CPU mock execution, existing offscreen GPU regressions and still-required native surface
execution. Complete ownership/copy/live-set accounting, exact mounted-element scales and five
release comparison pairs remain open.

Serial steady requests send real portable `PointerEvent::Wheel` events at logical (20,120)
through the existing native lifecycle ingress. Alternating delta Y -64/+64 expects offset Y
64/0, continuing the same sequence across warmup and measurement. The script never sets offsets
or manufactures extents. Each request records `before` offset/revision/viewport/content/max offset,
a full `expected` snapshot (including unchanged extents) and `delta_y` in `inputs[].trigger`. Its presented frame
records `scroll_observed` with the same scalar fields, alongside `input_id`, `frame_id`, metrics,
present return and GPU completion observations. The `scroll_results` receipt object describes
this scenario's ownership and oracle.

The scalar snapshot is taken immediately after the delegated redraw returns, next to the existing
authoring observations, before polling GPU callbacks. It is attached only to the frame produced
by that redraw. Multiple frames from one redraw fail rather than assigning the final mutable
state to an earlier frame. A matching GPU callback validates that frame's frozen offset, exactly
one revision increment and unchanged measured extents. A wrong or missing observation fails and
remains attached to its original frame; a later correct redraw cannot repair it or acquire its
input latency. Physical GPU completion remains accounted even on semantic failure; the unfinished
input is finalized as dropped or timed out. Integration success still requires every admitted
request, the real resize and exactly one acknowledged surface release.

The injected correctness test reuses the current publication/frame-driver/close/final-exit cycle:
setup, wheel down, real local-panel click while scrolled, wheel up, then existing remaining actions.
It checks measured extents, offset/revision changes and panel continuity, and exports authoring
counts as observations without imposing a zero-authoring gate. The current fixed physical-owner
handoff excludes bound Scroll owners; a local panel edit keeps selective View authoring but
reconstructs physical nodes. Its costs remain observations, not an accepted locality budget.
The original non-scroll fixture retains its exact physical-reuse assertions. The ignored required-hardware
pixel test reuses `OffscreenBackend`, its complete manifest path, real font services, validation
scope, queue completion and readback. On its existing 320x240 target it uses a 112px viewport;
fixed chrome/panel and outside-viewport bands stay identical, a row-interior sample changes from
row zero's color to row three's color after 64px, and scrolling back restores every initial pixel.
An interior crop containing actual glyph ink must also match the initial pixels translated by
64px and differ from the unshifted ink mask. The backend traverses all manifest chunks so the
independently owned panel participates in the complete Window chunk. All three fixtures require
exactly one chunk per frame, including after panel creation; Entity ownership is separate from
the renderer chunk boundary.

Parent validation commands (not evidence that these checks have run):

```text
CARGO_BUILD_JOBS=1 cargo nextest run -j 1 -p fret-vnext-render-probe --locked --offline -E 'test(scroll_results) | test(scroll_request) | test(later_correct_scroll_redraw)'
FRET_TEXT_SYSTEM_FONTS=0 FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES=0 CARGO_BUILD_JOBS=1 cargo nextest run -j 1 -p fret-vnext-render-probe --locked --offline -E 'test(native_manifest_scroll_results_wheel_clips_and_restores_real_offscreen_pixels)' --run-ignored ignored-only --no-capture
```

Required hardware adapter failure is a failure, with no early-return pass. Injected tests cannot
prove shaped GPU pixels; offscreen GPU completion/readback cannot prove an OS surface or native
presentation acknowledgement. A locked console supplies no OS-surface PASS. The default 2 warmup
and 8 measured requests are smoke sizes. No performance verdict, complete measurement-counter
coverage or U26/U29 closure follows from this addition. A frozen comparison still requires at
least five alternating baseline/candidate pairs, at least 120 rendered warmup and 600 measured
frames per steady scenario, the same scroll content/input/oracle on both sides, matching run
tuples and all applicable gates. Existing non-scroll receipts are not the new scenario's baseline.

The default visible Window needs a working native display/compositor. `--hidden` is an explicit
experiment: Metal can reject drawable acquisition for an occluded Window, and the current host
does not yet defer that transient frame. Such a run fails; it is not silently skipped.
For an unattended macOS run, prefix the command with `caffeinate -d -u` to keep the display awake
for the child process, as the native CI job does. This does not make hidden or occluded Windows
drawable; their failures still remain in the receipt.

`--diagnostics` enables default-off native phase durations, UI-owner costs, and renderer counters. Redraw, backend
render/present, and completion observations are always collected by this probe; timing-only means
those coarse observations remain while detailed counters are disabled. JSON serialization happens
after the event loop. Phase `render` includes UI layout/paint and backend work; `render_cpu_us`
measures the backend call. `input_to_present_return_us` separately measures scripted input admission
through the corresponding backend present-call return.

Heap profiling is an explicit native-only opt-in. The `heap-profile` feature adds the exact
`dhat = 0.3.3` dependency and installs DHAT's standard `Alloc` as the global allocator only for
that feature. `--heap-profile PATH` starts one standard `dhat::Profiler` after the receipt output
path has been opened with `create_new` and the heap path has been checked with `create_new`, and
before the probe runtime is constructed. The heap path must not already exist; an output/heap path
alias is rejected by the same create-new check. The standard DHAT JSON remains at `PATH`, while
the structured receipt records the path, non-empty status, and JSON parsing plus DHAT v2 Rust-heap
format markers. This is not a separate full DHAT schema validator. A profiler write failure
fails the probe and is never silently ignored. Startup failures after the profiler starts still
drop the profiler so DHAT can write a partial profile.

The receipt always reports whether the feature was compiled, whether profiling was requested, and
whether it was active. Without the feature, `--heap-profile` is rejected before any requested file
is created. The unprofiled timing campaign requires the feature to be absent: a feature-enabled
build uses DHAT's allocator even without an active Profiler and is excluded from that campaign.
The receipt records this distinction; every other admission requirement still applies. An active
profile adds profiler overhead to timing observations.

Each presented frame created during a real `RedrawRequested` records optional
`heap_at_redraw_start` and `heap_after_redraw` snapshots plus `heap_delta`. Snapshots use standard
DHAT `HeapStats` fields: cumulative `total_bytes` and `total_blocks`, current `curr_bytes` and
`curr_blocks`, and the profile-wide byte peak `max_bytes` with `max_blocks` blocks at that byte
peak. DHAT totals include the full requested size of reallocations; they do not represent copied
bytes, unique owners, or allocator capacity. The delta reports cumulative allocated bytes/blocks
and signed current-live changes between the two snapshots. DHAT's lock is released before these
values are written into the frame container. These are process-wide Rust allocator observations:
background-thread activity is not exclusive frame attribution, and existing frame, input-ledger,
renderer, and performance observations contribute to the overall profile as well.
The separate `heap_profile.redraws` list preserves every observed redraw while profiling, including
callbacks that present no frame or fail. Its indices delimit the presented-frame slice; equal
indices mean no frame was appended. Recording this list occurs after the sampled boundary, so its
own storage growth remains in the profile without being assigned to that callback's delta.

The lifecycle fields `runtime_before` and `event_loop_returned_after` are boundary snapshots.
The latter is taken after the `Probe` has been dropped by the event loop, while the shared state,
device clone, and receipt inputs remain alive; it is not a process-exit or complete-live-set
sample. The Profiler is dropped before receipt construction and JSON serialization. When profiling
is disabled, frame heap fields and lifecycle snapshots are `null`.

The separately ignored `u26_injected_backend_structural_scaling_evidence` test exercises the real
UI publication/layout/paint lifecycle with an injected backend and `NullRenderServices`. Its
optional `heap_frame` observation begins before each event enqueue and ends immediately after the
successful `drive_window` return, before test assertions and evidence storage. Startup begins
after initial batch publication. Run this manual test explicitly with the `heap-profile` feature
to obtain process-wide Rust allocation deltas and whole-profile high-water counters; ordinary
tests pass observation disabled and never access an inactive Profiler. These values include the
injected backend and harness. They do not establish per-owner allocation, a per-edit peak, actual
GPU behavior or release timing, and do not satisfy the complete U26 memory gate.

`scene-storage-diagnostics` is a separate default-off feature for the unique Recorded two-Vec
payload family. It forwards Core's hidden lifetime counter bridge and adds scalar snapshots to
the existing exact-mounted CPU fixture. One ignored case runs one scale per isolated process:

```text
FRET_EXACT_MOUNTED_SCALE=1000 CARGO_BUILD_JOBS=1 cargo nextest run -p fret-vnext-render-probe --features scene-storage-diagnostics --locked --offline --run-ignored ignored-only --no-capture -E 'test(exact_mounted_full_cycle_recorded_storage_evidence)'
```

Recorded-lifetime observation version1 samples before owners, during the actual render borrow,
immediately after each successful native-driver return, after close, terminal exit and explicit
owner Drop. Each snapshot consists of multiple atomic loads; admit only isolated fixture seams
with quiescent creators/destructors. It is not a concurrent census. Created/destroyed count payload
groups once across clones; the final event follows both Vec destructors, not Arc control, closure,
shared-slice or GPU release. Actual live capacity excludes those other families and is not a peak,
exclusive publication-role total, allocator/RSS measure or performance verdict. Feature-enabled
guard storage/atomic work and receipt observations belong to a new tuple; timing builds omit this
feature. See the [lifetime evidence](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-02_RECORDED_STORAGE.md).

Receipt schema 4 retains `ui_work`, `renderer_work`, explicit frame `phase`, `role`, and
`input_id`, and complete chunk-manifest observations. Phase distinguishes startup/setup/warmup/measured/resize/close; role distinguishes the
first startup frame, a requested frame, and an extra redraw. The `inputs` ledger records every
admitted request, its phase/trigger/local revision, monotonic admission offset, matching frame ID,
and outcome. Request IDs include unchanged-present and resize requests, not only pointer inputs.
Resize consumes its request only at a newer metrics revision and the requested physical size.
Rendering/discard alone never consumes a request. Extra redraws have no input ID or input latency.
Only matching GPU callbacks complete an input. Early failure finalizes outstanding requests as
dropped; reaching the overall probe deadline finalizes them as timed out. Neither can pass the run.
The serial script does not coalesce inputs. Global, warmup and measured counts retain their admitted
denominators and completed observations over the declared 8,333 microsecond deadline. The comparison
uses integer microseconds; polling and host scheduling remain included. Counts and serialization
are computed after measurement, except the final close check. Prior receipts, including schemas 2 and 3, remain immutable.

UI observations live outside
retained Window products and do not enable pointer-bearing tree debug telemetry. `publication` is
inclusive of preparation, validation, commit, retirement, and activation; full-rebuild lowering/mount,
runtime-prepare, and retirement fields are subsets of that interval. Layout and paint include their
post-phase inventory checks. `phase_retained_inventory.calls` counts checks and `elapsed_us`
their wall time. `visits` counts only the named tree-node, legacy-binding frame-record, static-pointer
frame-record, and code-free frame-record predicate invocations reached before short-circuit return.
It excludes earlier tree fields, nested fields, reverse indexes and publication directories. Zero
named visits after an early tree-field rejection does not mean zero validation work. These are
logical checks in the instrumented path, not CPU memory loads or heap bytes; compiler optimization
and observer overhead remain separate measurement concerns.
`mounted_frame_elements` counts actual current frame records; it is
distinct from `--rows`. Full-rebuild counts exclude failed lowering before a complete candidate,
clean-shell clones, detached-row paths, and tree-only nodes. Initial publication occurs before the
first timed redraw and is not charged as a steady-frame publication.

`ui_work.node_work` counts actual layout, measure, prepaint, and paint operation calls, including
repeated/probe calls rather than unique nodes. Layout/measure `*_performed` counts enter the node
kernel; paint `paint_performed` counts the non-replay path, including passthrough. Early cache/clean
returns do not increment performed counts. Missing/reentrant returns can also separate calls from
performed work, so their difference is not a cache-hit count. The optional observation is borrowed
through the current phase and its reborrows; it is not retained in the tree or enabled via debug
telemetry. It does not count every cache replay record, retained inventory field, allocation, or byte.

Renderer counters retain their existing profiling gates. The geometry byte total covers named
instrumented writes only; texture counters retain their documented best-effort attribution. Zero
encode-family timings without `FRET_DIAG_RENDERER_ENCODE_FAMILY_PROFILE` do not prove zero work.
These observations do not yet cover complete U26 node visits, heap ownership attribution, native
or GPU memory, live-set envelopes beyond the optional DHAT snapshots, or all publication paths.
They cannot establish cost-protocol admission by themselves.

`queue.on_submitted_work_done` provides a host completion observation including the explicit 1 ms
polling cadence and event-loop delay. Present timing measures the submit/present call return.
Neither establishes a GPU timestamp or physical display scanout. A failure or incomplete journey
returns nonzero and retains available observations. Bootstrap retains the first original error,
polling panic becomes a failure, and close-time recovery cannot qualify as success after release.
Output uses create-new semantics.

Raw root/child authoring counts expose complete-root fallbacks after local invalidation. They do
not assert physical product reuse. The frozen U26 campaign, resource/pixel equivalence, cold-author
trials, and U29 decision remain separate gates.

The default-off `scene-encoding-reference` feature adds the internal
`--direct-compact-reference` comparison flag. A true request requires one of `local-edit`,
`unchanged-present`, `pointer-only`, or `all-dirty`, exact `--mounted-elements` 100/1000/10000,
and `--bundled-fonts`. Unsupported requests fail before output reservation or Window creation,
including in a build without the feature. Configure the fresh existing Renderer once; use the
same feature-enabled executable for both current and direct comparisons. No per-frame mode
switch, cache reset, alternate host, or production strategy choice is introduced.

Direct re-encodes the validated complete manifest into the existing primitive streams and full
uploader, retaining resource preparation/caches while bypassing both scene-encoding caches and
payload alignment. Seven feature-gated renderer-work scalars observe actual route/call boundaries;
requested/applied mode alone is not execution evidence. Exact native receipts use schema14 with
unchanged workload11; CPU/GPU fixture ledgers retain their separate schema13. Selected surface
format/present mode/alpha/desired latency come from actual configuration. Host outstanding current
and peak count successful presents awaiting accepted completion callbacks, including event-loop
lag; neither they nor desired latency establish physical GPU queue depth or an enforced bound.
The [frozen contract](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U28_DIRECT_COMPACT_REFERENCE_CONTRACT_2026-11-02.md)
and [bounded validation](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U28_PROGRESS_2026-11-02_DIRECT_REFERENCE.md)
separate this reference from native replay, paired release timing and complete U26-U29 admission.

The ignored `native_manifest_exact_mounted_full_cycle_heap_evidence` case uses the existing
`heap-profile,scene-encoding-reference` feature combination for one prepared-device actual-GPU
journey. Set `FRET_EXACT_MOUNTED_SCALE` to `100`, `1000`, or `10000` and explicitly set
`FRET_U28_DIRECT_COMPACT_REFERENCE` to `0` or `1`, alongside the fixed-font hardware-test environment.
One isolated nextest invocation profiles all nine original UI frames through close/final exit
and run-local owner destruction; the Device and six literal references are prepared beforehand.
Drive snapshots stop at completed-readback driver return, before full projection/receipt work
that remains part of the gross cycle. Ordinary exact hardware tests keep profiling disabled.
The [allocation observation contract](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_GPU_HEAP_CONTRACT_2026-11-02.md)
and [actual results](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-02_GPU_HEAP.md)
retain requested/reallocated bytes, tracked-window live/profile-peak values and all diagnostic
costs. They provide no native-surface, release-timing, RSS/GPU-memory, copy or exclusive-owner verdict.

The default-off `managed-validation-native` feature adds the separate `--managed-validation`
script. It requires `--bundled-fonts`, `FRET_TEXT_SYSTEM_FONTS=0` and the fixed font profile.
Explicit `--scenario`, row/scale, frame/warmup, direct-reference and heap-profile selectors are
rejected; this route always runs its own ten logical checkpoints beside 32 retained rows.
The ordinary native/lifecycle handlers and their frozen protocols remain separate. Build-only
verification is `cargo build -p fret-vnext-render-probe --features managed-validation-native`.

The script uses actual Tokio Tasks for supersession, cancellation, one accepted `Valid 7` result
and close with pending work. Its decisive result wait has no millisecond heartbeat: a native
proxy callback must run the typed runtime completion and request the exact live binding's redraw.
Window release, independent controls capture destruction, final exit, Tokio drain, script join and
dispatcher/proxy cleanup are separate required facts in `native-managed-validation-v1` evidence.
That receipt explicitly makes no native-pixel, performance or complete-memory claim.
The [native contract](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_NATIVE_MANAGED_VALIDATION_CONTRACT_2026-11-02.md)
and [progress note](../../docs/workstreams/fret-vnext-architecture-refactor-v1/U26_PROGRESS_2026-11-02_NATIVE_MANAGED_VALIDATION.md)
record source/fixture acceptance and the still-unverified OS route. A fresh passive unlocked,
on-console admission check is required before running the OS script; current locked-console
evidence does not admit a Window attempt.
