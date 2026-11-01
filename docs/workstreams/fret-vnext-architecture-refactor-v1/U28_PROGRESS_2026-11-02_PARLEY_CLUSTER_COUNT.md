# U28 complete glyph counts in packed Parley clusters

Date: 2026-11-02. Base: `d8c3b937a49f3b14a5ac144b3b83d9f6380eaab2`.
Status: bounded correctness repair implemented and validated; archive/integration receipt below.
U26 through U29 remain open.

## Original failure and ownership

The [temporary cluster-capacity experiment](U28_TEXT_CLUSTER_CAPACITY_CONTRACT_2026-11-02.md)
stopped before adding its reserve hint. On the original implementation, its real renderer
preparation control twice fails on a 1,025-byte input: `a` followed by 256 acute/cedilla pairs,
the full Inter fixture, scale 1.25 and no wrapping. The failure occurs in Parley before Fret's
cluster materializer. Per-case context and backtrace retain the exact failing input.

A read-only LLDB attempt cannot inspect the dependency's optimized, unavailable variables and
exits unsuccessfully; it is not count evidence. A separate dependency copy under the diagnostic
directory adds only a log before the original narrowing. It observes 512 glyphs, external storage,
offset zero and a ligature-start cluster; the unchanged u8 conversion produces zero and the
original assertion fails. The global Cargo registry source is unchanged. The real public Fret
shaper regression independently passes 254 and fails at 255: one glyph is returned instead of
255, because the original `0xFF` count means an inline glyph.

The [prospective correctness contract](U28_PARLEY_CLUSTER_CORRECTNESS_CONTRACT_2026-11-02.md)
owns this repair separately from capacity selection. Finite official-source inspection finds
no matching wide-count fix in the checked upstream releases/current revision. Parley 0.12.0
separates inline storage but retains an eight-bit count and changes cluster/caret/metric APIs;
it is not an established repair for this input. No 0.12 runtime reproduction is claimed.

## Bounded repair and distribution

`vendor/parley` retains published 0.7.0's source, licenses, dependency requirements and features.
Its two-file production patch keeps the producer's u32 glyph count and uses an independent bit
in the existing flags for inline storage. The cluster writer, spacing finalizer and glyph
iterator change together. Fret production shaping, wrapping, caret, paint and materialization
algorithms are unchanged; the original seven-case corpus and assertions are retained.

The direct workspace dependency selects exactly local `0.7.0-fret.1`, excluded from workspace
membership. An executed external source/path consumer receives that same single dependency and
returns all 512 glyphs. A root-only Cargo patch would not propagate to that consumer. The exact
distinct version prevents packaged consumers silently falling back to unpatched registry 0.7.0;
registry-only U24a/release delivery remains open until a reviewed upstream shipping repair or
explicit distribution decision. No package publication is performed or implied.

The final lock changes only Parley's identity; the intermediate resolver's unrelated generator
Windows edge is retained in the raw record and precisely returned to the original choice. No
other package versions or final dependency edges change. `FRET_PROVENANCE.json` records the
published archive/source identities and original file hashes; `fret.patch` contains all changes
to copied upstream files. The upstream published unit-test sources depend on workspace-only
test support and are not claimed as executed; Fret's actual consumer controls own this proof.

The first full-workspace format check fails during local-dependency metadata lookup: without
an explicit standalone boundary, Cargo ascends from the excluded vendor in this nested checkout
to the enclosing main-tree workspace. An empty `[workspace]` in the vendor manifest fixes that
build boundary. The original failure and prospective metadata-only amendment are retained;
runtime source, feature/dependency requirements and the exact local version do not change.
The next full check exposes upstream formatting differences because the published package omits
its repository formatter configuration. Restore the pinned revision's three-line `.rustfmt.toml`
and record its source/hash, retaining that failure too. Unrelated upstream source is not reformatted.

An isolated diagnostic compiled against each actual `ClusterData` definition observes size and
alignment `(24, 4)` before and `(28, 4)` after on this target. The extra four bytes per stored
cluster are real representation cost, without a heap/peak or latency verdict. The six sealed
GPU allocation profiles remain historical observations. Resume a reserve-only experiment only
after a prospective same-dependency comparison amendment; do not compare unpatched-before with
repair-plus-reserve-after as a reserve attribution.

## Validation and remaining gates

The public count regression retains the original RED and now passes 254/255/256/257/512 actual
glyph boundaries. A second real-font control uses an array-backed two-glyph prefix and, separately,
a different-weight preceding run, then compares ordered glyph IDs/positions/advances/variation
bits across growing clusters. It checks complete actual counts, uniform cluster style indices, external-last
spacing and inline-last spacing. This is a fixed-font continuation oracle, not an independent
caller-style or shaping-engine implementation. Existing ligature/component/newline, fallback, CJK/emoji,
feature/axis, bidi, caret and attributed-paint controls remain. Complete text tests pass 87.
The unchanged seven-case GPU preparation control passes all three wrap selections on M4/Metal.

Renderer default/reference pass 391/393; probe default/combined pass 52/53. Both required-hardware
selections pass 16 each, including the unchanged exact-scale workbench pixel/resource/lifecycle
fixture. Those full-pixel controls are separate from the seven-case prepare/geometry control;
no pathological-cluster full-image oracle is claimed. All three release controls pass with
debug assertions disabled. Strict default/combined lint and full-workspace format pass after
the retained build/format metadata failures. Layering, topology, own-base surface policy, ADR
graph/numbers and workstream state checks pass. Independent production, control and workspace
reviews find no P0-P2 in their bounded scopes. The formatter metadata follow-up and final
evidence review are included in the archive. The frozen v1 and v2 candidates contain identical
Rust source. The final complete control set passes in receipts 09 and 19; v2 changes only
workspace, formatter and provenance metadata. Early receipts 06/07 precede the added
prefix/run/order/spacing control. Final review corrects the earlier overbroad source-identity
wording without changing code or repeating the completed Cargo campaign.

The [sealed evidence](evidence/u28-parley-cluster-count-2026-11-02/README.md) records archive
identity and the complete command ledger. Raw working evidence:
`/tmp/fret-u28-parley-cluster-correctness-20261102`; original capacity control is copied under
`capacity-control/`. Source snapshots, each exact command/output/result, failed debugger,
diagnostic copy, before/after stride, external consumer and bounded reviews are retained.
The main ledger has 32 terminal child commands: the diagnostic original panic, original public
count RED and two original format failures remain unsuccessful; all final affected gates pass.

This repairs one count/sentinel defect. Existing source/run/style limits, broader pathological
text coverage, native OS presentation/input, frozen paired release costs, complete owner/copy/
live memory and packaged cold-author/release gates remain open. The latest passive console
preflight is locked; no native child, wake, unlock or session intervention is attempted.
