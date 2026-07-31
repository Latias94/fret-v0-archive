# Known Issues and Release Blockers

Fret's current branch is a source-breaking vNext replacement, not a supported application release.
Use [implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md) for contract/code status and the
[active plan](./plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) for closure order.

## Framework Blockers

### No supported application-authoring path

The twelve-noun facade is only partially implemented. The checked-in 0.1 demos and compatibility
packages remain migration and behavior evidence; they are not onboarding material. The legacy
scaffolds are deleted. U22 must replace the facade, host composition, public examples, and
independent consumer atomically before the branch can be presented as an application framework.

### Native and web hosts are incomplete

Host packages do not yet prove full startup, event-loop ownership, target replacement, shutdown,
or release behavior through an independent application. Internal demo runners cannot substitute
for that proof.

### Missing required Resources do not yet recover automatically

A failed render attempt records no successful Resource observation. Installing the missing Resource
therefore does not yet schedule the intended placement retry. The target contract is a
placement-owned, deduplicated missing-interest record that retries only the still-current
placement and never replaces the current window head on failure.

### Live-code patching is not a supported capability

The safe baseline is a supervised restart. Native in-process patching remains conditional on the
owner/epoch quiescence protocol, code-free retained state, atomic window publication, and measured
latency gates. It must remain disabled when those preconditions are not proven.

### Rendering is not yet proven chunk-native end to end

Existing renderer tests preserve important pixel and ordering behavior, but ordinary UI still has
fallback paths. The vNext claim requires complete window products, per-resource fallback closure,
and worst-frame plus local-edit upload evidence.

## Platform Diagnostics

### Windows: `thread 'main' has overflowed its stack` when launching demos

This usually indicates a regression in deep-tree traversal or intrinsic layout re-entry. Capture a
backtrace, identify the repeating frame, and run the narrow layout or traversal test before raising
the process stack. A larger stack can aid diagnosis but is not an architectural fix.

### Windows: `cargo build -p fret-demo --bins` fails with OOM / invalid metadata

Building every internal demo binary at once can exceed memory or file-mapping limits. Build the
specific binary under investigation and reuse the workspace target directory. This is an internal
repository workflow limitation, not evidence that a public application package is usable.

## Rendering Artifacts

- Pixelate backdrop clear-colored holes: [diagnostic note](./known-issues/effects_pixelate_holes.md).

Artifact notes describe observed renderer behavior. They do not define public API.

## Platform Limitations

### External OS file drag and drop on macOS (winit)

Current native ingress cannot guarantee continuous external-file hover updates while the pointer is
over the window. Drop and leave events remain useful, but hover-driven affordances must degrade
without assuming a full move stream. Keep framework drag-session semantics distinct from raw host
event availability.
