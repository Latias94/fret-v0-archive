# U26 progress: borrowed tree-operation counters

Status: Implemented and verified as an observation slice. U26 remains open.

Date: 2026-10-29

Preceding sources: owner-cost implementation `1f9b4f1e05`; evidence/protocol `438bf870fa`;
source-author feedback `6393f4f91b`.

## Requirements and implementation

- Count actual layout, measurement, prepaint and paint entry points, including repeated/probe
  invocations. Do not infer visits from mounted-element counts or an inventory invocation count.
- Keep optional observations within the admitted Window/frame sample. Default-off execution and
  existing early cache/clean returns remain intact; no pointer-bearing tree debug recording is enabled.
- Preserve the current-head authority, retained-product classification, first-fault/error/panic
  handling, scene behavior, and existing proof tests.

`WindowUiNodeWork` is a scalar part of `WindowUiFrameCosts`. `WindowUiPhase::Published` temporarily
borrows it from the lifecycle sample; `reborrow` forwards that borrow into nested kernel operations.
The retained Window/tree/frame products have no new telemetry fields. The legacy phase has no sample.

Layout and measurement count entry calls before early returns; performed counts enter the actual
node-kernel closure. Prepaint counts recursive interaction-node calls. Paint counts entry calls
and its existing non-replay path, including passthrough. These count invocations rather than unique
nodes. A call/performed difference is not purely cache hits because other early returns exist.
The probe adds `ui_work.node_work` to its internal schema-2 receipt without rewriting archived receipts.

## Evidence

The native lifecycle regression failed before wiring with `layout_calls == 0`. After wiring, all
ten lifecycle-frame tests passed, including exact-sequence sampling, disable/failure clearing,
completion ordering and recovery behavior.

The focused UI regression runs measurement off/on against the same structural/text workload. It
measures the same root twice and requires a second invocation without another kernel measurement,
then lays out/prepaints/paints through the current publication. It compares retained classification,
nonempty scene operation count and fingerprint across modes and checks debug recording stays off.
This is a scene-work/classification check, not a differential GPU pixel claim.

Final automated validation:

```text
cargo nextest run -j 1 -p fret-ui --no-default-features --lib
cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --lib
cargo nextest run -j 1 -p fret-host-winit -p fret-vnext-render-probe
cargo clippy -j 1 -p fret-ui -p fret-host-winit -p fret-vnext-render-probe --all-targets -- -D warnings
```

The two UI modes passed 1,580 and 1,589 tests; host/probe passed 86 tests. Strict Clippy passed.
Format/diff, layering, topology, retained-state debt, workstream and ADR checks passed. The five
simplification lenses and a separate borrow/measurement review found no issue and removed no proof
test. Focused formal review `u26-node-work-4ttkhhjk` completed with no findings; its independent
adversarial read used Codex only, with no external-provider route. This internal observation diff
is below the full-review executable-size floor and does not alter an ordinary public contract.

These are the affected owner/host checks, not all workspace or GPU pixel gates. The
[committed-source GPU archive](evidence/u26-node-work-2026-10-29/README.md) binds two successful
14-frame Metal journeys to `ad29aaf572`. The diagnostic first local update reports 408 layout,
1,712 measurement, 408 prepaint and 408 paint calls, with all layout/measure/paint calls entering
their performed paths in that frame. The timing-only run has no detailed observations, and both
modes retain the same 12/11 root/child authoring counts. No paired release timing comparison or
performance improvement is claimed.

## Remaining coverage

This slice does not count every tree helper, cache replay record, inventory field, physical copy,
allocation, directory/reference byte, or live resource. Existing per-operation durations remain
inclusive. Failed unpresented frames still do not create successful probe FrameSamples. Complete
U26 counter/workload admission and release-profile comparisons remain open. The failed S1 source
trial stays failed; this internal observation work does not repair or waive public authoring gates.
