# U26: connect dense result scrolling to the authored Workbench

Date: 2026-11-01. Integration base: `f6ad958fad53a955b12b99ca12c91f00703f7f1c`.
The eight-file draft was delivered on `66f56964f6`; its original worktree and frozen sources
remain intact. Status: bounded connected-workload correctness validated; U26-U29 remain open.

## Workload and frame observation

The internal render probe now offers opt-in `scroll-results`. Its existing keyed 22px result
rows remain physically mounted under one neutral vertical Scroll with explicit clipping and a
nonshrinking 440px viewport, below the setup control and independently editable Entity panel.
Only this scenario requires at least 32 rows. One external ScrollHandle binds the viewport;
observers read scalar state and never set offsets or manufacture geometry. This does not prove
publication-owned scroll restoration or virtualization.

Steady requests enqueue actual portable wheel events through the current native lifecycle
ingress at logical (20,120). Delta Y -64/+64 alternates the computed offset between 64 and zero,
continuing across warmup and measured phases. Admission records before/expected offset,
revision, viewport, content and maximum offset. Immediately after delegated RedrawRequested
returns, one scalar observation is frozen onto that redraw's single presented frame, before
GPU callbacks are polled. More than one frame makes that association fail. Matching completion
validates the original frame, including one revision increment and unchanged measured extents.
Missing/wrong observations stay failed; a later correct extra redraw cannot repair them or
inherit their input latency. Physical completion is accounted separately from semantic success.

Scroll receipts use schema 5 / workload 4. The other four scenarios retain schema 4 / workload 3
and their content/scripts. The typed branch changes internal authoring coordinates, so older
non-scroll receipts are not same-source cost controls. Actual native receipt export for the new
scenario has not run in this slice; the observation association has source review and synthetic
ledger tests, separate from the injected and offscreen executions below.

## Executed connected behavior and remaining physical cost

The injected lifecycle cycle passes with 32 rows, computed content height 704px and viewport
height 440px: startup, create panel, wheel down, click the real panel while at offset 64, wheel
back, both all-dirty actions, unchanged and pointer-only frames, acknowledged close and explicit
final exit. The panel advances to one while scene revision stays zero; wheel steps change
neither state. Both wheel steps author zero root/child Views. The local edit authors zero roots
and one child. These are observations, not a performance budget.

The current fixed physical-owner handoff explicitly rejects nonempty scroll bindings. The
local edit therefore constructs 137 physical nodes and writes 137 frame records, with 130
preserved-description/shell clones and zero physical owner handoffs. Selective View authoring
does not establish physical locality. Full-root authoring fallback remains zero in this cycle;
detached physical reconstruction is still present. The original non-scroll fixture retains
every exact physical-reuse, storage, inventory and authoring assertion. No U27 eligibility or
owner API was broadened to make this new workload pass.

## Required-hardware pixels and lifetime

All three explicitly selected required-hardware native-manifest cases pass on Apple M4 / Metal:
the new scroll case and both existing separate/shared-device two-Window cases. There is no
adapter-error early-return pass. The reused backend validates and renders the complete UI-owned
manifest, uses real bundled-font services, waits for GPU queue completion and maps actual RGBA
readback under a clean validation scope. It creates texture targets rather than OS surfaces.

The scroll case uses the existing 320x240 target, 32 mounted rows and a 112px viewport at
y=80..192. After panel creation, initial/down/up readbacks establish all of these predicates:

- A background sample inside the viewport changes from row zero to row three after 64px.
- Full-width chrome/panel and below-viewport bands remain byte-identical, including their glyphs.
- A crop at x=2..240, scrolled y=84..124, equals initial y=148..188 in every RGBA byte. Its
  reference ink is nonempty and differs from the unshifted ink mask, rejecting stale/missing text.
- Returning to zero restores the complete initial post-panel RGBA image exactly.
- All four submitted frames contain exactly one complete Window chunk, including the independent
  panel. The original two-Window fixtures also retain exact one-chunk checks on their readbacks.
- Close/final exit complete, text blobs reach zero before renderer destruction, and exactly one
  release acknowledgement, target drop and renderer drop are observed.

Absolute palette samples account for the existing linear 8-bit intermediate before sRGB output,
as documented by the renderer's output-transfer conformance test. Their tolerance remains one;
crop, exterior-band and round-trip comparisons remain exact.

## Preserved failures, review and final validation

The first default execution passes 18 tests and fails the scroll cycle's inherited three-node
construction assertion at actual 137. The test now separates the existing non-scroll physical
handoff oracle from the new bound-Scroll cost observation. The first Metal attempt fails the
parent's unproven two-chunk expectation; current Window painting actually assembles one chunk.
The next attempt passes both original hardware cases but fails the new fixture's unquantized
dark-color expectation. Each failure remains in the archive. Strict Clippy initially rejects
one new test's post-default phase assignment; only that initializer is rewritten, with all
assertions retained. No production owner correction is hidden in these fixture changes.

Independent runtime/report source review finds no P0-P2. Independent behavior review identifies
two P2 oracle gaps: missing down-frame glyph movement and weakened old manifest cardinality.
Focused follow-up closes both and finds no new P0-P2, including the quantization correction and
bounded CPU cost distinction. Six final probe files equal its reviewed bytes; exact comparison
records the remaining report-test initializer and README baseline-caveat deltas separately.

Final default and heap-profile all-target probe suites each pass 19 tests; eight manual cases
are unexecuted in each ordinary run. All-target strict Clippy passes with and without the heap
feature, and package formatting passes. The final explicit hardware run passes all three
selected cases. Its test binary SHA-256 is
`09afa3671befb518115d1536bb886d3bbac93bb101fb8bbb3068db586b175f64`;
it and all 1,290 explicitly scoped local Rust/WGSL/font/fixture/build inputs match before and
after that run. This is scoped source custody, not exhaustive external dependency attestation.
Raw argv, streams, results, source snapshots, review captures and bounded parent deltas are in
[`evidence/u26-scroll-results-2026-11-01/`](evidence/u26-scroll-results-2026-11-01/README.md).
Repository acceptance results are recorded with that archive.

## Remaining gates

The read-only console preflight is locked; no native OS surface attempt is made. Hardware
offscreen completion/readback does not prove native presentation acknowledgement, physical input
or scanout latency. Frozen tuple/font/profile admission, five paired release campaigns with at
least 120 warmup and 600 measured frames, complete allocation/copy/live-set coverage, typing/IME,
nested overlays, theme/image/external targets, public dynamic multi-Window/recovery, packaged
cold authors and full lifecycle/supervision remain open. The required same-content scroll
baseline must implement this workload and oracle on both sides. U26/U27/U28/U18a/U24a and the
U29 product decision are not completed by this slice.
