# U26 opt-in bundled-font probe environment

Status: Fixed-font configuration and actual-adapter content preparation checked. Native fixed-font
frames and the complete measurement tuple remain unverified.

Date: 2026-10-30

Base: `75586ffa6e`; the [receipt](evidence/u26-fixed-fonts-2026-10-30/README.md) retains exact source,
lock graph, font hashes, command outcomes and known limits. No historical system-font run changes
classification. This introduces a separately named source/environment tuple, not campaign admission.

## Bounded probe change

The internal probe now accepts `--bundled-fonts`. It requires `FRET_TEXT_SYSTEM_FONTS=0` (or an
equivalent existing off spelling) before process startup and verifies the renderer actually has
system-font capability disabled. It resolves the existing default profile through `fret-assets`
and `fret-fonts`, injects all six faces before the host accepts the prepared backend, then checks
the exact expected four-family catalog and configures its generic family lists. The mode is
explicit; an ordinary invocation does not inject or enumerate bundled fonts through this path.

The receipt records bundle locators, existing asset revisions, byte lengths, loaded face count,
available families, effective family configuration and font-stack key. Asset revisions retain
their existing noncryptographic meaning. Cryptographic asset and executable hashes belong to the
external run tuple and are retained separately; a family string is not a source-byte digest.

With both `--bundled-fonts --diagnostics`, the process must also start with
`FRET_TEXT_FONT_TRACE_ALL=1`. An existing renderer diagnostic window begins after font setup and
captures the bounded prepared-run trace and missing-glyph totals through the first successful
render. Missing glyphs, an absent trace, empty resolved families or a family outside the fixed
profile make the receipt fail. The trace is not a complete row directory or per-frame coverage of
the later journey; the first native render occurs before the child panel is created.

Timing-only bundled mode does not activate this trace or take the text diagnostic snapshot. The
diagnostic snapshot, JSON construction and subsequent active bounded trace maintenance remain
observer costs in diagnostics-enabled runs, including time outside the inner render timer. Do not
compare those observations against diagnostics-off timing as if the modes were equivalent.

The manifest/lock change adds only three dependency edges from the internal probe to existing
`fret-assets`, `fret-fonts` and test-only `pollster`. All 1,029 package identities, versions, sources
and checksums remain unchanged. No new font scanner or public configuration API is introduced.

## Observed content preparation

An explicitly enabled test requires a real adapter and fails if none exists. On Apple M4 / Metal,
the six default assets load into four families: Fira Mono, Inter, JetBrains Mono and Roboto Slab.
The actual probe title, local-panel text with all decimal digits, row text, em dash and bullet
resolve to Inter with zero missing glyphs. A real `Renderer::prepare` of U+0378 produces one missing
glyph and the same validator rejects it. This exercises both the allowed content and a failing
glyph outcome; it is not a native Window or rendered-pixel claim.

```text
FRET_TEXT_SYSTEM_FONTS=0 FRET_TEXT_FONT_TRACE_ALL=1 CARGO_BUILD_JOBS=1 \
  cargo +1.92 nextest run -j1 --locked --offline -p fret-vnext-render-probe \
  --run-ignored only \
  -E 'test(bundled_fonts_resolve_probe_content_and_reject_missing_glyph_evidence)' \
  --success-output final
```

Default probe tests pass (15); the existing asynchronous bootstrap-first-error regression remains
intact after the internal bootstrap error carrier accepts configuration failures. Strict all-target,
all-feature Clippy passes. A release build without the heap feature succeeds; its existing six
`fret-ui` release-only unused-variable warnings are retained. CLI invocations with the required
environment missing reject before native startup. The final raw command ledger records subsequent
feature/profile checks without treating an ignored test as executed by a default suite.

At `2026-10-30T11:46:45Z`, the native console check observes both `IOConsoleLocked=true` and
`CGSSessionScreenIsLocked=true`. No further locked-state surface attempt is made in this slice.
The earlier failed native receipt remains unchanged. A successful native fixed-font diagnostic
receipt, diagnostics-off timing, owner/copy/live-set costs, all workload rows, five alternating
pairs and U24a packaged authors remain required; this preparation does not complete U26/U29.
