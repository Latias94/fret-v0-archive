# U26 prepared-device actual-GPU allocation observations

Date: 2026-11-02 (Asia/Shanghai). Implementation base:
`c9c39599b5700b3269ff34283df58afd7a3348d9`.
Status: six frozen diagnostic profiles, original no-profiler controls, affected suites and strict
checks pass. Independent final evidence review finds no must-fix, and raw evidence is sealed.
U26 through U29 remain open.

## Frozen scope and source

The [contract](U26_GPU_HEAP_CONTRACT_2026-11-02.md) is frozen before changing the existing
`native_manifest_gpu_tests/exact_mounted.rs` fixture. Independent design and single-file source
reviews find no must-fix. Production UI/runtime/renderer/host code, input order, nine original
actions, six literal references, full graph/pixel/glyph/source assertions and actual cleanup are
unchanged. This adds optional scalar snapshots and one ignored single-scale profile entry using
the existing DHAT 0.3.3 allocator and HeapSnapshot/HeapDelta, with no dependency or feature addition.

The measured Device/context and independent six-reference GPU/readback sequence are prepared
first. The profile then covers measured backend/renderer/font/runtime construction, initial
publication, all nine actual GPU-driven frames, diagnostics/JSON/assertions, close, consuming final
exit and function return. Only after that return are the final totals/current/profile-peak read;
all run-local owners, including the nine RGBA images and JSON/Observer history, have then dropped.
The borrowed Device/context and six reference RGBA Vecs remain outside and alive. Profile parsing
and the final profile summary occur after stopping the Profiler.

Per-drive snapshots enclose input Vec construction or real resize/metrics update through actual
completed-readback driver return. Following full projection/census/JSON remains whole-profile
cost, outside that narrower drive interval. Publication/close/final-exit snapshots similarly name
their exact call boundaries. Existing local wall-clock boundaries are retained; additional
Stats queries remain gross profile work. No statistics reset or interval-peak subtraction occurs.

The producing fixture SHA-256 is
`b2d29ddf0397be05b96015ac0b132ab2c230d72de5f09a2064c022044afdfd43`; the same preserved test
executable SHA-256 is `65639d24c6b09862cc531913d65cbd241c5dca1d217644b13e87c69b25cc5055`.
Before/after hashes match for every measured command. Rust 1.92, Cargo.lock, exact feature tuple,
fixed fonts and commands are retained. Heap and reference features are enabled; storage
diagnostics is absent from the measurement tuple. This is a new development diagnostic tuple,
not the earlier CPU-only A3/B4 or native/release baseline.

## Six actual observations

Each prospective command selects exactly one ignored test in an isolated process, one scale and
one explicit current/direct choice. Order is current/direct at 100, direct/current at 1,000, then
current/direct at 10,000. Every tuple has one sample. Each completes nine UI GPU readbacks plus
six independent literal readbacks, exact membership/pixels, one release acknowledgement,
target/renderer destruction, zero live text blobs and terminal lifecycle exit. Actual seven-field
route observations independently confirm the selected execution; a request flag is insufficient.

All values below are bytes or DHAT allocation events, without subtracting harness estimates.

| Exact N | Selection | Cycle requested bytes | Allocation events | Profile-window byte peak | Tracked live after run |
| ---: | --- | ---: | ---: | ---: | ---: |
| 100 | Current | 116,921,590 | 223,522 | 39,307,619 | 25,189 |
| 100 | Direct | 116,781,551 | 223,487 | 39,307,619 | 25,189 |
| 1,000 | Current | 369,486,902 | 715,528 | 47,663,341 | 25,189 |
| 1,000 | Direct | 368,534,867 | 715,473 | 47,185,949 | 25,189 |
| 10,000 | Current | 3,179,234,071 | 5,619,961 | 233,204,793 | 25,749 |
| 10,000 | Direct | 3,164,854,700 | 5,619,879 | 226,014,025 | 25,749 |

Observed requested-byte differences are 140,039 / 952,035 / 14,379,371 in favor of direct, about
0.12% / 0.26% / 0.45% of their current gross cycles. One diagnostic sample per tuple establishes
neither repeatability nor throughput/latency superiority or a production strategy. At10,000,
the request difference is concentrated in setup; seven subsequent drive byte counts are exactly
equal between these samples. Allocation counts/requests alone cannot explain CPU execution cost.

| N=10,000 driven action | Current requested bytes | Direct requested bytes |
| --- | ---: | ---: |
| startup | 586,128,154 | 586,125,536 |
| setup | 682,743,666 | 668,366,930 |
| local_one | 87,009,022 | 87,009,022 |
| unchanged | 54,307,020 | 54,307,020 |
| pointer | 56,289,916 | 56,289,916 |
| all_dirty_one | 655,437,654 | 655,437,654 |
| all_dirty_two | 657,089,692 | 657,089,692 |
| resize | 97,685,474 | 97,685,474 |
| resized_unchanged | 55,399,171 | 55,399,171 |

Drive intervals are subsets of the whole profile and must not be added to it as extra cost.
The large shared costs require attribution before further investment; the small observed mode
difference cannot justify treating scene-cache selection as the dominant workbench problem.

Finite inspection of the standard DHAT program points identifies concrete follow-up owners.
At N=10,000 current, the largest individual request point is SceneRecording ops-Vec growth
under UI paint: 360,950,256 bytes / 126 allocation/reallocation events. Another point is cluster
builder Vec growth under text preparation: 195,171,200 bytes / 169,976 events. Other high points
include word-wrap shaping and Taffy-tree construction during publication. The largest event-count
point is a Swash/Zeno raster buffer under text prepare: 59,125,549 bytes / 929,914 events.
These are individual allocation-stack observations, not mutually exclusive crate/owner or phase
totals. Event counts are not glyph counts. Source inspection confirms the cluster helper grows
a passed Vec when a cluster is absent; it does not repeatedly collect a Vec per glyph. No
production allocation strategy is changed in this checkpoint. The raw point indices, full
stacks and source anchors remain in the attribution intake for a separately bounded next unit.

## Meaning and limits

Totals include requested allocation sizes and full new realloc sizes, not copied bytes or only
growth. Current/peak values cover DHAT-tracked Rust allocations in the active window, across all
process Rust threads. They include renderer/runtime/UI work, sentinel/readback storage, retained
RGBA/JSON/census history, diagnostics, printing and assertions. No expected-byte subtraction
manufactures a production-only result.

Preprofile context/reference/cache allocations are initially untracked; freeing one is ignored,
whereas a window-time realloc imports the new allocation. Background/native work can outlive
readback and the final snapshot. Consequently the final 25 KB tracked floor is neither total
remaining process memory nor an owner leak verdict. The profile-wide maximum is not a per-edit
peak. These observations do not measure native allocator/Metal/GPU residency, RSS, machine-copy
traffic or exclusive current/candidate/in-flight/cache live roles, and do not prove quiescence.

## Controls and remaining gates

The original ordinary hardware fixture passes for both selections with observation=false:
twenty-seven UI frames and eighteen references per invocation, no heap fields or active-profile
summary. The heap-enabled allocator is present but no Profiler is started and inactive HeapStats
is never queried. Default probe 52 and combined heap/storage/reference probe 53 pass; both strict
Clippy configurations and final rustfmt pass. The new heap case remains ignored in those ordinary
suites. Source/binary guards, six original profiles and frame/cleanup counts pass independent
data checks. No favorable rerun replaces a measured tuple.

All 21 original commands are terminal and exit zero. Effective measurement-feature resolution,
pinned compiler identity, own-base surface policy, workstream state and ADR graph are recorded.
Final independent review checks all 11 finite source/build/doc records, the real command logs and
all six original/copied profiles. In this batch the final DHAT profile statistics equal the
after-run snapshots; equality is not evidence of broader background quiescence. Inherited policy
debt is not waived by the own-base pass. The [sealed evidence](evidence/u26-gpu-frame-heap-2026-11-02/README.md)
contains 169 entries / 3,407,242 bytes, SHA-256
`01f816da3cc948b10d49eaccfc12d61c68f93616d9a53d90e50b9a526b428485`.
CRC and every content size/hash pass. Later package/Git checks stay outside this immutable
21-command ledger.
The actual native console remains locked, so there is no OS-surface run. Native functional replay,
the five-pair release timing campaign, complete memory/copy/live-role budgets, further publication
locality and the U29 Continue/Simplify/Narrow decision remain open.
