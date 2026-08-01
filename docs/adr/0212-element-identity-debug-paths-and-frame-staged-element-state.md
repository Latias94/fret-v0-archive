# ADR 0212: Element Identity Debug Paths and Frame-Staged Element State

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "amended_by": [
    "0334"
  ]
}
-->

vNext amendment status (2026-07-19): ADR 0334 preserves element keys for paths, slots, diagnostics,
and frame staging but forbids treating them as durable dynamic value identity. The implicit lag ring
has been deleted. Typed element-state maps remain migration-only U9b debt until View/Resource and
sealed kernel state own every surviving value. U9a requires the remaining legacy path to fail
closed for epoch-zero purposes rather than treating element identity as an owner.


## Upstream references (non-normative)

This document references optional local checkouts under `repo-ref/` for convenience.
Upstream sources:

- Zed: https://github.com/zed-industries/zed

See `docs/repo-ref.md` for the optional local snapshot policy and pinned SHAs.
Status: Accepted

## Context

Fret uses a declarative, per-frame element tree (ADR 0028) with cross-frame state keyed by stable
identity. Today, element identity is represented as `GlobalElementId(u64)` for performance and
portability. This is a good runtime key but it is weak for:

- diagnosing focus/hover/capture issues (opaque IDs),
- inspector navigation to source callsites,
- debugging list keying mistakes (unkeyed reorder, duplicate keys),
- preparing for GPUI-style cached subtree execution (skip subtree execution without losing state/deps).

Zed/GPUI uses a path-based identity (`GlobalElementId(Arc<[ElementId]>)`) built through
`Window::with_global_id`, and stages element state across frames via `rendered_frame`/`next_frame`
with an explicit "accessed keys" set.

We want to close the debuggability gap while preserving Fret's lightweight runtime key and keeping
`crates/fret-ui` mechanism-only.

## Decision

### 1) Keep `GlobalElementId(u64)` as the runtime key

`GlobalElementId(u64)` remains the stable key for:

- migration-only element-local state (`(GlobalElementId, TypeId)`),
- routing targets (focus, actions, timers),
- declarative bridge mapping (`GlobalElementId -> NodeId`).

### 2) Add a diagnostics-only identity debug registry

Behind the `fret-ui/diagnostics` feature, record a debuggable "path" for element IDs:

- root name (per window root),
- callsite location (`file:line:col`),
- keyed salt hash (or slot for unkeyed children),
- parent chain.

This registry is best-effort and is used for:

- inspector display (hovered/focused element path),
- warnings that point to source (unkeyed reorder, duplicate key),
- future tooling (navigate-to-source).

It must not participate in correctness-critical decisions.

### 3) Add debug diagnostics for keying correctness

In debug builds (and/or diagnostics feature):

- unkeyed list reorder warnings must include callsite location,
- keyed list rendering must detect duplicate keys at a single callsite and emit a warning with
  source location.

### 4) Frame-stage migration state without implicit resurrection (amended by ADR 0334)

Replace `last_seen_frame` mark/sweep with frame-staged state buffers:

- `next_state`: states touched during the current frame execution,
- `rendered_state`: states from the immediately preceding frame.

State access moves a state from `rendered_state` into `next_state`. Explicit view-cache reuse touches
its recorded state keys. If neither normal rendering nor an explicit cache product touches a state
for one complete frame, the following frame boundary destroys it. No time-based ring may make a
later element with the same key recover the value.

This two-buffer staging is a migration mechanism, not the vNext durable-state model. Persistent user
state belongs to Entity/View or Resource; built-in cross-frame interaction state must be a sealed
kernel-owned state kind. Cached subtree execution preserves only explicitly recorded products.

## Consequences

- Runtime identity stays fast and portable.
- Debuggability improves without inflating `GlobalElementId`.
- Keying mistakes become actionable (source locations; duplicate key detection).
- Cached subtree state preservation is explicit rather than inferred from elapsed frames.

## References

- ADR 0028: Declarative element tree + element state: `docs/adr/0028-declarative-elements-and-element-state.md`
- ADR 0036: Observability/inspector hooks: `docs/adr/0036-observability-tracing-and-ui-inspector-hooks.md`
- GPUI identity + state staging (non-normative): `repo-ref/zed/crates/gpui/src/window.rs`
