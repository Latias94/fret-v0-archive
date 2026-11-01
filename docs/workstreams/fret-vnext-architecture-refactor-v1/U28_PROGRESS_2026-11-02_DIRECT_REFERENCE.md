# U28 fixed direct compact reference

Date: 2026-11-02 (Asia/Shanghai). Implementation base:
`34700529646ad90be7d5f8c7f53d11487286d900`.
Status: bounded development/release controls, affected owners, strict lint and CLI rejection
checks and the release application build pass. Raw evidence is sealed and independently reviewed;
U26 through U29 remain open.

## Reference boundary

The [prospective contract](U28_DIRECT_COMPACT_REFERENCE_CONTRACT_2026-11-02.md) was frozen before
source implementation. The previous A3/B4 comparison selects Recorded buffer ownership; it is
not an uncached scene encoder reference. This slice adds default-off `scene-encoding-reference`
features to the existing renderer and probe, with a hidden fresh-only, one-way enable method.
The existing render-attempt index freezes selection even after a failed attempt or perf toggle.
Feature absence removes the mode storage, API and new boundary observations.

Direct mode assembles every authoritative manifest through the existing complete validation,
including supported resource-free and empty inputs. It retains resource/text/SVG preparation,
the same primitive encoder, RenderPlan, binding/upload buffers, dispatch and health checks.
It bypasses fragment context/key/payload maintenance, whole-frame keys/acquisition, payload
alignment and reusable encoding store. Only unkeyed encoder scratch is moved out and returned;
its retained contents are cleared by the next ordinary full encoder invocation. The default
empty alignment selects the existing full uploader. No reset/clear-cache proxy, second renderer
implementation, pooling, residency policy, dynamic selection or batching change is introduced.

Five existing mixed fixtures render literal FlatCompat oracles with the same resource owner as
their manifests. The design intakes initially proposed rejecting such input. The frozen contract
instead applies the fixed bypass to both sources, retaining their labels and original independent
literal ops. A literal frame cannot install scene caches before a later manifest frame. Separate
literal Renderers in probe fixtures remain current. FlatCompat is still a migration input; its
removal and final host policy are not closed by this temporary reference.

Seven feature-gated, perf-enabled scalars observe actual direct/full-encode/context/key/maintenance/
alignment/store boundaries through the existing stats, aggregate and per-frame snapshots. Store
completion is counted before final perf publication. Scratch return is not a reusable store;
direct is neither a cache hit nor a miss. Zero observations are coupled with finite independent
source review and actual submitted/readback work, rather than treated as a standalone proof.

## Real RED/GREEN and warm upload control

Run01 has only configuration, observations and the new witness wired. Apple M4/Metal completes
four real identical admitted-quad readbacks, then fails because the second direct-selected frame
still has whole-frame hit=1 instead of zero. The producing renderer/build inputs are snapshotted,
and their post-build hashes are unchanged. This is an actual route failure, not a synthetic flag
or a compile error. After installing the bypass, run03 passes the same warm witness, a real
fresh/repeated/late/failed-attempt control, and a three-frame private scratch allocation control.
Run04 passes the current warm control.

Runs06/07 each pass ten required-hardware cases: eight original mixed/resource/order/effect/
viewport cases and two new controls. Current-specific invalidation and cache assertions remain
exact; direct has explicit alternate route assertions. Pixel tolerances, resource revocation
before preparation, required SVG failure, clear-only sentinel and cleanup checks are preserved.

| Four identical submitted/readback frames | Current | Direct reference |
| --- | --- | --- |
| Actual boundary vector | `[0, 0, 1, 1, 1, 1, 1]` each frame | `[1, 1, 0, 0, 0, 0, 0]` each frame |
| Whole/payload hits | Both 0 in frame 1, both 1 in frames 2–4 | Both 0 throughout |
| Quad writes / bytes, frames 1–3 | 1 / 624 each | 1 / 624 each |
| Quad writes / bytes, frame 4 | 0 / 0; resident hit=1 | 1 / 624; resident hit=0 |
| Visible output | Exact full-image equality and positive samples | Same exact full-image equality and samples |

The vector order is direct frames, full encoder calls, context builds, whole-key builds, fragment
maintenance, alignment calls, reusable stores. Four frames revisit the actual three-slot upload
ring; a two-frame comparison would not establish the current resident control. This is functional
work attribution, not evidence that either strategy is faster.

The private owner test requires no installed cache key or cached instance/draw streams and checks
actual instance/uniform Vec pointers and capacities across three completed GPU submissions. The
aggregate snapshot also counts three direct/full-encode calls. It proves bounded storage reuse,
not zero allocations, deep ownership, copies, peak, RSS or GPU retirement.

## Probe integration and failures retained

`--direct-compact-reference` is parsed in every build and admitted before outputs, profiling or
Window creation only for feature-enabled exact-mounted static4 with bundled fonts. Successful
bootstrap reads actual renderer state independently of the request; failures retain absent state
and the original first error. Lifecycle explicitly selects false. Exact native receipts become
schema14/workload11; shared CPU/GPU fixture ledger versions stay unchanged.

The existing surface exposes a feature-gated borrowed configuration for four typed scalars.
Successful create/update observes actual configured values and rejects drift; extent changes
remain valid. Host pending-completion current/peak includes callback/event-loop lag and excludes
unrelated uploads and failed presents. Neither observation establishes physical queue depth,
scanout or an enforced queue bound. Heap/storage build facts retain their probe-local scope;
effective dependency features and runtime tracing/profile state still require external admission.

Runs09/10/11 fail to compile before executing tests because the enlarged native `json!` reaches
its macro recursion limit. The original inputs and failures remain. Only the newly added fields
are split into smaller post-construction JSON assignments; the recursion limit is not raised.
Run22 then passes all 53 ordinary probe tests. Runs23/24 each pass sixteen M4/Metal hardware cases,
including fourteen main-manifest cases and two separate fixed-font controls. Main snapshots prove
actual routes; font preparation alone does not. Literal oracles and destructive device-loss/
no-false-release expectations remain unchanged.

## Remaining verification and scope

Runs12/13 pass the full renderer default/reference-compiled suites (390/392); these ordinary
suite launches keep current selection, while runs06/07 explicitly exercise the two modes.
Runs14/15 pass default and reference+heap+storage probe suites (52/53); run16 passes eighteen
host lifecycle cases. Run17 strict default fails on the original schema13 constant becoming
unused in the ordinary binary after native schema14 is separated. A one-line `cfg(test)` retains
its unchanged fixture value. Corrected strict default40, combined-feature41 and format42 pass;
planned runs18/19 are not executed after the sequence stops on run17.

Runs25/26 pass all three focused controls in release, with current/direct explicitly selected
for the warm witness. The API control itself exercises both configurations and the scratch
control explicitly selects direct in either process. They retain the same 624-byte/full-write
and fourth-slot-skip observations; their run durations are not a paired timing comparison.
Runs27/29 build default/reference ordinary development binaries. Actual process checks28/30
reject feature-off direct, lifecycle direct and missing-font direct requests with the expected
errors and no evidence or heap files. These unsupported requests exit before native runners;
they do not constitute OS-surface attempts. The default executable is preserved outside the raw
archive after its process exits, with an explicit identity/relocation receipt. Reference
executable custody is likewise separate from archive content.

Run31 builds the reference-enabled release application successfully. It retains six inherited
UI log-only unused-variable warnings; no release strict pass is claimed. Its preserved executable
SHA-256 is `f1ef0ed967f1128a717ef177f2db87c09c436776d443d5705b7a16ed2a7f387a`.
The resolved normal/build feature tree32 contains no heap/storage diagnostic feature or DHAT;
it is build configuration evidence, not runtime tracing-off or native admission. Run33 records
the pinned compiler. Layering20, topology34, own-base surface35, retained debt37, ADR graph38 and
workstream state39 pass. The inherited surface gate36 still fails with fourteen pre-existing
categories; own-base success does not waive them. Finite independent
renderer/probe reviews report no must-fix at their recorded source scopes; split JSON and the
fixture-only constant receive separate bounded follow-ups. They are source reviews, not
independent reruns or whole-goal acceptance.

All commands use the implementation worktree, pinned Rust 1.92, one Cargo job, no incremental
build and the shared target. Raw commands/results, original failures, source versions, reviews
and actual observations are preserved in the
[sealed evidence](evidence/u28-direct-reference-2026-11-02/README.md). Its 740-entry ZIP has
2,597,713 bytes and SHA-256 `7bee87e590844f766f42efa38cf7fed142d19b525f61c4204b3072c556045079`;
CRC and each entry's size/hash pass. The final independent audit checks all 45 frozen source
records and all 40 original terminal commands with no new must-fix. Later packaging/Git checks
remain separate and cannot rewrite this raw ledger.

All three passive preflights in this slice observe a locked console, so no native Window is attempted.
The prior fixed-source 21-row native replay remains unexecuted. The protocol's old caffeinate
preparation clause is explicitly superseded for future runs by passive admission with no session
intervention. Neither offscreen tests nor a release artifact can replace native functional replay,
the fixed 120/600 request series, five AB/BA pairs, actual surface tuple or an admitted outstanding
bound. Existing policy debt, complete memory/copy/live-role budgets, non-adjacent batching,
publication locality, packaged authors and the U29 investment decision remain open.
