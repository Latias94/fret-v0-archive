# `fret-launch`

`fret-launch` is the frozen pre-vNext host-composition package. It remains only while native and web
consumers migrate and is then deleted.

Its characterized event-loop, scheduling, effect, platform, media, and hotpatch behavior is migration
input for focused owners:

- `fret-host-winit` owns native Window and event-loop lifetime;
- `fret-host-web` owns Canvas, browser scheduling, and DOM accessibility;
- `fret-live-subsecond` owns the optional engine adapter;
- `fret` owns default composition;
- `fret-render` and concrete renderer crates own rendering contracts and implementation.

Do not add a new driver surface, runner facade, public entry path, or host behavior here. Existing
APIs and tests are temporary characterization, not a vNext compatibility promise. See ADR 0338 and
the active vNext plan.
