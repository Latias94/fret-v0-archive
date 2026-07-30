# Diagnostics Performance Attribution v1 - Maintenance

Status: Maintenance Oracle

This lane preserves the existing attribution vocabulary and its evidence. It is not an independent
feature queue while the vNext refactor is active.

## Maintain

- Keep bundle, stats, diff, triage, and trace projections additive and schema-versioned.
- Preserve actionable attribution for existing layout, paint, dispatch, diagnostics, and command
  publication metrics.
- Run the manifest gates when an owning subsystem changes one of these projections.

## Conditional Follow-On

Deeper spans or new attribution keys require a concrete regression or an active vNext unit that
cannot be verified with the existing contract. Record that work in the active owner first.
