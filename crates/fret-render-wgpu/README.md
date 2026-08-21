# `fret-render-wgpu`

Concrete wgpu backend implementation for Fret rendering.

This crate owns wgpu instances, adapters, devices, queues, surfaces, pipelines, uploads, atlases,
and present calls. It consumes the backend-neutral contracts from `fret-render` and does not own
the native Window, browser Canvas, event loop, or host lifecycle.

## When to use

Composition and renderer integrations select this crate when wgpu is the chosen backend. Host
crates should depend only on `fret-render`; they must not name wgpu types or backend policy.

## Status

Experimental learning project (not production-ready).
