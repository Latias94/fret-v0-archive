# U28 adjacent text-batch evidence

On base `6d65689a575eed938e040256fa4413297027ce94`, with an explicitly recorded unrelated
probe-test patch, old production actually fails the new draw-count oracle at runtime (100 draws
versus the expected 1). The corrected implementation passes one mandatory-adapter test containing
eight GPU readback cases on Apple M4 / Metal. Compatible plain, outlined, palette and overlapping
translucent labels use 1 batch; real Quad, backdrop-source and changed-clip boundaries retain 2.
Reference pixels are nonempty and byte-for-byte equal, with the expected transparent clip exterior.
The clip reference has 95 visible draws; the other reference cases have 100.

`raw-validation.zip` retains the exact command metadata and combined outputs, original failures,
old/final source snapshots, preparatory patches and independent pre-execution reviews.
`manifest.json` hashes every entry and the archive. See [the progress note](../../U28_PROGRESS_2026-10-30_TEXT_BATCH.md)
for the full matrix, owner assertions, reproduction scope and remaining gates.

The two new mandatory-adapter owner tests pass real encoding/compiled-plan assertions: paint
ranges cover actual fill, early cached white and later decoded outline in both reference and
merged draws; same-uniform A/path-push/B/pop/C keeps 3 draws and Output/intermediate/Output
mask/composite ownership. Removing only the marker guard produces the intended runtime failure
(1 draw versus 3, exit 100). Before/mutant/restore sources and hashes are retained; the production
state is restored exactly before the full runtime suites.

The renderer library reports 261 passed; seven selected conformance binaries report 21 passed.
Existing fixtures still permit no-adapter early returns, so their aggregate count is not a new
all-fixtures-rendered certificate. The new batch fixture requires an adapter and records each case.
An initial strict Clippy failure finds `clone_on_copy` in the new owner test. Final source removes
that clone and all-target Clippy passes with `-D warnings`. Runtime suites precede this Copy-only
cleanup; final source and `clippy-final` retain its actual boundary. The old preparation patch is
kept unchanged. Formatting, workstream, ADR, Python 3.13 layering/topology and whitespace checks pass.

Effective clip and tight glyph coverage remain distinct. Merging preserves glyph/paint order,
uses conservative paint ranges, and retains real marker/state boundaries. Dump schema 3 records
draw ranges and actual per-instance glyph paint indices. Text paints/glyphs still use full upload;
no text chunk relocation or new cache-admission path is introduced.

The post-run source tuple is explicit about missing invocation-time executable hashes. These are
test-profile correctness and structural draw results, not release timing, full pipeline/platform
coverage, upload reduction, actual-host net savings or U26/U27/U28/U29 completion.
