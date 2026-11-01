# U26: connected managed validation

Date: 2026-11-02. Source base: `366f1309a1ce6d8d1c8cadd791ed3fea782dab26`.
Status: bounded fixture correctness, affected acceptance and independent source review PASS.
The inherited legacy-surface gate remains FAIL in 14 categories. U26-U29 remain open.

The [prospective contract](U26_MANAGED_VALIDATION_CONTRACT_2026-11-02.md) connects actual
Entity-owned validation Tasks to the existing Workbench and shared lifecycle. The bounded
fixture uses the existing TokioSpawner with one real worker and a probe-owned Dispatcher;
neither a copied TestExecutor nor synchronous listener completion supplies the result. The
future counts the characters in its owned `checked` input only after its controlled gate opens.
The concrete controls View owns generation, status and Task; observation cells supply no result.

Ten logical frames cover Idle startup, Workbench creation, panel creation, independent panel
edit, request one, superseding request two, cancellation, request three, accepted Valid 7,
and request four followed by close. Four requests must start and release their captured payloads;
only request three may compute and invoke one accepted callback on the UI thread. Old gates
are released after cancellation without callbacks. The fourth gate remains closed until owner
teardown. Window close, consuming final exit, the successful Tokio drain receipt and Dispatcher
quiescence are separate required facts.

## Original failures and acceptance corrections

Run01 rejects a locked build because the two new dev-dependency edges need a lock update.
Offline resolution changes only the probe's dependency edges: no package/version/source drift.
Run04 passes all 20 Entity Task owner controls; run05 passes all eight Tokio quiescence controls.
Run07 fails compilation because two panic diagnostics require Debug on lifecycle outcome types;
no new test executes. Removing those interpolations keeps Closed and Exited as the only accepted
terminal outcomes.

The initial independent review finds a P1 pixel-oracle gap and a P2 panel-publication gap.
The revised GPU fixture retains its original checks and adds seven independent literal scenes,
fixed status/panel/dense strings and geometry, and byte-exact region comparisons. It separately
checks the actual published panel revision zero, then revision one throughout validation. A
changed status background cannot stand in for visible result glyphs. Shared renderer/shaping/font
implementations can still produce common errors; this is not an external golden.

Run09 executes the five focused CPU controls: four Dispatcher tests pass, but the shared journey
fails before close because the unchanged Workbench renders seven times instead of its initial
two. The enclosing root held validation state, so each parent rebuild lowered and rendered its
nested Workbench again. The correction retains that assertion and moves validation controls into
their own sibling Entity beneath a structural root. This uses existing selective placement
publication; it changes no renderer/cache policy and admits no locality or cost improvement.
The original failing source and logs remain separate from the corrected candidate.

The partitioned candidate passes focused CPU and current-route M4/Metal controls, but final
source review finds a synchronization defect in the immediate post-Closed assertion. Child
Entity creation resolves an App/Extension lifetime domain; it does not parent that owner to
the creating root. Window close therefore does not itself acknowledge controls-Task destruction.
The final journey separately awaits its fourth capture drop through the same bounded
lifecycle/executor polling, before releasing the last gate and retaining every exact assertion.
Earlier passing results remain bound to the version before this synchronization correction.

## Execution boundary

The fixture Dispatcher has a bounded main queue, monotonic deadlines, real Tokio background
work, coalesced notification and separate wrapper accounting. Gate waiter registration and
release share one mutex; wake and arbitrary destructor work occur outside it. Payload destruction
does not replace the managed executor drain receipt. Contained scheduling/wake failure is sticky
and cannot produce a clean result.

This first slice is test-only. It binds execution ports for its lifetime and manually services
runtime boundaries. Actual offscreen GPU submission/readback, when passed, remains distinct
from native OS surface or idle proxy-wake delivery. The ordinary native and destructive lifecycle
handlers still start without these execution ports. Their frozen binaries/protocols and old cost
observations are unchanged by this fixture's evidence. A separate prospective opt-in native
candidate does not certify those missing outcomes.

## Final bounded acceptance

| Parent-executed check | Outcome |
| --- | --- |
| Original locked resolution01 / compile07 | FAIL102 / FAIL101; no new test executes |
| Owner controls04/05 | 20 Entity Task / eight Tokio quiescence PASS |
| Original executed shared journey09 | Four Dispatcher PASS; journey FAIL on dense renders 7 versus 2 |
| Partitioned controls09c / hardware10 | Five CPU / one M4-Metal current-route PASS, before close synchronization |
| Earlier consumers11/12 / direct13 | 143/144 PASS; one required M4-Metal PASS, before close synchronization |
| Original strict lint14 | FAIL on unit-variant struct pattern; no warning suppression |
| Final synchronization controls16 | Five PASS |
| Final default17 / combined18 consumers | 143/144 PASS; 21/24 manual skips |
| Final current19 / direct20 required hardware | One PASS each; ten UI and seven independent literal readbacks per run |
| Final strict all-target combined lint21 / format22 | PASS |
| Layering23 / explicit Python3.14 repeat23b | Default Python lacks tomllib / PASS |
| Topology24 / own-base surface25 | PASS / PASS |
| Inherited workstream surface26 | Unchanged FAIL in 14 categories |

The successful GPU journeys use actual Apple M4/Metal, fixed bundled fonts, zero system-font
admission and disabled released-blob cache. Every authored frame has completed readback; status
glyphs, panel revision and visible dense content match the independently submitted literal scenes.
The unchanged dense crop remains byte-identical across validation. The original target acknowledges
release once, target and renderer drop once, and Text blobs reach zero before release. These finite
cleanup observations do not measure the complete allocator or GPU in-flight live set.

Final Codex review resolves both original oracle/publication findings and the later App-domain
close synchronization finding, with no new P0-P2 in the bounded final delta. Reviewers read source
and identities, not parent execution logs, and do not certify runtime PASS. All three final primary
hashes are checked against their reports; ten named Cargo/probe inputs retain source snapshots.
This is finite source evidence, not complete dependency/shader/binary provenance. Rust 1.92,
locked/offline after the minimal resolver update, one build job, disabled incremental and the shared
target are used. Only the named fret-ui test/dev debug-symbol setting is overridden. Hardware is
serial; ordinary affected suites use two test threads.

The [raw receipt](evidence/u26-managed-validation-2026-11-02/README.md) preserves each original
failure, review version, command, controlled environment and final source. No rule/checker/baseline,
toolchain package or production runtime/host implementation changes. The U15a admission proposal
and its separate uncommitted consumer candidate remain untouched. No release latency, complete
allocation/copy/live set, packaged authoring, U15a admission exception or U29 disposition follows.
