# U28 complete-frame encoding cache lookup order

Status: One private cache-order correction implemented and checked. U28 remains open.

Date: 2026-10-30

Code base: `6675669da17ce2cba34bfbad1540a3554f05941b`; final source bytes, commands, failures and
reviews are retained in [the evidence archive](evidence/u28-cache-order-2026-10-30/README.md).
The dependency lock remains unchanged. This is test-profile correctness evidence, not a release
measurement campaign or a net-performance result.

## Owner change

`Renderer::acquire_scene_encoding_from_chunk_payloads_for_frame` previously assembled a complete
encoding before checking whether the complete-frame encoding cache already held the same key.
A hit therefore discarded the newly assembled result. The private `SceneEncodingState` now offers
`try_begin_cached_frame`: a miss changes no key, cache, scratch or diagnostics; a hit takes the
existing encoding and records exactly one hit through the existing `begin_frame` protocol.

The caller tries that complete cache first. A miss retains the original order: assemble succeeds,
then `begin_frame`, `note_miss`, and eventual `store_after_frame`. Failed assembly leaves the old
cache and complete-frame diagnostics intact. The existing scratch strategy is unchanged.

Key equality alone does not admit arbitrary manifest/context/stream arguments. The only production
caller still derives them together from current renderer state after source admission and resource
and payload preparation. No key field, source selector, visibility boundary, resource preparation,
draw/upload step or fallback policy changes. The change does not permit another acquire before
the previously borrowed encoding is returned.

## Discriminating runtime regression

The test lives beneath the private `render_scene::encoding_cache` owner. It requires a real adapter
and warms a nonempty complete frame using two supported quad entries with nonzero origins. It then
clears only the independent chunk assembler and directly calls the existing acquire method:

1. A key and context rebuilt for a changed viewport return `None`, preserving the original key,
   stream contents, allocation pointers/capacities and complete-frame diagnostics.
2. The original key/context return the original nonempty encoding with one hit and no miss, without
   repopulating chunk payloads between the calls.
3. Returning that encoding through `store_after_frame` preserves its contents and allocations.

With the old production order, step 2 fails at the positive acquire assertion. With the correction,
the same assertions pass. The final suite records an actual Apple M4 / Metal adapter; adapter
absence fails this owner regression. The regression checks stream custody and lookup order, not
pixels or elapsed speed. It does not warm and directly inspect an independent nonempty scratch;
the miss helper's early return establishes that narrower state-preservation property in code.

## Executed checks and retained failures

- The first invocation passed synonymous nextest thread options and exited 2 before execution.
- The initial test placement in sibling `renderer::tests` failed compilation with four E0624
  private-method accesses. Moving it under its existing owner fixed access without widening any
  production method. Both failed records and the original test source remain in the archive.
- The corrected owner test ran red on the old production order (exit 100 at the expected positive
  acquire) and green on the correction (one test passed).
- The final renderer library suite passed all 259 tests serially. Its passing owner output contains
  the observed adapter identity.
- Four existing offscreen conformance binaries reported nine passing tests, covering affine clips,
  composite groups, output transfer and viewport metadata. Those fixtures retain their preexisting
  no-adapter return behavior and use FlatCompat input; their counts are not a new chunk pixel oracle.
- `cargo +1.92 clippy -j1 --locked --offline -p fret-render-wgpu --all-targets -- -D warnings`
  passed. Formatting and repository consistency checks are included in the accompanying receipt.
- The default `python3` could not import `tomllib` for layering; the same gate passed with the
  installed Python 3.13. Both invocations are retained rather than treating the first as a pass.

The independent implementation review found no remaining must-fix after the test relocation. Its
earlier missed visibility issue is explicitly corrected in the follow-up review; historical reports
are preserved. The repair removes one known redundant operation by construction. Actual-host net
cost, compatible text batching, mixed-content input, compact-versus-fragment strategy selection,
and U26/U28/U18/U29 acceptance remain separate work.
