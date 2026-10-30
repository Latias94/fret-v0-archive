# U27 one warmed local-update allocation profile

Status: One fixed-scale allocation window executed; no production storage selection or U27
completion is established.

Date: 2026-10-30

Base: `6d65689a57` plus the exact retained measurement-only `cpu_tests.rs` patch. The run precedes
the separate text-batching implementation. Source, profile, raw commands and analysis belong to
[the immutable receipt](evidence/u27-local-update-heap-2026-10-30/README.md).

## Observation boundary

The existing version 2 injected workload now optionally starts a standard DHAT Profiler after
startup and panel creation have published, laid out and painted. It profiles only the next
`local-update`: start before the first pointer event is enqueued, sample immediately after the
successful `drive_window` return, then stop before assertions, evidence storage, later actions,
Window close and final exit. The normal and previous whole-cycle paths pass no optional profile
path and keep their existing observation boundaries. Ordinary tests never query an inactive
Profiler. The new profile is feature-gated and ignored unless explicitly selected.

“Warmed” means after startup and panel creation; this is the first local edit, not a demonstrated
steady-state distribution. All actual input, runtime, publication, layout, paint, injected backend,
completion and safe-point allocations in that interval remain included. Initial and other
preexisting live storage is untracked. A first reallocation of a preexisting buffer can enter as
a full new-size allocation. Neither tracked live/peak bytes nor net live change is a complete
Window/process live set. No copied-byte, exclusive-owner, RSS, GPU or timing conclusion follows.

## Executed single-scale result

| Observation | Value |
| --- | ---: |
| Requested rows | 1,000 |
| Actual mounted records | 4,008 |
| Root / child View authoring | 0 / 1 |
| Full-root fallback | 0 |
| Preserved record clones | 4,005 |
| Frame-record writes / child slices | 4,008 / 4,008 |
| Full retained inventories | 4, each visiting all 4,008 records/nodes |
| Cumulative allocation bytes / events | 86,955,512 / 77,129 |
| Tracked profile byte peak / blocks at that peak | 32,853,576 / 30,176 |
| Tracked bytes / blocks at profile end | 30,330,440 / 30,174 |
| Allocation program points | 577 |

The sum of all 577 disjoint DHAT program-point `tb`/`tbk` totals exactly equals the target frame's
allocation delta. This is now a real per-action stack profile, unlike the earlier combined
three-scale profile. It measures requested allocation including reallocations, not bytes copied.
The successful reused fixture also closes and reaches explicit final exit after profiling; those
outcomes do not turn the short profile into a cleanup/leak measurement.

The byte/event total agrees with the older frame-level 1,000-row observation, while the new source
and instrumentation tuple remains separate. It must not be compared with the old whole-profile
peak or used as release timing. Existing elapsed fields were collected under DHAT overhead.

## Bounded allocation-site attribution

The independent intake directly sums disjoint program points from this one profile. It uses fixed,
manually checked site lists, not caller-inclusive sums, a source parser or historical percentages.
The archive retains all expanded stacks and the small one-off arithmetic script.

| Manually checked sites | Points | Requested bytes | Events | Window bytes |
| --- | ---: | ---: | ---: | ---: |
| Frame mixed record slots and reverse directory | 2 | 11,874,968 | 21 | 13.656372% |
| Preserved description capture/lowering child buffers | 10 | 11,278,080 | 4,008 | 12.969943% |
| New kernel Boxes and mutable Node slots | 8 | 7,120,512 | 4,020 | 8.188684% |
| Identified layout, scene and paint-cache directory sites | 24 | 42,869,296 | 12,100 | 49.300263% |
| Identified injected background oracle | 1 | 384,272 | 9 | 0.441918% |
| Not individually classified | 532 | 13,428,384 | 56,971 | 15.442821% |

The 45 checked points account for 84.557179% of requested bytes. The frame mixed backing alone
is 11,336,344 bytes; its inline record, directory and spare-slot roles cannot be split by this
stack. Seven explicit `NodeKernel::element` Box sites account for 4,008 allocations and
3,975,936 bytes; Node slots add 3,144,576 bytes. Thus zero root authoring does not establish clean
kernel reuse. The two preserved-shell buffer stages request 5,607,000 and 5,671,080 bytes; these
are container allocations, not a measurement of record memcpy or all nested props.

Distinct layout targets include Taffy's anonymous-flex-item scratch (12,584,320 bytes), its
measure-call cache (3,205,064 bytes), and the separate UiTree frame-measure cache (4,253,680
bytes). They are disjoint sites, not costs that description sharing automatically removes.
Inventory visits are observed separately; their inlined/truncated stack absence does not prove
zero inventory allocation. No unknown point is assigned to an owner just to improve coverage.

The next production slice should avoid clean shell reconstruction through one shared description
store and borrowed mount/phase reads. New mutable kernels, topology, Taffy and scene/cache storage
remain explicit subsequent costs. The site totals are gross targets for comparison, not guaranteed
savings or evidence selecting placement blocks over COW pages. Keep full inventory oracles and
atomic-head/candidate/stale-input/resource guards during that cutover.

## Reproduction and correctness checks

```text
CARGO_BUILD_JOBS=1 cargo +1.92 nextest run -j1 --locked --offline \
  -p fret-vnext-render-probe --features heap-profile --run-ignored only \
  -E 'test(u27_injected_backend_warmed_local_update_heap_profile)' --success-output final
```

`FRET_U26_LOCAL_PROFILE_ROWS` optionally selects one integer in `1..=10000`; this receipt uses the
default 1,000 only. Run each manual profile in its own selected nextest process, never with another
Profiler in the same process. The test creates an independently new directory and preserves the
standard DHAT file plus a JSON record. A partial file after a failing test is not a passing result.

The ordinary default and heap-feature suites each pass 15 tests; the newly selected manual test
passes separately. Strict all-target/all-feature Clippy passes. The previous full-profile test's
source is unchanged except its `None` argument and its three-scale run is not repeated for this
slice. The independent review found no remaining source-level must-fix and explicitly records the
short profile's untracked storage and failure-path limits.

Use actual per-point stacks and the construction/phase counters to plan description sharing,
mutable-kernel custody, frame directories and layout/scene work separately. This profile alone
selects neither placement blocks nor COW pages and does not satisfy the complete U26/U27/U29 gate.
