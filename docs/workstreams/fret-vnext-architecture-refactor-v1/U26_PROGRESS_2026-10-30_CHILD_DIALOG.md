# U26 child-local Dialog publication — 2026-10-30

This maintainer slice repairs first-overlay publication from a nested child View. The reviewed base is `a63ed72deb876dd71eaffa5aad6e3f5d3551e38d`; the exact source patch, toolchain, commands, failures and review are retained in [the evidence bundle](evidence/u26-child-dialog-2026-10-30/README.md).

The production repair has two changes in `crates/fret-ui/src/publication.rs`: remove the partial composer's blanket nonempty-overlay rejection, and pass that same fresh `overlays` vector to the existing `mount_detached_window_lowering` call. The already-authored child patch now supplies the complete detached base-and-overlay candidate without a root retry or second child render.

Admission remains bounded to an overlay-free current product with an exact single-hole shell. Placement/member checks, handler preparation and sealing, Resource environment validation, code-free inventory, and shared-description admission remain intact. Fresh overlay records retain owned storage. Existing interaction target validation preserves the new modal's initial content focus. An overlay-bearing **current** product still selects the existing full-root fallback before placement authoring.

| Evidence | Recorded result and scope |
| --- | --- |
| Public child-local regression | Actual red exit 100, then 1 PASS; event-created child, two openings, one child/no parent render per opening, initial focus, button/Escape close, trigger restoration, close/exit. |
| Facade suite | 91 PASS with `fret --no-default-features`, including the focused public regression. |
| Strict facade lint | PASS: Clippy for `fret --no-default-features --all-targets` with `-D warnings`. |
| Owner regression | Controlled old-guard red exit 100 with `WindowPublication(PlacementPlanMismatch { .. })`, exact repaired-source restoration, then 1 PASS. Covers detached composition, complete inventory, exact member lists, preserved sibling output, one child/no parent or sibling rerender, and discard head/route custody. |

The bounded independent review found no concrete must-fix. The neighboring publication/Resource
suites each pass 63 tests without/with diagnostics. Strict all-target UI Clippy in both modes,
strict facade Clippy, owning-package formatting, ADR/workstream/topology/layering and whitespace
checks pass. This slice reruns affected owner/facade suites; the earlier U27 full UI receipts remain
separate historical validation, not new full-suite results for this change.

No heap, allocation-free, performance-timing, host/pixel, broader overlay-policy, or complete gate claim is made. The archived cold S2 overall result remains **FAIL** and immutable; this maintainer repair does not change that result. No old trial was reopened.

The owner regression stops at detached composition and discard, preserving current head/route
custody. The separate public test executes committed events and current modal focus/handlers.
The temporary old guard was restored only for the owner runtime red and then replaced byte-for-byte
with the saved repaired source. No active mutation remains. Render counters are test observers;
all business state changes still come from admitted UI events in the owning Views.
