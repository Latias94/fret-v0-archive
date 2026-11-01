# U26 unique Recorded buffer lifetime

Date: 2026-11-02 (Asia/Shanghai). Implementation base:
`c99eb0c1501261670a52b06dd473382043075409`.
Status: default-off accounting, three real Core controls, all three isolated complete-cycle
observations and affected feature-consumer/hardware/host/strict checks pass. Own-base source/doc
gates pass; fourteen inherited policy categories remain failing. Final evidence integration is
pending. Complete U26-U29/live-role/copy/release gates stay open.

## Frozen boundary and source

The [bounded owner experiment](U28_PROGRESS_2026-11-01_SCENE_BUFFER.md) reports referenced capacity,
not unique live payloads. This experiment freezes its contract before implementation and adds one
default-off `scene-storage-diagnostics` Core feature, explicitly forwarded by the internal probe.
Only the private Recorded two-Vec payload receives a move-only guard. The guard is its final field,
so its Drop records destruction after both Vec destructors; neither the outer chunk nor containing
payload adds a custom Drop. Chunk/manifest clones share this one guard and never count another
payload. Default, supplied shared slices and either-stream compact fallback remain uninstrumented.

Four process atomics track cumulative created/destroyed groups and current op/index Vec capacities.
Checked updates latch an arithmetic-invalid flag permanently instead of wrapping, resetting or
saturating an error into valid zero. Registration and final accounting do not allocate, call user
code, log, lock or panic. Registration describes a constructed payload, including pre-Arc-return
custody and later constructor unwind; it is not an allocator-confirmed successful allocation.
The guard owns only two capacities. A hidden snapshot bridge owns no chunk, manifest, Arc or Weak.
The consumer derives live groups and capacity bytes with checked arithmetic and rejects invalid data.

Feature-disabled compilation excludes the guard field, module/statics and accounting operations.
The selected private two-backing representation, per-stream checked capacity guard, dual compact
fallback, supplied Arc identity, Default/empty distinction, content fingerprint, closure and replay
remain unchanged. No new ordinary authoring noun, allocation ID, role graph, pool, custom allocator,
unsafe lifetime retrofit, high-water mark or global reset is introduced.

The original contract is based on 19a2ee. Actual native admission briefly becomes possible and
exposes the [empty-font trace defect](U26_PROGRESS_2026-11-01_NATIVE_DIAGNOSTIC.md). This diagnostic's
own pending edits are preserved off-tree while that independent fix is committed. Before applying
the pending files, a base amendment binds c99eb0; owner/fixture original bytes still match. Both
contracts, original pending artifacts and source versions remain. Frozen v1 has 1,159 named inputs,
ten source/manifest deltas (eight Rust and two Cargo files), with complete changed-file snapshots.
No previous A3/B4 heap, native binary or cost result is relabelled as this feature-enabled tuple.

## Sampling and truthful lifetime meaning

The existing complete exact-mounted CPU fixture keeps its authored data, nine action sequence,
negative projections, same-frame census/content checks, close, consuming final exit and explicit
owner/observer Drop. The injected backend still returns unit PreparedFrame and uses Null services.
It stores only `(frame_id, scalar snapshot)`, not another manifest owner. The host's real local
manifest borrow reaches this backend; after render returns the host manifest is destroyed before
the driver returns. After-drive capture is immediately inside `drive_frame`, before later graph
inspection or evidence construction. Each render frame ID is checked against the corresponding
driver sequence. Setup/other diagnostics remain included in the original complete-cycle boundary.

The selected synchronous Workbench installs no Task/Subscription producer or execution port; the
injected backend does not run GPU/font workers or retain chunks. Each scale is one selected nextest
case in its own process. These source and actual launch conditions admit quiescent sampling in
this fixture; multiple Relaxed loads are not an atomic transaction. Two equal observations or valid
arithmetic alone do not prove absence of another writer. The generic Core family is not declared
single-threaded, and unrelated parallel tests must not share one measurement process.

Destroyed means the two Vec fields have completed destruction. The final guard still runs within
Arc payload destruction, before its control allocation necessarily disappears and independently
of sibling closure metadata. Numeric text IDs do not retire renderer resources. Shared slices,
temporary recordings, directory/closure/allocator storage, RSS and GPU work are outside this census.
Zero here means zero registered Recorded payload capacity at that named seam, not zero pipeline
memory, no leak in every family or an exclusive current/candidate/in-flight/cache envelope.

## Actual complete-cycle observations

Runs 04/05/06 each execute exactly one selected ignored case, exit zero and complete all nine
actual frames, negative inspections, Window close, final exit and one target Drop. Feature-enabled
observation version1 is separate from the unchanged authored workload11/exact fixture schema13.
It adds real guard/atomic and scalar-evidence costs; no timing/heap benefit is inferred.

| Exact N | Render live groups, each of nine frames | Live op/index capacities | Live Vec capacity bytes at render | Immediately after each drive |
| ---: | ---: | --- | ---: | --- |
| 100 | 1 | 256 / 64 | 157,184 | Zero live groups/capacities. |
| 1,000 | 1 | 2,048 / 512 | 1,257,472 | Zero live groups/capacities. |
| 10,000 | 1 | 32,768 / 8,192 | 20,119,552 | Zero live groups/capacities. |

All 27 render observations equal their own actual referenced-buffer capacity witness. Baselines
before owners and after initial publication are zero in these three processes. At render frame i,
created=i and destroyed=i-1; immediately after its drive, both equal i. After close, terminal exit
and explicit owner Drop, each process retains created=9/destroyed=9 with zero live capacities.
The measured feature-enabled guard is 16 inline bytes, and the private payload including its two
Vec descriptors and guard is 64 bytes. These sizes exclude buffer allocation/Arc headers/allocator
overhead. Do not apply old B4 allocation charges to this larger diagnostic payload.

The large render capacity includes the previously disclosed spare; this observation adds when the
tracked buffers are destroyed, not a claim that spare vanished while rendering. Nine frame samples
are not a continuous high-water or simultaneous group peak. The backend's unit prepared state does
not generalize this release instant to arbitrary async backends, retained recovery or real GPUs.

## Controls and affected checks

Run02 complete Core with the feature off passes 152 tests; run03 with it on passes 155. Nextest
actually executes the three new controls in isolated test processes:

- A real manifest clone retains the original buffers after original Drop without incrementing
  created/live capacity; only the final clone Drop restores the baseline.
- Default, empty owned/borrowed, supplied Arc inputs and each oversized/reserved-empty fallback
  leave this family census unchanged. Expected data does not create a second Recorded owner.
- In the debug-assertion build, a bounded swapped recording with wrong ordered text IDs passes
  actual Recorded registration then panics at the common validation. Catching the real constructor
  unwind returns created/destroyed and live capacity to balance. This is not a release panic test.

Run07 complete feature-enabled probe passes fifty cases; run08 required hardware passes sixteen
M4/Metal font/manifest oracles with original exact pixels and cleanup. These offscreen GPU tests
are separate correctness evidence, not GPU-memory observations from the injected lifecycle runs.
Run09 host frame lifecycle passes eighteen cases, and run10 strict feature-off checks pass. Run11
strict feature/heap/UI-diagnostics checks actually fail on one newly nested observer type. The
v2 correction extracts exactly that same `Rc<Cell<Option<(frame_id, scalar)>>>` into an internal
type alias; it changes no owner, field representation, sample location or runtime logic. Original
v1 snapshots, measurements and the real lint failure remain. Run13 strict checks and run14 format
then pass. Final-source runs15/16/17 repeat the three isolated cycles: every one of the 27 lifetime,
capacity, action and frame-association values equals v1. Timings are not compared or selected.
The new v2 source family retains 1,159 inputs/ten deltas and differs from v1 only in the two
test-helper files containing that alias/field spelling.

Runs18-27 produce nine source/doc PASS outcomes plus the unchanged inherited fourteen-category
policy FAIL. Own-base policy against c99eb0 passes; no policy, ref, scanner or exemption changes.
The finite ledger contains 27 terminal commands: 25 exit zero, original strict type-complexity
failure11 exits101, and inherited policy21 exits1. Skipped/ignored cases retain their actual scope:
probe07 skips21, selected hardware08 skips55, and each manual cycle selects exactly one case.

Final independent results/custody and evidence sealing still gate integration. The
[evidence receipt](evidence/u26-recorded-storage-2026-11-02/README.md) preserves all producing
versions and original failures. Native replay remains separately subject to drawable admission;
the latest 16:11Z read-only preflight is locked. Full live-role/copy/release and product decisions
remain open.
