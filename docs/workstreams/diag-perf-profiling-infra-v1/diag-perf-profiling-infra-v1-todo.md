# Diagnostics Perf Profiling Infrastructure v1 - Maintenance

Status: Maintenance Oracle

This lane is closed to proactive expansion during the vNext architecture refactor. Its retained
documents and registries are behavior evidence for existing diagnostics contracts, not an active
roadmap.

## Maintain

- Keep versioned performance keys, threshold keys, units, and additive schema checks consistent.
- Preserve current frame phase attribution and trace export behavior while owners migrate.
- Run the manifest gates when changing diagnostics, timing, tracing, or performance schemas.

## Conditional Follow-On

Add instrumentation only when a current vNext unit or a reproduced regression cannot be diagnosed
with the existing signals. Such work belongs to that active unit and must update this oracle only
when it changes the retained diagnostics contract.
