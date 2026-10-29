# U26 progress: short-circuit retained-inventory observations

Status: Implemented; automated validation/review complete. Source-pinned GPU attempts failed before
the first frame with the desktop locked; successful export remains pending.
U26 remains open.

Date: 2026-10-29

Preceding source: `9b2b7c3692`; runtime node-work source: `ad29aaf572`.

## Requirements and implementation

- Observe named retained-product predicate iterations at their real owner loops rather than
  multiplying inventory invocations by mounted elements.
- Preserve the exact audit predicates, their ordering, short-circuit returns, and retained-field
  exhaustiveness. Failed admission remains failed in either observation mode.
- Keep measurements outside retained products and default-off. Record only the existing post-phase
  inventory pass; do not run a duplicate pass for diagnostics or enable tree debug recording.

`WindowUiInventoryVisits` records tree-node checks and frame-record checks for legacy bindings,
static pointers and code-free retained payloads. Optional mutable scalar counters travel through
the existing inventory call to those owner loops. The ordinary tree predicate uses the same
implementation with no sample. Full-root candidate/preparation/cleanup calls explicitly pass no
sample; this slice's observations remain scoped to the existing phase inventory timing.

The nested `phase_retained_inventory.visits` probe data preserves each scan separately. This
counts logical predicate invocations in the instrumented path, not unique nodes, actual CPU
memory accesses, allocated/copied bytes or a complete field inventory. Instrumentation may make
otherwise optimized-away predicate iteration observable; observer overhead must still be measured
and on/off timing series must remain separate.

## Evidence

The new regression first fails with all four counters at zero rather than three, while the three
safe records still qualify as complete. After wiring, it must verify a complete scan, a static
pointer at the second record stopping that scan before code-free checks, and an early debug-history
tree rejection preventing all four named scans. Every case compares measured and unmeasured
admission results. Existing safety/proof assertions are preserved; internal call sites only receive
the new explicit no-sample argument when they are outside phase measurement.

Selected publication/retention/code-free UI suites passed 187 tests in each diagnostics mode.
After the final phase proof and single-predicate entry cleanup, the non-diagnostic owner suite
passed 189 tests. Six diagnostic tests covering both new proofs, debug-history classification,
measured primary/cleanup panic and retirement failure also passed. Host/probe passed 86 tests.
Strict Clippy with denied warnings passed over UI/host/probe all targets. Format/diff, layering,
topology, workstream/ADR and retained-state-debt checks passed. These are affected-chain checks,
not a full workspace or all-renderer-pixel claim.

```text
cargo nextest run -j 1 -p fret-ui --no-default-features --lib -E 'test(publication::) | test(retained_product) | test(code_free) | test(disabling_debug)'
cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --lib -E 'test(phase_inventory_accumulates_visits_from_the_admitted_product) | test(retained_inventory_visits_follow_short_circuit_record_scans) | test(disabling_debug) | test(measured_current_head) | test(measured_retirement_failure)'
cargo nextest run -j 1 -p fret-host-winit -p fret-vnext-render-probe
cargo clippy -j 1 -p fret-ui -p fret-host-winit -p fret-vnext-render-probe --all-targets -- -D warnings
```

Five simplification lenses found no issue. Full formal review `u26-inventory-visits-ey4r19m7`
collected seven Codex results and completed merge/report with no findings. No validator launched
because the merged batch was empty; no external-provider job ran. The subsequent removal of the
newly introduced test-only tree wrapper retained one exhaustive predicate with an optional counter;
the adversarial reviewer inspected that current implementation and final checks covered it.
Four [source-pinned GPU attempts](evidence/u26-inventory-visits-2026-10-29/README.md) at `8c959cd472`
all failed before the first frame with `SurfaceAcquireFailed { source: Other }`. Diagnostics retries
and a timing-only control agree. Console inspection reported a locked desktop; a two-second
display-wake delay did not resolve the failure. This supports an environmental hypothesis, not an
exclusive root-cause claim. All failure receipts remain archived. No successful new-source GPU
export, runtime timing campaign or observer-overhead result is declared here.

## Remaining coverage

The counts omit earlier tree-field predicates, nested fields, frame reverse indexes, child lists,
placement/catalog validation and other publication directories. An early tree-field rejection can
yield zero named visits while doing validation work. This does not waive or complete U26 visits,
physical copies/allocations, directory/reference bytes, live resources, workloads, release campaign,
or cold-author gates. No safety classification is made less conservative and no performance
improvement is claimed.
