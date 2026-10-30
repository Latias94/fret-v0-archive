# U27: Explicit renderer-service retirement

Status: This resource-retirement slice is implemented and validated with the disclosed wider-batch
failures below; U27 remains open.

Baseline: `7dacde702440625a339df9917f3b123b2be17e7a`.

## Finding and ownership change

The [kernel-custody slice](U27_PROGRESS_2026-10-30_KERNEL_CUSTODY.md) preserves selected warm
kernels without acquiring new renderer references. The separate resource intake identified an
older gap: replacing a publication dropped unselected dirty kernels without calling UiServices
cleanup. Dropping numeric IDs does not discharge TextSystem reference counts. Its released-entry
LRU only bounds entries already released; same-key acquisitions can accumulate hidden reference
imbalance, while distinct keys can retain additional blobs. Surface rebind preserves the renderer.

The real partial-commit owner regression now also requires old dirty text to be released. Old
production fails at that assertion (nextest exit 100), after its original kernel identity checks.
The current implementation borrows the exact Window target's renderer services during republication
and lifecycle close. Partial, complete-root and full replacement clean the old tree after kernel
and VirtualRow custody moves, before code-bearing destruction, retirement proof and activation.
Moved kernels are absent from old slots. All allocated node slots and deferred kernels are visited,
including unattached owners and separate layers, without another topology walk or phase execution.

Code-retention proof and renderer reference balancing remain distinct. A service may complete a
release and then panic. The consuming cleanup wrapper stops service calls, quarantines remaining
product custody, fails the exact retention receipt and enters existing forward recovery. It never
returns a successful retirement proof, rolls back a committed head or retries an ambiguous release.
The lifecycle close plan has a permanent resource-failure state, checked before further polling.

The hidden legacy publish/close/shutdown and Extension epoch owner also require borrowed services;
there is no no-service compatibility path. Their unsafe owner seam requires a shared namespace for
an all-Window operation. Native lifecycle republication/close instead uses the exact per-target
backend. This does not implement a general cross-renderer batch service router. ADR 0338 now states
that resource services remain valid through surface release/rebind until UI disposal. ADR 0345
separates that obligation from surface acknowledgement and code-retention proof.

## Shutdown retry correction

Independent review found a failure in the first implementation: runtime shutdown could remove its
Window directory before service cleanup. If cleanup then failed, a second shutdown could see zero
runtime scopes and return successful completion while another UI product remained unprocessed.
An actual two-warm-Window regression fails with exactly that zero-window/zero-retirement status.

The legacy owner now saves the exact failed Window/publication coordinate. Close/shutdown cleanup
failure installs that permanent state; shutdown checks it before enumerating runtime scopes or
accessing services. The regression requires repeated failure, unchanged release calls, retained
unprocessed product/authority and the exact first restart reason. This is forward recovery rather
than a retryable partial cleanup protocol.

## Verification

The first owner build found two missed epoch-test shutdown service arguments; both are corrected
and the original diagnostics are retained. The dirty-text regression changes from runtime red to
green. A later focused run passes 25 local/custody cases, including all-slot/deferred cleanup,
source abort/staleness, warm-kernel transfer, release-completed-before-panic fencing, full replacement
and explicit close without manual resource cleanup, and the two-Window shutdown correction.

The resource-service amendment edge initially fails the frozen ADR graph expectation. Updating its
one explicit ADR 0345→0338 edge makes the graph pass, and all 19 existing checker unit tests pass.
No parser, generalized resource registry, scene reachability collector or renderer reset is added.

An actual-adapter owner probe now passes on Apple M4 / Metal, with system fonts and the
released-entry blob cache disabled before startup. Two real owner slots demonstrably share one
TextBlobId, while a third uses four distinct text revisions. Before every new product executes,
old blob entries are zero; after explicit close they are again zero while Renderer remains alive.
This catches same-key reference imbalance as well as distinct-key leakage. Fixed bundled fonts
are used; required adapter acquisition cannot early-return as a pass. This is real Renderer
resource-service evidence, without GPU frame submission, presentation, native-surface or rebind
execution. The lifecycle close repeated-poll, affected caller/feature and strict-lint results are
recorded below.

Ordinary abandoned Drop and ambiguous recovery do not gain service-backed cleanup authority.
Precommit candidates remain cold in production; manually warmed detached test candidates still
need explicit disposal. Physical Node/topology locality, maintained mutation proof, complete U26
costs, accepted S2/package isolation, U28/U18a/U24a and U29 disposition remain open.

The same-plan lifecycle close fault test now passes together with all eight publication custody
cases. It enters the real lifecycle lexical authority through a one-shot test-port hook, warms the
current Text, prepares one exact retirement plan, and polls that same plan twice. The first release
really completes before panic; the second typed failure performs no additional release, marks no
successful UI disposal and releases no target. A completion bit set only after all assertions
prevents lifecycle panic-catching from hiding a failed test. Fault custody remains deliberately
retained; renderer/target final destruction is not claimed by this case.

The affected UI all-target selections pass 1,716 tests without diagnostics and 1,725 with diagnostics.
Both exclude the two 20,000-node deep-stack cases already passed in the immediately preceding
kernel slice, plus the preexisting manual case. They are selected passes, not unfiltered reruns.
All integration-test binaries affected by the new service signatures are included. The first
close-test module-path attempts failed before execution and are retained; conventional nested
module layout resolves the compiler/formatter path consistently.

Strict all-target UI Clippy passes without/with diagnostics. Its initial two `err().expect()`
findings in the new lifecycle test are corrected to `expect_err()` without changing the rejection
assertions. Independent design review's shutdown finding is retained alongside a focused follow-up
that confirms the failure latch is checked before scope enumeration/service access and preserves
the exact first coordinate. Independent owner-test review accepts the bounded renderer and
same-plan close proof scopes; it does not upgrade them to surface/GPU/rebind execution.

A second actual-adapter test now drives the unchanged three-row Workbench through the real native
lifecycle port and frame driver: startup, child creation, local update and two root/global updates.
Only surface creation/render/present hooks are injected; every UI service borrow uses the same
real WgpuBackend/Renderer. Apple M4 / Metal records `(Text ops, distinct IDs, live blobs)` as
`(7,5,5), (8,6,6), (8,6,6), (8,6,6), (8,6,6)`. At close, warm blobs are positive when surface
release begins; native UI retirement borrows those services once after release starts, then blob
entries are zero before release acknowledgement while the renderer is still alive. Close and
explicit final exit pass. This is native service wiring and actual renderer reference evidence,
not OS surface creation, GPU submission/completion/presentation, rebind or a U26 GPU gate.

The wider facade/primitives/shadcn/native-host/default-probe run executes 2,139 tests: 2,136 pass,
three shadcn surface-policy cases fail and five manual cases are skipped. The failures are static
README expectations. Their assertion source, README, lib and app inputs are byte-identical to the
resource baseline, which is retained; this is unchanged-input evidence, not an independently
executed historical full Cargo run. The original failures remain visible. No teaching content or
policy assertion is restored/weakened merely to make this resource slice green. Earlier consumer
compile attempts exposed two public TestPort and one application-test service arguments; all use
their existing same-namespace test services after correction.

The optional heap-probe selection passes 15 tests with five manual cases skipped. Strict all-target
Clippy also passes for the facade, primitives, shadcn, native host, render contract and heap-enabled
probe. The wasm host test target compiles for `wasm32-unknown-unknown`; this is not browser execution.
Final affected-package format checking, whitespace, ADR graph, layering, vNext topology and
workstream checks pass. Formatting does not introduce another behavior change, so the already
completed broad suites are not repeated. The [evidence receipt](evidence/u27-resource-retirement-2026-10-31/README.md)
and its hash manifest retain commands, failures, corrected sources and independent reviews.
