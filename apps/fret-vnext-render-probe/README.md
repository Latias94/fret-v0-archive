# vNext native GPU probe

Internal U26 integration evidence. This package is not a supported application starter or a
performance acceptance suite.

```text
cargo run -j 1 -p fret-vnext-render-probe -- --diagnostics --output /tmp/fret-gpu-probe.json
cargo nextest run -j 1 -p fret-vnext-render-probe
```

The native process creates a visible Window with the actual wgpu backend, renders static keyed
rows, creates a child Entity through a portable pointer action, applies child updates, resizes,
and closes through acknowledged surface release. Resize succeeds only after a presented frame uses
the requested physical size and a newer metrics revision and receives its GPU completion callback;
each raw frame records that revision, physical size, and scale factor. `--rows` counts mounted rows, not elements or
virtualized logical data. Extra OS redraws remain in the receipt. The first `--warmup` child
revisions precede the requested `--frames` revisions; startup/setup/resize frames are also retained.

The default visible Window needs a working native display/compositor. `--hidden` is an explicit
experiment: Metal can reject drawable acquisition for an occluded Window, and the current host
does not yet defer that transient frame. Such a run fails; it is not silently skipped.
For an unattended macOS run, prefix the command with `caffeinate -d -u` to keep the display awake
for the child process, as the native CI job does. This does not make hidden or occluded Windows
drawable; their failures still remain in the receipt.

`--diagnostics` enables default-off native phase durations and renderer counters. Redraw, backend
render/present, and completion observations are always collected by this probe; timing-only means
those coarse observations remain while detailed counters are disabled. JSON serialization happens
after the event loop. Phase `render` includes UI layout/paint and backend work; `render_cpu_us`
measures the backend call. These are not complete U26 cost attribution or allocator/byte counters.

`queue.on_submitted_work_done` provides a host completion observation including the explicit 1 ms
polling cadence and event-loop delay. Present timing measures the submit/present call return.
Neither establishes a GPU timestamp or physical display scanout. A failure or incomplete journey
returns nonzero and retains available observations. Bootstrap retains the first original error,
polling panic becomes a failure, and close-time recovery cannot qualify as success after release.
Output uses create-new semantics.

Raw root/child authoring counts expose complete-root fallbacks after local invalidation. They do
not assert physical product reuse. The frozen U26 campaign, resource/pixel equivalence, cold-author
trials, and U29 decision remain separate gates.
