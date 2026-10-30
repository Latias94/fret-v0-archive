# Child-local Dialog publication evidence — 2026-10-30

This evidence set documents a bounded maintainer repair for a nested child View introducing its first Dialog overlay. In `PreparedPreservedWindowUiShell::compose`, the repair removes the nonempty-overlay guard and forwards the freshly lowered overlays to the existing detached mount helper. Exact single-hole/member admission remains required. Overlay-bearing current products retain the pre-authoring full-root fallback.

| Evidence to attach | Established result |
| --- | --- |
| Public regression red/green | Actual exit 100 before repair; 1 PASS after repair, including child-only render counts, Dialog focus and button/Escape close/reopen behavior. |
| Facade suite and strict lint | 91 PASS under `--no-default-features` (includes the public regression); strict facade Clippy PASS under `--all-targets -- -D warnings`. |
| Owner regression red/green and restoration record | Old-guard exit 100 with concrete `WindowPublication(PlacementPlanMismatch { .. })`, exact restoration of repaired owner source, and focused green 1 PASS. |
| Independent implementation review | No concrete must-fix in the two production edits, public regression, or bounded owner-test design. |

The owner regression checks detached candidate inventory, exact placement members, preserved sibling output, one child render with no parent/sibling rerender, and unchanged current head/route anchors after discard. It stops before runtime publication and interaction-patch application; the public regression supplies the end-to-end focus and handler behavior evidence.

Neighboring publication/Resource suites each pass 63 tests without/with diagnostics. Strict
all-target UI lint in both modes, facade lint, package formatting and document/layering checks
pass. `raw-validation.zip` retains exact commands/raw outputs, baseline/final source, owner and
public runtime failures, saved guard states and exact restoration, source intake and independent
review. `manifest.json` hashes every member and the archive. The build uses pinned Rust 1.92,
one Cargo job, locked/offline dependencies and the shared target. These are test-profile
correctness records, not an admitted release tuple or invocation-time binary attestation.

Coverage does not establish native/web pixels, broader overlay policy, general backend cleanup, heap behavior, performance timing, or release readiness. The archived cold S2 overall result remains **FAIL**, with its original evidence immutable. This evidence set records a maintainer repair without changing that cold result.
