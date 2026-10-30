# vNext native GPU probe

Internal U26 integration evidence. This package is not a supported application starter or a
performance acceptance suite.

```text
cargo run -j 1 -p fret-vnext-render-probe -- --diagnostics --output /tmp/fret-gpu-probe.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario unchanged-present --output /tmp/fret-unchanged.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario pointer-only --output /tmp/fret-pointer.json
cargo run -j 1 -p fret-vnext-render-probe -- --scenario all-dirty --output /tmp/fret-all-dirty.json
cargo nextest run -j 1 -p fret-vnext-render-probe
```

The native process creates a visible Window with the actual wgpu backend, renders static keyed
rows, creates a child Entity through a portable pointer action, applies child updates, resizes,
and closes through acknowledged surface release. Resize succeeds only after a presented frame uses
the requested physical size and a newer metrics revision and receives its GPU completion callback;
each raw frame records that revision, physical size, and scale factor. `--rows` counts mounted rows, not elements or
virtualized logical data. Extra OS redraws remain in the receipt. The first `--warmup` steady
requests precede `--frames` measured requests. Each request waits for its corresponding presented
frame's GPU completion, so each completed warmup request also has a rendered frame. The default
`local-edit` scenario changes the child Entity. `unchanged-present` explicitly requests presentation
without a state mutation; `pointer-only` queues a fixed movement over the static rows. Every scenario
retains startup, child creation, resize and close. These two additional scenarios verify no child
revision changes; injected-lifecycle tests also preserve root/child authoring counts.

Workload version 2 adds `all-dirty`: after setup, each click of the top control changes the root
scene revision and the child panel's scene revision through their real Entity update contexts.
Every row's label and text paint, the root/child labels and the root background change, while the
keyed topology and row count stay fixed. The child's independent local edit count stays zero.
Receipts include each request's `all_dirty` revision, the corresponding frame's `scene_revision`
and the total `scene_updates`. This is a whole-scene source mutation workload; it does not assert
that clipped content is drawn, that every layout node runs, or that a compact reference is proven.
Version 2 changes the shared text/paint content, so earlier receipts without `workload_version`
are integration history and cannot be compared as the same content baseline.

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

Receipt schema 3 retains `ui_work` and `renderer_work` and adds explicit frame `phase`, `role`, and
`input_id`. Phase distinguishes startup/setup/warmup/measured/resize/close; role distinguishes the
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
are computed after measurement, except the final close check. Prior schema 2 receipts are immutable.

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
These observations do not yet cover complete U26 node visits, heap allocations/copies, live-set
envelopes, or all publication paths. They cannot establish cost-protocol admission by themselves.

`queue.on_submitted_work_done` provides a host completion observation including the explicit 1 ms
polling cadence and event-loop delay. Present timing measures the submit/present call return.
Neither establishes a GPU timestamp or physical display scanout. A failure or incomplete journey
returns nonzero and retains available observations. Bootstrap retains the first original error,
polling panic becomes a failure, and close-time recovery cannot qualify as success after release.
Output uses create-new semantics.

Raw root/child authoring counts expose complete-root fallbacks after local invalidation. They do
not assert physical product reuse. The frozen U26 campaign, resource/pixel equivalence, cold-author
trials, and U29 decision remain separate gates.
