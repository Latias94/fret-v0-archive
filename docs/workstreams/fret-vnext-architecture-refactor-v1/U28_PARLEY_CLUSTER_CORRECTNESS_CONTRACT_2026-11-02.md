# U28 packed Parley cluster correctness contract

Date: 2026-11-02. Base: `d8c3b937a49f3b14a5ac144b3b83d9f6380eaab2`.
Status: prospective bounded correctness repair. U26 through U29 remain open.

The original [capacity control](U28_TEXT_CLUSTER_CAPACITY_CONTRACT_2026-11-02.md) fails before
materialization. Parley 0.7.0 narrows a real 512-glyph cluster to zero; a separate real Inter
shaping regression observes one glyph instead of 255 at the inline-sentinel boundary. Do not
truncate or normalize input, split graphemes, suppress assertions, catch a panic as an empty
layout, or substitute a smaller corpus. Preserve complete glyphs, offsets, advances, styles,
source ranges, bidi/ligature ordering and Fret's existing wrapping/caret/metrics semantics.

Use a bounded copy of the published Parley 0.7.0 dependency, retaining its licenses, features and
dependency requirements. Its package source revision is `10fedab4bfd4254a227a1a0f9602b6218e1fe447`
(`parley` subdirectory); registry archive checksum is
`ada5338c3a9794af7342e6f765b6e78740db37378aced034d7bf72c96b94ed94`.
Change only the private glyph count and inline encoding in `layout/data.rs` and
`layout/cluster.rs`: use u32, matching the existing producer count/offset, and an unused flags bit
for inline glyph storage. Update the writer, spacing finalizer and glyph iterator together.
Keep all shaping, source-range, ligature, run and wrapping algorithms intact. Existing text/run
width limits are outside this repair; do not claim arbitrary-length text support.

Select the copy through the existing workspace dependency's direct path, with exact local
prerelease version `0.7.0-fret.1`, and exclude it from workspace membership. This propagates the
repair to external source/path consumers; a root-only Cargo patch would not. The distinct
version prevents a packaged consumer silently resolving unpatched registry 0.7.0. No publication
is authorized. Registry-only U24a/release admission stays open until a reviewed upstream repair
is available through the declared distribution graph. Do not present this source repair as
packaged evidence or a new supported public authoring path.

Keep a provenance manifest and small upstream diff, including manifest version change, without
vendoring unrelated dependencies or modifying the global Cargo registry. Inspect original and
candidate private cluster stride on this target and disclose any growth; a correctness repair
does not establish an allocation or timing benefit. The old six heap profiles stay unchanged.

Before the repair, run the real public shaper regression against the original dependency. With
the pinned full Inter fixture, require complete shaped counts 254, 255, 256, 257 and 512, finite
positions and valid full source coverage. Retain original 255-count failure. Extend the consumer
controls to exercise nonzero preceding glyph/run offsets, ordered glyph contents and spacing on
the last external glyph, alongside inline single-glyph, ligature-component and newline paths.
Use actual output of the pinned font; source-character counts alone are not an output oracle.
Require identical common-prefix glyph identity/positions between adjacent count controls where
the font's mark positioning allows it, and retain existing attributed paint/feature/axis controls.

Afterward run the unchanged seven-case renderer preparation control across None/Word/Grapheme,
debug-assertion-on and release regressions, complete affected text/renderer suites, original
required-hardware pixel/resource fixtures in current/direct modes, probe default/combined
checks, strict Clippy and cargo fmt. Check an external source/path consumer receives exactly one
repaired Parley. Use Rust 1.92, locked/offline Cargo after lock creation, one build job and the
shared target. Preserve every original failed command, including diagnostic limitations.

Review the two-file production patch and exact source/lock changes independently before
integration. Record results and missing release/native/complete-memory gates in the workstream,
ADR 0142 implementation note and alignment index. This does not authorize a general text-stack
migration or resume the capacity experiment without its prospective comparison amendment.

The official [0.12.0 changelog](https://github.com/linebender/parley/blob/v0.12.0/CHANGELOG.md)
changes cluster, caret and metric APIs. Its engine still narrows counts to u8 in
[`shape/shaped_text.rs`](https://github.com/linebender/parley/blob/v0.12.0/parley_engine/src/shape/shaped_text.rs),
with an eight-bit count in
[`shape/data.rs`](https://github.com/linebender/parley/blob/v0.12.0/parley_engine/src/shape/data.rs).
No runtime failure or repair on 0.12.0 is claimed; this source inspection does not justify a
broader migration as a verified fix.

## Build-boundary amendment after the retained format failure

The original implementation passes release and both strict lint selections, but `cargo fmt
--all` asks for metadata on the excluded path dependency and ascends past the nested checkout
to the enclosing main-tree workspace. Retain that failed command. Give the independent vendor
manifest an explicit empty `[workspace]` boundary, keeping its exact version, feature/dependency
requirements and parent exclusion. Recheck full format and the locked external source consumer/
dependency selection. This metadata-only amendment does not change the two-file runtime patch
or substitute a narrower formatting gate. The original frozen contract and amendment receipt
remain distinct raw evidence.

The next full check reaches formatting and exposes the published package's omitted formatter
configuration. Retain that second failure and restore the same upstream revision's three-line
`.rustfmt.toml` (Rust 2024 style), with URL/hash provenance. Preserve all unrelated upstream
source bytes and the full-workspace gate; no formatting exclusion or broad source rewrite is
introduced.
