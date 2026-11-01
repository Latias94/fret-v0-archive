# U28 Parley cluster-count correctness evidence

Date: 2026-11-02. Producer base: `d8c3b937a49f3b14a5ac144b3b83d9f6380eaab2`.
The containing commit supplies the final candidate. See the
[progress note](../../U28_PROGRESS_2026-11-02_PARLEY_CLUSTER_COUNT.md) and
[correctness contract](../../U28_PARLEY_CLUSTER_CORRECTNESS_CONTRACT_2026-11-02.md).
U26 through U29 remain open.

## Archive identity

Archive: `raw-validation.zip` — 645 entries, 2,423,683 bytes.
SHA-256: `16031ca8358e886d4d773fd750cd0cb3d2e118149bae0eb49f24a1d854c5a552`.
The archive manifest records each payload's relative path, size and SHA-256; ZIP integrity and
all entry hashes are checked after packaging. The first packaging attempt rejects upstream
pre-1980 timestamps; its observation and original packer remain in the archive, and its partial
ZIP is retained in the external post-package directory. The successful packer clamps only ZIP
timestamp metadata and verifies payload bytes. Raw directory:
`/tmp/fret-u28-parley-cluster-correctness-20261102` (sealed after packaging).

## Read first

- `contract-v1.md`, `contract-freeze.json`: prospective correctness boundary before the repair.
- `capacity-control/`: unchanged earlier capacity contract, original 02/04 prepare failures,
  actual case/backtrace and unsuccessful 05 debugger attempt. The reserve hint was never added.
- `validation/01-original-wide-count-instrumented/`: isolated logging-only original Parley
  reproduction observes 512 before the original u8 conversion/assertion; not a production patch.
- `validation/03-original-public-shaper-boundaries/`: actual public 255-count RED, one versus 255.
- `validation-ledger.json`: every terminal child command, with original unsuccessful results kept.
- `candidate-source-identity.json` / `candidate-source-v2-identity.json`: runtime source plus the
  explicit metadata-only workspace/formatter amendment, without overwriting the first tuple.
- `final-source-inventory.json`: final source/documentation bytes, including the zero-context
  patch artifact and provenance amendment. Its previous snapshot remains separate. The isolated
  `patch-application-check.json` applies that patch and matches all three resulting files with
  the candidate exactly; no runtime source changes or whitespace-gate exception are introduced.
- `workspace-boundary-amendment.json`, `upstream-format-style-amendment.json`: retained full-check
  failures and their prospective metadata corrections. `22` and `29` are unsuccessful; `32` passes
  the full-workspace format check. No formatter exclusion or unrelated source rewrite is used.
- `validation/10-private-cluster-stride/`: compiled actual original/repaired private types are
  24/28 bytes, alignment four. The helper exists only in clearly marked isolated copies.
- `validation/11-external-source-consumer/`, `12-external-resolved-dependency/`, `30` and `31`:
  external consumer observes all 512 glyphs and one direct repaired dependency, including after
  the workspace amendment. The count is verified from actual output; the temporary consumer does
  not add a count assertion. In-repo public boundary tests assert all five counts.
- Bounded `*-review-20261102.md` reports and their read hashes. The final evidence audit identifies
  one P2 wording issue; `fret-u28-parley-final-doc-followup-20261102.md` closes it and verifies
  all 68 final source/document entries. No runtime retest or outcome change is implied.

## Completed controls

| Scope | Actual result |
| --- | --- |
| Original public boundary | FAIL at 255: actual 1, expected 255; retained |
| Repaired public boundaries | 254/255/256/257/512 complete glyph counts |
| Complete text suite | 87 PASS; prefix/run/order/spacing and existing Unicode/paint/metrics controls |
| Original seven-case renderer prepare | 21 combinations PASS on M4/Metal; no input shortened |
| Full renderer default/reference | 391 / 393 PASS, two ignored each |
| Probe default/combined | 52 / 53 PASS; ignored hardware/manual cases are separate |
| Required hardware current/direct | 16 / 16 PASS, including exact-scale full-pixel/resource/lifecycle fixture |
| Release focused | Three count/order/prepare controls PASS with debug assertions disabled |
| Strict lint | Default and reference/heap/storage selections PASS |
| Full format | PASS after retained metadata/style failures |
| Repository policies | Layering, topology, own-base surface, ADR graph/numbers, workstream PASS |

Rust 1.92, locked/offline after deliberate lock creation, one build job, no incremental and
the shared target were used. The lock changes only Parley; no other final package versions or
dependency edges change. The old intermediate Windows edge and exact correction are retained.

## Limits and follow-up

The two-file dependency patch repairs count width and inline dispatch; Fret production shaping,
wrapping and materialization are unchanged. Fixed-font continuation/style-consistency controls
are not independent shaping/caller-style implementations. Prepare/geometry evidence is separate
from the ordinary workbench full-image controls; no long-cluster full-image proof is claimed.
Existing source/run/style limits remain.

The local exact version and direct path reach source consumers. They do not establish registry
delivery, package/release closure or packaged cold-author passage. The upstream package's full
unit suite was not run: its published sources reference workspace-only test support. No upstream
publication or remote change was performed. The wider private representation costs four bytes
per cluster on this target; no allocation, peak, latency or full-memory improvement is claimed.

The old six GPU profiles stay immutable and cannot isolate a later reserve hint across the
dependency change. Require a prospectively amended same-dependency comparison before resuming.
Latest passive native admission is locked; no native child/session intervention was attempted.
Complete native/release-cost, owner/copy/live-memory, U24a and U29 gates remain open.
