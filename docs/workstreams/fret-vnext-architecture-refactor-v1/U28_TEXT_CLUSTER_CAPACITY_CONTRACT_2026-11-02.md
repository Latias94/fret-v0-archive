# U28 temporary text-cluster capacity experiment

Date: 2026-11-02. Base: `d8c3b937a49f3b14a5ac144b3b83d9f6380eaab2`.
Status: prospective bounded allocation experiment. U26 through U29 remain open.

The [actual-GPU heap evidence](U26_PROGRESS_2026-11-02_GPU_HEAP.md) attributes one N=10,000
allocation stack to cluster-builder Vec growth: 195,171,200 requested bytes / 169,976 events.
Those are allocation/reallocation events, not glyphs, helper calls or an exclusive phase total.
Target this measured construction site with one ordinary capacity hint, rather than adding
another cache, pool, prelude, public API or observation authority.

Immediately after `PreparedLine::into_parts`, request additional room in the existing temporary
cluster-builder Vec with `clusters.reserve(layout.clusters().len().min(prepared_glyphs.len()))`.
Use standard reserve and existing spare capacity; do not add the existing length again, use
reserve_exact per line, or reserve an entire paragraph before processing. Do not pre-reserve
GlyphInstance storage: prepared/no-ink/failed-raster inputs need not produce instances.

The minimum is an O(1) hint from two existing slices, not cluster identity, an exact output count
or a universal memory bound. Preserve range/direction/deduplication, glyph filtering, ordering,
indices, paint/font fingerprints, empty-line/caret metrics and ordinary Vec push growth. A zero
hint never skips line processing. Do not change final map/collect/Arc conversion, shape-cache,
atlas/resource ownership or eviction. Builder capacity stays temporary; terminal allocation and
copy costs remain real. An overestimate can still change construction peak.

Reuse all existing ligature/combining-cluster residency, fractional-scale multiline, Word and
Grapheme wrapping, CJK/emoji/fallback, feature/axis, paint and resource-reset controls. Add one
real preparation control only for the uncovered empty/blank/whitespace and mark-heavy/multiline
input family, checking source ranges, glyph/cluster membership and finite geometry. It must pass
on the original and candidate implementations; there is no intended functional RED. Do not test
Vec's exact capacity or invent synthetic allocation proofs.

Keep the six previous profile tuples immutable as the sole prescribed before observations;
do not select a different favorable baseline or rerun unchanged samples without a new reason.
Their source, binary, workload, fonts, profiler, feature tuple and complete pixel/lifecycle
contract are fixed. Capture the candidate source and executable identities, then freeze six
matching after commands before execution. Reuse the unmodified profile fixture and all nine
actions/six references; each tuple remains one process/sample. Compare complete requested
bytes/events, profile-window peak and tracked endpoint, including reserve allocations that
move from the old growth stack. The source change cannot be credited merely because an old
program-point stack disappears. Require fewer observed gross requested bytes/events at every
scale/mode and no observed profile-peak regression to adopt this candidate on this evidence.
Endpoint values remain reported window data, not a final-zero or leak test. A regression requires
investigation or retaining the original policy; preserve every failed or unfavorable attempt.

Run the full affected renderer tests and original required-hardware pixel/resource fixtures on
both current/direct selections, affected probe default/combined checks, strict Clippy and cargo
fmt. Use pinned Rust 1.92, locked/offline Cargo, one build job, no incremental and the shared
target from the implementation worktree. Review the bounded production diff and actual before/
after evidence before precise integration. Only the experiment's own pending change may be
withdrawn if rejected; never restore another user's work.

This capacity decision has no intended text-semantic contract change. Its allocation evidence
does not establish unprofiled CPU p95/p99, five release pairs, complete owner/copy/live budgets,
native presentation or a U29 investment decision. The native console remains passive-preflight
gated; no wake, unlock, caffeinate or session intervention is authorized.

## Correctness stop before implementation

The original preparation control failed twice before any capacity hint was added. The retained
1,025-byte input (`a` followed by 256 acute/cedilla pairs, Inter full fixture, scale 1.25, no wrap)
reaches Parley 0.7.0's `push_cluster` with 512 glyphs; narrowing its count to u8 yields zero and
triggers its original assertion. A separate real shaper regression passes 254 glyphs and observes
only one at 255, where the count collides with Parley's inline-glyph sentinel. Original failures,
the unsuccessful debugger attempt and the isolated logging-only dependency copy are retained.

The experiment is suspended with production `glyph_materialize.rs` unchanged. The separate
[correctness contract](U28_PARLEY_CLUSTER_CORRECTNESS_CONTRACT_2026-11-02.md) owns the dependency
repair and glyph-completeness proof. Its representation cost makes the old six tuples unsuitable
for isolating a later reserve hint. Keep them immutable; freeze a prospective same-dependency
comparison amendment before resuming allocation selection. Do not shorten this control corpus,
remove its assertions or relabel this failure as an intended capacity RED.

The [same-dependency v2 amendment](U28_TEXT_CLUSTER_CAPACITY_V2_CONTRACT_2026-11-02.md) resumes
only the prospective comparison after the separately committed correctness repair. It retains
the original candidate and selection conditions but requires six new repaired-dependency A
controls before B, with unchanged source/measurement semantics. This original contract and its
failed control are historical evidence; the old six profiles do not become the new A arm.
