# Window Command Availability Snapshot v2 - Maintenance

Status: Maintenance Oracle

The original delivery slices are complete. This lane now preserves the bounded, frame-scoped,
attributable command-availability contract during vNext migration.

## Maintain

- Pointer movement must not synchronously publish full command availability.
- Same-frame focus traversal reuse and route attribution must remain covered.
- Existing diagnostics and performance gates remain the evidence oracle for changes in this area.

## Conditional Follow-On

Promote a new first-party threshold or diagnostics flag only when an active vNext unit or a
reproduced regression requires it. Do not resume this lane as a parallel feature roadmap.
