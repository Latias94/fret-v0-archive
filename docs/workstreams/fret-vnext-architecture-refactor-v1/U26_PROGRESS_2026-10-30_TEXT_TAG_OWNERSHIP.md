# U26 owned font tags at the portable value boundary — 2026-10-30

Status: Portable value ownership and affected text paths verified; environment phase cutover remains open.

## Problem and ownership decision

The [scoped environment foundation](U26_PROGRESS_2026-10-30_SCOPED_ENVIRONMENT.md) at `dbbf0b5891`
correctly copied static feature/axis labels inside an immutable Theme wrapper. However, the same
raw `SmolStr` fields existed in ordinary `TextStyle`, `TextStyleRefinement` and `TextShapingStyle`
through `TextFontFeatureSetting` and `TextFontAxisSetting`. A static pointer supplied outside a
Theme did not pass through that normalizer. The existing element audit named those style fields
without independently proving their nested string ownership. This source finding is not a
dynamic-module unload experiment; the conservative legacy environment/Extension gates remain.

The final owner is the portable font-label value, before any UI product or backend receives it.
`fret_core::TextFontTag` privately owns `SmolStr` storage and copies accepted strings through the
pinned character collector into inline/heap data. Public construction, string conversions and
deserialization use that same boundary. Clone and read-only string access cannot introduce a
new static address. Short tags keep inline storage; long whitespace also owns heap storage rather
than entering SmolStr's static whitespace optimization.

Both feature and axis setting fields now use this type. This is a source-breaking field-type
change for consumers assigning raw `SmolStr`; explicit string construction/conversion remains
ordinary value authoring. JSON continues to encode the same string `tag` field. Empty, unknown,
long and Unicode labels keep their existing best-effort interpretation by shaping backends;
this slice adds no validation policy or font resource authority.
Derived Debug output now includes the `TextFontTag("…")` wrapper; no checked cache path consumes
that diagnostic representation.

Theme snapshots return to `Arc<Theme>`. The intermediate Theme-specific copying wrapper is
deleted; `theme/retention.rs` retains exhaustive classification of Theme, style, strut and owned
family-name fields. There is one label-ownership rule, shared by raw styles and Theme tokens,
with no compatibility facade, new provider path or ordinary public control-plane noun.

The local GPUI reference at `7f9a39a9c08373dcc62599906f8dc335d358d7c4` also keeps feature labels in
owned `String` values (`crates/gpui/src/text_system/font_features.rs`, inside
`Arc<Vec<(String, u32)>>`). This supports the ownership direction; it does not establish Fret's
code-lifetime proof or any performance comparison. Fret keeps the short-label inline storage
through its sealed value type rather than exposing the upstream storage variant.

## Verification

Source base: `dbbf0b5891`, with this value/consumer change applied, on the pinned Rust 1.92 and
unchanged lockfile. Serial nextest passes 266 tests across core, renderer text and the
focused UI suites (134/85/47). These include seven new ownership/wire-format regressions,
inherited feature/axis measurement, UI text fingerprints and the unchanged default-layout gap.
An additional eight wgpu-text/editor tests pass, including known-font feature output,
variable-axis raster output, typography/measure cache keys and editor preedit style assertions.
These execute CPU text/raster paths, not an actual GPU frame.

The first downstream all-target check found two editor tests comparing the new value directly
with `&str`; they now compare `tag.as_str()`, preserving the assertions. The wgpu counterpart and
two additional syntax-feature assertions use the same explicit text access. Thirteen targeted
UI/editor tests pass with diagnostics and syntax enabled, including the conditional rich-text
assertion. Strict all-target Clippy passes for core, UI, renderer text, wgpu, editor and the native
probe with those features enabled. The downstream all-target check passes for wgpu, shadcn, editor
and the native probe. Formatting, whitespace and the 105-role layering check pass.

Independent read-only review accepted the private constructor/Clone/Serde ownership invariant,
unchanged text-byte/hash and renderer interpretation, and removal of the Theme-only copy path.
It did not execute compiler checks; the downstream test migrations above demonstrate why those
checks remain separate evidence. External consumers and arbitrary third-party Serde formats are
not validated by that review or the JSON regressions.

No actual-GPU, font-atlas/device lifetime, complete-product proof, cache locality or release timing
claim follows from this value-ownership change. No dependency version is upgraded.

The executed commands were:

```text
cargo nextest run -p fret-core -p fret-ui -p fret-render-text --lib -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 \
  -E 'package(fret-core) | (package(fret-ui) & (test(environment::tests::) | test(theme::tests::) | test(text::props::tests::) | test(text_style_inheritance) | test(default_layout_globals_block_local_shell))) | package(fret-render-text)' --no-fail-fast
# 266 passed, 1,549 skipped.

cargo nextest run -p fret-render-wgpu -p fret-code-editor --lib -j 1 \
  -E '(package(fret-render-wgpu) & (test(text::tests::text_blob_key_includes_typography_fields) | test(text::tests::text_measure_key_includes_base_style_shaping_fields) | test(text::tests::variable_font_axis_overrides_participate_in_face_key_and_raster_output) | test(text::tests::open_type_feature_overrides_can_change_shaped_glyph_output_for_known_font_fixture) | test(text::tests::span_fingerprints_split_shaping_and_paint) | test(text::tests::sanitize_spans_treats_feature_overrides_as_non_noop))) | (package(fret-code-editor) & test(preedit_paint))' \
  --status-level fail --final-status-level fail --no-fail-fast
# 8 passed, 365 skipped.

cargo nextest run -p fret-ui -p fret-code-editor --lib \
  --features fret-ui/diagnostics,fret-code-editor/syntax -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 \
  -E '(package(fret-ui) & (test(environment::tests::) | test(default_layout_globals_block_local_shell))) | (package(fret-code-editor) & (test(materialize_row_rich_text_applies_code_shaping_to_all_spans) | test(preedit_paint)))' \
  --status-level fail --final-status-level fail --no-fail-fast
# 13 passed, 1,719 skipped.

cargo clippy -p fret-core -p fret-ui -p fret-render-text -p fret-render-wgpu \
  -p fret-code-editor -p fret-vnext-render-probe --all-targets \
  --features fret-ui/diagnostics,fret-code-editor/syntax -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 -- -D warnings
cargo check -p fret-render-wgpu -p fret-ui-shadcn -p fret-code-editor \
  -p fret-vnext-render-probe --all-targets -j 1
cargo fmt --check -p fret-core -p fret-ui -p fret-render-wgpu -p fret-code-editor
python3.13 tools/check_layering.py
git diff --check
```

The UI-only test opt-level override bounds compilation cost; the separate wgpu/editor run uses
its ordinary test profile. These are behavior checks in different feature/profile tuples, never
performance pairs. The counts above describe executed cases and are not a full-workspace test
claim.

## Next boundary

Complete the existing Resource dependency-graph and publication handoff for kernel Theme/font
captures. Every published phase and applicable cache must consume the same effective environment,
including absence and equal-value provider replacement, before the default legacy observation
indexes can disappear. Repeat structural scaling after that coherent migration; eliminating a
pointer-bearing DTO alone does not remove the present full-root publication work.
