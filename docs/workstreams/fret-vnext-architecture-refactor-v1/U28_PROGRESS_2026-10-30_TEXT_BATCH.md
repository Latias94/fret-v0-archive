# U28 adjacent text batching — 2026-10-30

Status: The recorded regression, owner tests and targeted suites passed with the implementation;
old production and the marker-guard mutant produced the intended runtime failures. This is a
bounded maintainer receipt. Formatting, strict renderer Clippy, workstream, ADR, topology,
layering and whitespace checks pass. No net performance result or complete U28 admission is claimed.

The [immutable validation bundle](evidence/u28-text-batch-2026-10-30/README.md) retains raw logs,
exact sources, historical patches, reviews, mutation/restore records and the post-run source tuple.
`start.json` records base `6d65689a575eed938e040256fa4413297027ce94` and a pre-existing,
unrelated `apps/fret-vnext-render-probe/src/workload/cpu_tests.rs` change. The commands ran in
the main repository with `cargo +1.92`, one build job, and locked/offline dependency resolution
for the test and Clippy runs. Their elapsed values are execution records, not release timing.

**Implemented boundary.** Adjacent text draws merge only when raw uniform index, draw kind,
atlas page and effective `clip_scissor` match, instances are contiguous, and no ordered effect
marker is present at the current draw insertion boundary. Coverage scissors are unioned inside
the unchanged effective clip; paints remain indexed per glyph. The operation extends the last
text draw, preserves instance/source order and does not cross a real Quad or another draw.
It neither sorts text nor broadens resource preparation or upload admission.

`draw.paint_range` covers the group's actual fill or cached palette-white index and, for outline
pipelines, the decoded outline paint. Merging unions these conservative half-open ranges.
Render-plan stream ranges and draw hashing use the range; hashing also includes `clip_scissor`.
The text dump now uses schema 3 and draw `paint_range`; glyph probes use each instance's
`paint_index`. The dump still exposes the coverage scissor, without a separate raw clip field.
Existing text streams remain on their full-upload path. A range is conservative coverage,
not an exact reference count or exclusive resource-byte measurement.

**Actual red and GPU green.** `red-batch.json/log` records exit 100 on old production with the
new integration test: the first case reported reference 100 and candidate 100 text draws, then
failed the expected candidate count of 1. This was a runtime structural-oracle failure, not a
build failure or a claimed pixel mismatch; the remaining cases were not reached in that run.

`green-batch.json/log` records one Rust test passing all eight internal GPU cases on **Apple M4,
Metal**. Each renders 100 labels into a 224×224 target. The test disables system fonts before
renderer creation, loads the existing bundled profile and selects Inter. Its reference inserts
an identity transform scope per label to force distinct uniform snapshots while keeping the
same transform values. Each case checks nonempty output, transparency outside the clip and
byte-for-byte RGBA8 equality, as well as actual text draw counts:

| Case | Spacing | Reference text draws | Batched text draws |
| --- | ---: | ---: | ---: |
| Plain labels, varied solid fill | 20 | 100 | 1 |
| Plain labels, varied fill and outline | 20 | 100 | 1 |
| Quad between the two label groups | 20 | 100 | 2 |
| Backdrop-source push between the groups | 20 | 100 | 2 |
| Changed rectangular clip between the groups | 20 | 95 | 2 |
| Attributed palette labels | 20 | 100 | 1 |
| Attributed palette labels with outline | 20 | 100 | 1 |
| Overlapping varied-color, alpha-0.8 labels | 0 | 100 | 1 |

These are eight cases inside one test, not eight independently registered tests. The clip
reference's 95 visible draws are the recorded result. The new test requires an adapter with
`expect`; missing GPU cannot become a passing early return. The counts establish structural
batching for these fixtures, not CPU/GPU time, input latency or an application-workload speedup.

**Owner and mutation evidence.** `owner-tests.json/log` records both new owner tests passing:

- `text_batches_cover_varied_fills_cached_white_and_outline_without_reordering_glyphs`
  actually encodes four labels/five glyphs, requires one merged versus four independent-uniform
  draws, and compares glyph-instance and paint streams byte-for-byte. It establishes that the
  reused white predates the second fill and that the palette outline is later. Both reference
  draws and the merged draw are checked for actual fill/outline containment in valid paint
  ranges, followed by compiled-segment range checks. Testing the reference palette draw prevents
  a broad merged range from hiding a missing cached-white reference.
- `path_clip_markers_separate_text_with_identical_uniform_page_and_effective_clip` uses a
  full-bounds triangle and A → push → B → pop → C. It requires three draws despite identical
  raw uniform/clip/kind/page, push/pop markers at draw indices 1/2, and a real encoded path mask.
  Its compiled plan must place content in Output → intermediate → Output, with the intermediate
  composited through the matching mask. These are encoding/plan assertions, not another pixel
  readback test; both owner tests require real adapter creation.

The temporary mutation removed only `!at_effect_boundary` from merge admission. The mutant
compiled, with an expected unused-variable warning, and `red-marker-mutation.json/log` records
exit 100 at the intended **one draw versus three** assertion. It was not a warning-only or compile
failure. `marker-guard-restored.json` records exact restoration; the saved before file and the
current restored state file hash to
`9750ea47eaf91296a68b784920efc515d96c89026ecbd0a943bb2afc5a42669e`.
The mutant hash is `b3e78d4b2ae54359348108bc3e80da4d846de5e234db845980987937df3602c5`.

**Other executed checks, including the initial failure.**

| Receipt | Recorded result | Interpretation |
| --- | --- | --- |
| `format.json/log` | Exit 0 | Recorded package formatting operation |
| `renderer-lib.json/log` | 261 passed, 0 skipped; exit 0 | Full renderer library suite after marker restoration; includes the two owner tests |
| `conformance.json/log` | 21 passed, 0 skipped across seven binaries; exit 0 | Targeted runner results, with the legacy early-return qualification below |
| `clippy.json/log` | Exit 101 | `clone_on_copy`: `scene.push(op.clone())` on Copy `SceneOp` in the new owner fixture |
| `clippy-final.json/log` | Exit 0 | After replacing that call with `scene.push(op)`, package Clippy with all targets and `-D warnings` passed |

The conformance binaries are text batch, text paint, text outline, path clip, composite group,
image mask and backdrop blur. Older tests retain adapter-error early returns. Nextest's
“21 passed, 0 skipped” therefore does not independently certify that all 21 executed GPU pixel
assertions. The new batching test has the stronger adapter requirement and explicit adapter/case
output. This work did not harden or reclassify the older tests.

The successful runtime suites preceded the Copy-only fixture cleanup. The directory has a final
Clippy receipt, but no separately labeled post-cleanup runtime rerun. The archived owner patch
still contains `op.clone()` and is a historical preparation artifact, not final source bytes.
The final source snapshot and tuple retain the actual lint fix separately from that historical patch.

**Review disposition and limits.** The preserved design review identified the dump-version
migration and the need for a real range oracle; implementation review recorded schema 3 and
requested metadata and both-side marker coverage. The owner follow-up confirmed the corresponding
test design. Those reviews predate execution and are retained unchanged; later receipts supply
the recorded red/green results rather than retroactively changing the reviews.

The new matrix does not cover every atlas kind/page, every subpixel/quality mode, batched shadow
or decoration ordering, nested effect combinations, all transforms, or other adapters/backends.
A missing-white/outline metadata bug could survive full-table GPU upload; the owner oracle,
not pixel equality alone, addresses that issue. No new dedicated schema-3 serialization/glyph-probe
oracle is recorded; source migration and the existing dump scratch test are not that proof.
The existing dump omits the separate raw clip field. No upload reduction, allocation/live-set
closure, release timing, display latency, broad platform acceptance or U26/U27/U28/U29 gate
closure follows from these receipts. Source, lockfile, toolchain and command identities are
archived; no invocation-time executable hash was captured, so this is not an admitted release tuple.
