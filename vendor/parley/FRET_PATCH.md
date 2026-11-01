# Bounded Parley cluster-count correction

This is the published Parley 0.7.0 source with one private correctness repair, selected through
Fret's direct workspace path dependency as `=0.7.0-fret.1`. It is excluded from Fret workspace
membership. Original licenses, dependency requirements and features are retained. See
`FRET_PROVENANCE.json` for the registry archive checksum, source revision, original file hashes
and patch identity. `fret.patch` contains every change to the copied upstream files.
It uses zero context to keep blank diff context from becoming trailing whitespace in a new
tracked artifact; apply it to the pinned original package with `git apply --unidiff-zero`.

The original `u8` glyph count truncates clusters larger than 255 glyphs and collides with the
inline-glyph sentinel at 255. The repair keeps the producer's u32 count and uses a separate bit
in the existing flags for inline storage. The writer, spacing finalizer and glyph iterator
change together. Shaping, bidi, ligature and wrapping algorithms, source-range widths and public
APIs are unchanged. The wider field may increase per-cluster storage; this is a correctness
repair without a performance claim.

Upstream package files are copied verbatim except for `Cargo.toml` (local version and an explicit
standalone workspace boundary),
`src/layout/data.rs` and `src/layout/cluster.rs`. The registry-cache marker and upstream lockfile
are omitted; Fret owns the resolved lock. `Cargo.toml.orig` and `.cargo_vcs_info.json` record the
original package provenance. No global Cargo cache source is modified.

The upstream revision's `.rustfmt.toml`, omitted from its published package, is retained here
with its original Rust 2024 formatting style. This lets the full Fret format check traverse the
dependency without reformatting unrelated upstream source. Its URL and hash are recorded with
the provenance.

Fret's real public shaper and renderer tests own consumer regressions, including the unchanged
mark-heavy failure and 254/255/256/257/512-glyph boundaries. The published upstream unit-test
sources reference upstream workspace-only test support; they are retained and are not claimed
as executed here. Run Fret's affected tests as documented in
`docs/workstreams/fret-vnext-architecture-refactor-v1/U28_PARLEY_CLUSTER_CORRECTNESS_CONTRACT_2026-11-02.md`.

This distinct local version prevents packaged consumers silently selecting unpatched registry
0.7.0. It is not published and does not satisfy registry-only U24a or release admission. Replace
it with a reviewed upstream shipping correction when available, retain the consumer regressions,
and reconsider costs under the new dependency tuple. Root-only `[patch.crates-io]` delivery is
insufficient because downstream source/path consumers do not inherit another root's patches.
