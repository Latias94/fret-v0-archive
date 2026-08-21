# `fret-render`

`fret-render` owns Fret's backend-neutral frame, target-lifetime, presentation, and release
acknowledgement contracts. It deliberately contains no GPU API, window toolkit, browser API, or
host lifecycle implementation.

The host owns the real Window or Canvas through `SurfaceTargetOwner`. A renderer receives a
move-only `SurfaceTargetLease`; raw handles are borrowable only under the target-thread callback,
and an exact release acknowledgement is required before the host can drop or recreate the target.
Target, binding, and metrics generations are checked independently so stale work fails closed.

## Concrete renderer

The default concrete implementation lives in [`fret-render-wgpu`](../fret-render-wgpu/README.md).
The wgpu crate owns devices, surfaces, pipelines, uploads, atlases, and present calls; this crate
does not re-export those implementation details.

## Public surface

The stable contract is intentionally small: `RenderFrame`, `RenderBackend`, `RenderCoordinator`,
`SurfaceTargetLease`, generational target coordinates, presentation tickets, and release
acknowledgements. Host and facade crates select a concrete backend during composition.

## Refactor gates

- Tests: `cargo nextest run -p fret-render`
- Formatting: `cargo fmt`
