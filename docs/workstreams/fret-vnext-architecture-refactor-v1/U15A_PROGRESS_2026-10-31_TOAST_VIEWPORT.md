# U15a: restore viewport anchoring for existing toast positions

Date: 2026-10-31. Baseline: `21fc39dd0c`.
Status: original owner regression RED; corrected owner/library, original-listener gallery
integration and strict lint GREEN. Repository acceptance is retained in the archived receipt.

## Failure and correction

Preparing a bounded gallery listener migration exposes an existing placement failure before any
listener is changed. The actual BottomLeft toast has layout and visual bounds `(24, 0, 356, 56)`
in a `1000x700` window and full-size owner layer; its expected y is `620`. A separate named-owner
probe at BottomCenter also occupies the top edge. Generic toast existence cannot detect this.

The toast owner nests its absolute position stacks in a FocusScope with Auto dimensions. Its
content envelope supplies the containing block, allowing bottom offsets to resolve against the
small content height instead of the viewport. The existing FocusScope now receives the render
bounds' explicit pixel width and height. No new wrapper or layout-engine rule is introduced.
The position formulas, offsets, entry/exit motion, stack ordering, focus trap and toast requests
are preserved. The viewport dimensions refresh on each rebuild, including resize and mobile.

Two owner regressions reuse the existing real UiTree and service doubles. They cover all six
positions with one toast, and all six with a previously retained independently positioned toast
under the same named owner. Each reuses its tree through desktop `1000x700`, resize `900x520`
and mobile `600x420`. Layout, visual and semantics bounds must match viewport edges and widths
within one pixel after normal motion settles. Original tests fail at y=0 versus y=634 for their
42px content; the same tests pass after only the existing FocusScope's layout changes.

## Validation and preservation boundary

The two new tests pass, then the complete default UI-kit library passes 604 tests with zero skips.
Only the production file differs between the frozen original RED and corrected GREEN owner
inputs; the same formatted regression source, manifests, lockfile, toolchain and configuration
remain. Independent source review identifies no must-fix in its stated production/test scope;
its archived pre-format source and the exact formatting delta are retained separately.

Gallery integration keeps all nine original listener implementations while checking actual
input, named/default/local owner isolation, Promise ID updates/restart, six positions, and
Sidebar selection/open/focus. Its original oracle mistakes and baseline failures remain in raw
history. This owner repair is separate from the subsequent direct callback substitutions.
The initial aggregate-dismissal tests could not identify which toast was closed;
final integration uses the toast's stable request identifier, exact command count, removal
Timer event, and independent surviving-owner/probe assertions.

This is CPU layout/scene and input evidence through existing internal owners. It supplies no
native surface, GPU pixels, performance or packaged authoring result. Remaining facade
consumers/defaults/diagnostics, U15b/U15c, U24a and U26-U29 remain open.

The corrected-owner/original-listener integration runs all seven current tests: seven pass.
The stable-toast dismissal assertion that failed before the viewport repair also passes without
relaxation or added waiting frames. Original listener and policy files remain unchanged during
this control. Initial compile/oracle failures, both owner REDs, their exact sources and the
corrected integration are retained as separate runs.

All-target strict Clippy passes for both UI-kit and gallery. Formatting, layering, topology,
ADR, workstream, skill and whitespace checks are retained with raw argv/streams. The 23
original-listener integration input identities are reverified from the existing pre-run scope
manifests; the combined receipt explicitly records its post-run assembly time. The owner
RED/GREEN input manifests differ only in the production focus-scope layout.

Complete original/final source, split patches, independent reviews, failed compiler/oracle
iterations, original owner RED, corrected owner/library/integration runs and acceptance receipts
are in `evidence/u15a-toast-viewport-2026-10-31/raw-validation.zip`. Its adjacent README records
the immutable archive digest and entry count. The gallery test additions used for integration
are archived inputs; their later listener commit owns their repository registration.
