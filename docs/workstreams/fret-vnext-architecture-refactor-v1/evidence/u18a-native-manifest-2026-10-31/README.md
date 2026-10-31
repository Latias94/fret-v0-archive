# Complete UI-owned native manifest validation receipt

Date: 2026-10-31. Source baseline: `16c84749b9d13f8b2bdc039ea6110915c8a706cc`.
See the [implementation, exact costs and remaining gates](../../U18A_PROGRESS_2026-10-31_NATIVE_MANIFEST.md).
This accepts one bounded native input cutover and required offscreen pixel matrix.
U26/U27/U28/U18a/U24a/U29 remain open.

The [raw archive](raw-validation.zip) has **175 entries / 9,003,850 uncompressed bytes**;
archive size **1,620,241 bytes**, SHA-256
`c3de55020697b0530d380d9ff42658d05270e5d2e7b7cfbefa825cf83800b186`.
Every decompressed entry was checked against its manifest length/hash and original bytes;
[integrity metadata](archive-integrity.json) records that check. This packaging paragraph is
added after archive construction; the archived README snapshot precedes it. No Rust source or
measured input changes after archive construction.

The lifecycle UI paint owner returns one complete ordered Window manifest. Native submits it
with no diagnostic scene and no host-selected flat policy. A single complete chunk preserves
base chrome, child text, backdrop and overlay order, while consumption still allocates immutable
slices and builds complete fingerprints/resource closure. Presentation/head/metrics/rebind/close
owners are retained. Final FlatCompat API/browser deletion belongs to U18b.

Executed results:

- Focused consuming-conversion/native input/complete paint order: three passed.
- Core/UI/host default all-targets: 1,981 passed, one existing manual skip; both deep-tree
  small-stack tests execute and pass.
- Diagnostics UI: 1,760 passed, three skips (manual plus the two already executed deep tests).
- Probe default: 15 passed, four existing manual skips. Facade/heap probe: 144 passed,
  five existing manual skips.
- Complete renderer unit suite: 270 passed, zero skipped, ordinary font policy.
- Eight required-hardware offscreen input tests: Apple M4 / Metal, system fonts disabled,
  actual submission/readback/poll/map/validation. Nonempty effects, complementary image masks,
  warm same-ID viewport alpha/orientation, original mixed input and negative preflight all pass.
- Two required-adapter renderer/native-service Text owners pass, including zero live blobs
  before renderer release acknowledgement. These two tests do not submit/present GPU work.
- Strict all-target Clippy in all affected modes, format, layering105, topology106, ADR,
  workstream5 and skills19 pass. Full workspace and release timing are not rerun or claimed.

Original failures remain. Old production successfully drives a frame but submits zero manifests.
The exact two red-test files are recovered from recorded edits only after their bytes match the
independently captured hashes; unchanged old production bytes match Git. New image-mask and
effect fixtures initially had invalid analytic pixel assumptions despite full Flat equality.
Original sources and failures, the intermediate gray-edge failure and independent corrected
review remain. No shader/renderer production fix or wider pixel tolerance is used. The initial
pixel-review file was amended; no exact original full report is claimed. An older-Python
`tomllib` import failure and explicit Python 3.13 passing retry also remain.

Receipt schema 4/workload 3 separates manifest op/entry observations and UI scene assembly from
paint. Exact prebuilt heap-probe SHA-256:
`9b93a97dad6a0206c1597b9dda49e532f985338ddac89ed829e65eb546567aae`.
All 1,143 selected local source/WGSL/font/config/lock inputs and executable hashes match before
and after isolated-local and three-scale runs. This is scoped custody, not an exhaustive external
build or release-tuple attestation.

At 1,000 rows, the local interval requests 19,031,102 bytes / 4,857 events, including twelve new
chunk-conversion/closure/directory points requesting 1,855,592 bytes, all freed before that local
profile ends. Assembly includes 3,003 ops / 2,002 ordered Text references and 1,853,852 slice
payload bytes. The 100/1,000/10,000-row cycles all complete the seven existing actions, close and
final exit. Historical workload-2 FlatCompat costs retain their separate scope. Full-frame costs
and unchanged-present construction are explicit; no net-cost, timing or locality improvement is
claimed by this input cutover.

Independent owner/host and corrected-pixel source reviews are included. Independent allocation
review passes 1,356 evidence checks and explains the 41,821-byte / 124-block tracked end state:
three scalar observation Vecs (32,088 bytes) and the default-theme cache (9,733 bytes). All
assembly blocks are freed. The extra 1,344 retained bytes are exactly 21 new 64-byte assembly
observation records; no general leak-freedom claim follows. Historical context profiles are
copied alongside their original custody records, without relabeling their workload or scope.
The archive excludes
executables, target directories, compiler samples and OS/GPU captures. Original external root:
`/var/folders/tg/q14b6w8d35d06hr_g4n7t8vw0000gp/T/fret-u18a-native-manifest-20261031-vr23nbe3`.

Read-only console observation reports screen locked; no OS surface is attempted in this unit.
That fact does not identify the cause of historical failures. Required native surface acquisition,
present/completion, two-Window/scale/atlas/device producer lifetime, complete memory/copy/live-set,
fixed release costs/five pairs, packaged cold-author and U29 gates remain open.
