# U18a: UI-owned complete native frame manifest

Status: Bounded implementation with reviewed correctness, exact-source allocation evidence and
affected-owner gates. U26/U27/U28/U18a/U24a/U29 remain open.

Date: 2026-10-31 (Asia/Shanghai).
Source baseline: `16c84749b9d13f8b2bdc039ea6110915c8a706cc`.

## Ownership and complete ordered content

The native lifecycle previously constructed a temporary `Scene` and selected `FlatCompat`
unconditionally after calling the lifecycle UI paint owner. The new host regression compiles
against that production input and fails at runtime: `drive_window` returns successfully but zero
manifests arrive at the backend.
The original failure is retained; it is not a failed adapter or an inferred source-only gap.

`LifecycleWindowUiStore::paint_window` now owns the temporary recording and returns the complete
`SceneChunkManifest`. Its initial directory is one closed chunk containing the existing complete
Window paint traversal: base chrome, interleaved children and overlay/backdrop roots retain their
original order. The host borrows this manifest with `debug_scene: None`. It neither selects a
fallback policy nor publishes a second authority-bearing paint API. The separate older
`WindowUiRuntime` method and low-level FlatCompat renderer fixtures retain their existing scope;
final browser/legacy deletion belongs to U18b.

`From<SceneRecording> for SceneChunk` consumes the operation and text-index vectors into immutable
Arc slices, avoiding the borrowed constructor's extra intermediate vector clones. It still
recomputes the operation fingerprint and complete resource/scope closure. In particular,
`Scene::swap_storage` can receive an external fingerprint, so consuming conversion does not
promote that cached value to authority. Ordered duplicate Text IDs are preserved separately
from the closure's deduplicated resource list.

Window head authentication before layout/paint and after each phase, captured metrics/scale,
binding/frame coordinates, presentation tickets, renderer rebind classification and release
acknowledgement retain their existing owners and checks. One complete chunk is not fragment
locality, a versioned producer-lifetime protocol, or actual native presentation acceptance.

## Cost and receipt boundary

Scene assembly runs after UI paint and has a separate measured owner operation. Its counters
report complete directory entries, operations, ordered Text references and the new immutable
operation/index slices' payload bytes. Closure and directory storage, allocator headers,
physical copies and externally retained resources are excluded from that payload count.
Process-wide DHAT requests and tracked live blocks remain separate evidence. Native render-phase
CPU elapsed time includes layout, paint, assembly and backend work; paint elapsed alone excludes
the new assembly operation. Warm renderer frames still pay compact replay and preflight.

The actual-GPU probe advances to receipt schema 4 and workload version 3. Separate
`chunk_manifest_entries`/`chunk_manifest_ops` observations leave `flat_scene_ops` empty for
manifest frames; success additionally requires the manifest observation on every frame. The
injected structural and warmed-local receipts also advance to workload version 3. Historical
version 2 FlatCompat observations are not rewritten or silently paired with this cost boundary.

## Executed validation and original oracle failures

The three focused conversion/host regressions pass. The complete core/UI/native-host default
all-targets suite passes **1,981 tests**, with one existing manual test skipped. Both deep-tree
small-stack tests execute and pass. This includes current-head/environment/pending-presentation,
rebind, ambiguous close/release and shutdown obligations; it is not a full workspace run.

Eight required-hardware offscreen input tests pass on Apple M4 / Metal with system fonts disabled.
The three additional tests cover nonempty FilterContent blur, Backdrop blur/ColorAdjust,
complementary uploaded image masks and warmed same-ID viewport alpha/orientation changes.
Each uses `debug_scene: None`, actual GPU command submission/readback/poll/map/validation,
independent visible pixel expectations and manually authored absolute-coordinate Flat references.
They do not return early when an adapter or device is unavailable. The five earlier input gates
are included in this eight-test run.

Original runtime failures are retained. The first image-mask marker sample expected pure yellow
at `(46,42)` but observed `[250,250,59,255]`; the complete Flat differential had already passed.
The marker's right/bottom corner has 1.5px clearance and two-axis SDF derivatives, yielding
coverage `0.95703125`. Yellow over blue explains the readback after quantization and sRGB output.
The marker is widened from 16px to 24px and its lower-right witness moves to `(50,42)`, safely
inside the marker and beyond the mask transition. Exact colors and left/right order remain
required; no tolerance is widened.

The first FilterContent case also wrongly required zero green despite a colored underlay and
partially transparent antialiased/filtered edges. An intermediate run fixes the marker but still
fails the Backdrop gray-edge premise. The final effect fixture uses a neutral black underlay,
with a matching independently positioned Flat literal. Gray tolerance stays unchanged; required
red/blue channel floors/ceilings still reject an identity/no-op blur, and colored foreground,
outside bounds, following text and cache-warm witnesses remain. No production renderer or shader
changes are made. The independent pixel review withdraws its initial missed assumptions and
analytically verifies the corrected sample/fixture. Original sources and failing outputs remain;
the initial full review file was amended in place and no exact original copy is claimed.

The independent fourteen-file owner/host review identifies no must-fix. All 51 recorded review
source hashes match the current source. The remaining affected gates pass:

- Probe default: 15 passed, four existing manual skips. Facade plus heap probe: 144 passed,
  five existing manual skips.
- Diagnostics UI: 1,760 passed, three skips (one manual plus the two deep-tree tests already
  executed successfully in the default suite).
- Complete renderer unit suite: 270 passed, zero skipped, with ordinary system-font policy.
  The separate eight-test fixed-font owner gate supplies the required-hardware evidence.
- Actual-adapter Text reference/native-service retirement: two passed on M4/Metal. The native
  service test now inspects all manifest Text operations and reaches zero blobs before release
  acknowledgement. These two tests do not submit/present GPU work or own an OS surface.
- Strict all-target Clippy for core/UI/host, diagnostics UI and facade/heap-probe/renderer;
  final formatting, layering105, topology106, ADR, workstream5 and skills19 pass.

The first final layering invocation selected an older local Python without `tomllib` and failed
before checking the repository. The explicit Python 3.13 invocation passes; both records remain.
No full workspace suite or release performance campaign is claimed.

## Development allocation observations

One final prebuilt heap-probe executable has SHA-256
`9b93a97dad6a0206c1597b9dda49e532f985338ddac89ed829e65eb546567aae`.
All **1,143 explicitly selected source/WGSL/font/config/lock files** and the executable hash
match before and after both direct runs. This bounds the local custody evidence; it is not an
exhaustive external-build attestation or release tuple. Compiler artifact, raw commands/env,
profiles and full before/after per-file hashes are retained.

The isolated warmed 1,000-row update requests **19,031,102 bytes / 4,857 allocation events**.
It still performs six measurements, writes a complete 4,008-record directory, reuses the physical
owner and replaces two dirty kernels. Scene assembly records one entry, **3,003 operations**,
**2,002 ordered Text references** and **1,853,852 op/index slice payload bytes**. Twelve
allocation points attributable to chunk conversion/closure/manifest construction request
**1,855,592 bytes** and are all freed before that profile ends. Payload counts intentionally
exclude the remaining 1,740 bytes of headers/closure/directory and do not mean zero-copy.

The same exact executable completes all seven actions at each existing scale once, including
all-dirty updates, unchanged/pointer frames, Window close and explicit final exit:

| Requested rows | Local requested bytes | Local allocation events | Scene ops | Ordered Text refs | Op/index slice payload bytes |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 2,179,830 | 1,197 | 303 | 202 | 187,052 |
| 1,000 | 19,031,102 | 4,857 | 3,003 | 2,002 | 1,853,852 |
| 10,000 | 173,745,502 | 40,920 | 30,003 | 20,002 | 18,521,852 |

The complete three-cycle profile requests **5,336,541,041 bytes / 4,369,362 events** and has a
tracked global byte peak of **611,005,671**, with **41,821 bytes / 124 blocks** still tracked at
profile end. Independent allocation review checks **1,356 evidence assertions** and explains
every tracked end block: **32,088 bytes / three retained frame-evidence Vecs**, plus **9,733
bytes / 121 default-theme cache blocks**. The new observation structure adds **21 × 64 = 1,344
bytes** to those scalar Vecs, without adding retained blocks. All assembly points are freed at
profile end; this explains the measured sample rather than proving general leak freedom. Startup
publication precedes the first driven-frame sample; the complete-cycle profiler additionally
includes construction and cleanup. The isolated-local profiler starts after prior state exists,
so its tracked live/peak values are not the complete active live set. No physical-copy, RSS,
native/GPU memory, timing or net-cost claim follows from these DHAT observations.

Historical workload-2 local context was 17,175,510 bytes / 4,845 events at 1,000 rows. Its numeric
increase equals the twelve new chunk allocation points, but it has a different input/workload
version and source. It remains historical context, not an admitted same-source paired native or
release comparator. The new full-Window conversion is an explicit cost of this correctness
cutover, including on unchanged presentation; U27/U28 locality and cost obligations stay open.

Read-only console preflight at `2026-10-31T05:02:03.646196+00:00` reports screen locked. This unit
has not attempted an OS surface under that observation, and the observation does not establish
the cause of historical failures. Offscreen GPU results and injected lifecycle hooks cannot close
native acquisition/present/completion, two-Window/scale/atlas/device resource lifetime, full
allocation/copy/live-set, fixed release tuple/five pairs or U29 gates.
