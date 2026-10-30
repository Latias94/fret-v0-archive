# U27 storage experiment validation

Source baseline: `17ade81415`, plus the saved test-only source diff. This bundle characterizes
current-product failure custody and two offline immutable-description layouts; neither prototype
is a production publication representation.

`raw-validation.zip` retains received and final source, exact serial commands/results, ordinary
and diagnostic tests, the manual scale experiment and source reviews. `manifest.json` identifies
the archive and every member with SHA-256.

| Validation | Result |
| --- | --- |
| UI library without diagnostics | 1,612 passed; 2 manual tests ignored |
| UI library with diagnostics | 1,621 passed; 2 manual tests ignored |
| Explicit three-scale description experiment | 1 passed |
| Strict all-target UI Clippy, both configurations | Passed |
| Crate formatting, layering, ADR/workstream and whitespace checks | Passed |
| Final independent source review | Three report issues and the oracle resolved; no remaining must-fix |

Earlier validation failures remain separate: the received fixture referenced a store-only field
on `WindowUiRuntime`; the replacement test consumed its last root owner before pending validation;
and its retired-binding oracle expected a handler error even though the source publication had
already been removed. The corrections are confined to tests. No production admission rule,
retention audit, Entity lifetime or handler error behavior was changed.

The independent source review distinguishes representation copy counts from allocator totals,
page-probe visits from all lookup work, and the fixture's absence of populated NodeIds from a
general type guarantee. Source review did not run Cargo. The manual experiment's fixed shape,
four owner groups and synthetic sorted page order cannot prove dynamic-tree handling or select
the final physical product representation. All U26/U27 release, owner-memory and native/GPU gates
remain separately required.
