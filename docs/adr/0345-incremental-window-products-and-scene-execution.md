# ADR 0345: Incremental Window Products and Measured Scene Execution

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "partially-aligned",
  "vnext_contract_domains": [],
  "supersedes": [],
  "amends": ["0009", "0088", "0116", "0327", "0336", "0338", "0344"]
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Partially aligned

Date: 2026-10-29

Decision owner: the incremental work boundary between Window publication, retained UI products, scene assembly, and backend execution.
ADR 0344 continues to own visibility and placement identity; ADR 0336 owns code lifetime; ADR 0009 owns compositing order; ADR 0338 owns host/renderer target lifetime.
This decision changes implementation obligations without weakening those correctness guarantees.

## Context

At Fret `38fe6397f542007dced10b84077baed46f4dc6c1`, partial placement authoring can still copy and remount the unchanged Window shell.
Normal dispatch, layout, and paint repeat retained-field inventory checks, including placement ancestry traversal.
The new native lifecycle does not ingest the previous paint recording and submits a fresh flat scene.
The renderer has several caches, but authoritative chunk assembly only supports restricted resource-free streams.
These are source observations, not measured latency results.
See [the reassessment](../audits/rendering-architecture-reassessment-2026-10.md).

The local GPUI reference at `7f9a39a9c08373dcc62599906f8dc335d358d7c4` reuses selected View products but still assembles a complete Scene and writes whole instance streams.
Its overlap-aware batching demonstrates an alternative to adjacency-only batching, not a requirement for persistent GPU objects.
Fret needs an explicit cost model instead of treating cache count, zero flat input, or complete GPU incrementality as evidence of quality.

## Decision

### One logical publication, reusable physical products

The Window head remains the only visibility commit.
A candidate must describe a complete, coherent tree, interaction state, semantics, accessibility mapping, handlers, dependencies, and scene ownership before it becomes visible.
Logical completeness does not require copying, restamping, or remounting every unchanged physical element.

The target representation is a Window manifest over versioned, code-free product blocks owned by placement or kernel boundaries.
Unchanged blocks may be shared between old and candidate publications; changed blocks are prepared detached.
The implementation may use persistent maps, copy-on-write pages, or indexed block handles, but must select one after a bounded prototype and avoid a new general-purpose storage framework.
No new ordinary public noun is introduced.
A whole directory may be traversed at seal only within the frozen time/byte budget; moving full-window copying into handle arrays or reference maintenance does not satisfy locality by itself.

Sharing does not transfer executable authority:

- Current-head membership and exact owner/target generations authorize every input and completion.
- A block reused by a new publication cannot make an old queued event current.
- Shared references never retain patch-domain callbacks, typed values, vtables, or drop glue.
- Code-free block storage and backend resources remain alive until all candidate/current/in-flight uses retire; owning-code teardown still follows ADR 0336.
- Current, candidate, retired, and in-flight products have explicit memory budgets and backpressure; reference release and resource accounting are attributable and bounded; a shared block cannot silently keep an Entity or Extension executable.

Rejection before the head swap keeps the old head, interactions, dependencies, and invalidation retryable.
Postcommit faults use the existing explicit recovery path; no implementation may claim rollback of a published generation.
Unsupported sharing shapes initially use an explicit, counted full-Window rebuild, with a documented reason and cost budget.
That correctness path consumes the same authoring and scene semantics and is not a second public API.

Renderer resource retirement is an explicit operation separate from code-retention cleanup proof.
Dropping a kernel or its numeric resource IDs does not discharge renderer reference counts, and
the renderer's released-resource caches cannot collect abandoned positive references. The exact
Window owner supplies its renderer's borrowed `UiServices` during publication replacement and
close. After the head swap and all authenticated kernel/VirtualRow custody moves, it cleans every
resource still owned by the retired tree, including non-root nodes and deferred kernels, before
destroying code-bearing products, accepting retirement proof, or activating the new publication.
The complete-root and full rebuild paths consume the same cleanup operation. Precommit rejection
does not release or mutate source resources. Transferred kernels remain owned by the new current
product and are excluded from the retired tree's cleanup by the move itself.

A cleanup service panic has an unknown external disposition. Stop service cleanup, preserve the
failed product under forward-recovery custody, and request the existing sticky restart without
accepting successful retirement proof or rolling back the published head. An ambiguous release
must never be retried as ordinary cleanup. Ordinary `Drop` has no renderer-service authority and
cannot claim service-backed retirement. Backend UI release services must remain usable through
surface release/rebind until the owning UI products have been disposed; a surface acknowledgement
certifies target/raw-handle lifetime, not resource reference balancing. Rebind keeps the same
resource owner and does not reset a renderer to conceal missing releases.

### Physical-owner locality admission

The physical-locality path is a later private admission within the same publication protocol. Its
preparation must leave the installed source `UiTree`, `WindowFrame`, SlotMap bindings, Taffy
mapping, constraints, interaction state, caches, and renderer resources unchanged. A detached
mount that happens to be unreachable from a layer root still mutates those owners and is not a
transactional preparation path. The source physical owner remains in linear custody until the one
runtime head swap; a physical-reuse plan has no execution authority before post-swap installation.

The first admitted shape is limited to one ordinary placement with a fixed enclosing layout
boundary, an unchanged ordered physical Node/child sequence, and closed element kinds with exact
occurrence, binding, Window/scope, environment, and generation validation. Insertions, removals,
reorders, reparenting, overlays, VirtualList/scroll/managed owners, and ancestor reflow remain
counted full-detached fallback reasons until their own capacity, interaction, geometry, and
retirement proofs exist. Stable Node identity or equal records do not establish a geometry or
publication proof.

Numerical geometry need not be solved before the head swap. Installation invalidates the affected
nodes, ancestors, frame-derived indexes, interaction/hit-test/semantics products, and paint/layout
caches, then uses the existing layout entrypoint before a phase that requires fresh geometry. A
scratch Taffy graph, copied solved stamp, partial engine frame, or a setter returning `Option` is
not an installation receipt. Any future precommit geometry preparation must own its dirty kernels,
renderer-service cleanup, and abort custody independently.

After the swap, the physical owner, dirty payload, and displaced Node/kernel/frame/typed-state
fragment remain under one forward-recovery guard. The implementation must revalidate the complete
mapping before its first destructive write, keep clean resources out of retired-fragment cleanup,
and perform exhaustive attribution/retained-product proof over both source-referenced clean state
and staged state. A post-swap installation or resource failure keeps the new head and prevents
retirement proof and activation. A later ordinary layout fault follows the current-head phase
failure contract and cannot revoke already accepted retirement. Neither failure restores the old
head or retries an ambiguous release. This design boundary does not claim that physical locality
or its cost budget is implemented.

The first bounded implementation stages the dirty subtree and a synthetic scaffold in cold
independent storage, preserves effective parent typography, and projects a complete target frame
over the source physical NodeIds. It requires all nonsynthetic source and dirty descriptions to
be Shared, with exact occurrence-owned block/index pins and source child Arc identity. The target
has explicit installation/geometry gates and cannot independently claim a complete physical
inventory before installation; attribution composes the exact source, staged kernels, frame and
new handler plan. The full batch is revalidated before its first destructive move. It moves only
the actual Node/topology/layer/Taffy core into a fresh publication shell, replaces dirty kernels
and Node projections, and retires displaced kernels through the existing old-tree cleanup owner.
The fresh shell discards old gestures and derived snapshots while preparing exact new bindings
and programmatic focus. Ordinary layout must complete before geometry consumers enter. A newly
authored description that loses sharing eligibility must reject this optimization before consuming
the authored value, allowing the existing detached composition to use that same result once.

This admission retains full source/dirty/target and per-phase inventories, whole target directory
writes and ordinary layout/prepaint/paint work. Its explicit constructor and successful-installation
counters do not establish O(dirty) total work, complete live-memory/copy budgets or U27 completion.
The [implementation receipt](../workstreams/fret-vnext-architecture-refactor-v1/U27_PROGRESS_2026-10-31_PHYSICAL_OWNER.md)
records the accepted shape, regressions, preserved failures and remaining measurement obligations.

The first internal description-store migration uses indexed immutable placement blocks inside
the existing authoritative frame-record store, with an owned path for unsupported descriptions.
The [bounded block/page experiment](../workstreams/fret-vnext-architecture-refactor-v1/U27_PROGRESS_2026-10-30_STORAGE_EXPERIMENT.md)
motivates this narrow choice; it does not establish net cost or select a mutable-kernel
representation. The [single-action allocation profile](../workstreams/fret-vnext-architecture-refactor-v1/U27_PROGRESS_2026-10-30_LOCAL_UPDATE_HEAP.md)
keeps description, mutable-kernel and layout/scene costs separate. Grouping uses exact occurrence membership,
never Entity identity, keymap context, physical adjacency or a missing membership treated as the
Window root. Synthetic roots and ambiguous members retain owned storage. Tree-local references
must be excluded by the concrete admitted variant/field checks before a description enters a block.

A description pin owns immutable data only. It retains no old publication, tree, Entity, callback,
cleanup authority or resolved old-tree coordinate. Capture, new-tree mounting and phase consumers
must borrow that same payload rather than materializing another owned description. Mounted
inherited style is already effective data: reuse must preserve its exact enclosing context and
must not merge a captured refinement into that context again. New NodeIds, geometry, mutable
kernels, interaction state, child directories and backend resources keep their independent owners.
This migration alone does not satisfy physical-node locality or permit removing retained audits.

The first mutable-kernel slice extends only the preserved shared-description path of a partial
publication. An eligible source retains its unique installed kernel throughout candidate
preparation; its fresh target node holds an explicit identity-only Pending state instead of a
throwaway full kernel. Pending permits identity and code-free inventory, never execution or
behavior queries. Temporary source coordinates remain outside immutable blocks. Before commit,
the publication owner authenticates exact Window/scope/head, preserved occurrence and binding,
shared block/index identity, environment and source/target directories, prepares disjoint pairs,
and rejects every unplanned Pending. Immutable-description admission alone is insufficient:
the actual installed kernel must satisfy the closed kind, typed-local and resource predicates.

After head swap, the existing retirement seam moves the same unique kernel Box into its
prevalidated resource-free target, before source destruction or target phase admission. The
entire batch is rechecked before its first move. Candidate abort or precommit staleness cannot
move or release source resources; postcommit failure uses the existing execution fence and
forward recovery, retaining remaining source custody rather than rolling back. Fresh Node
geometry, layout products, topology, interaction bindings and handlers retain independent
owners; warmed text resources do not authorize old geometry or queued input. New tree/directory
construction, plan/reference maintenance, Pending coverage checks, Node inline growth and full
inventories remain attributable costs. This narrow handoff is not a complete physical-node,
automatic backend-resource cleanup, renderer-rebind or U27 locality proof.

Full audits classify every payload of each reachable immutable block, including payloads no longer
directly indexed by a current node. Directory entry counts and capacities are not retained payload
counts or heap bytes; block census, temporary pins, reference maintenance, construction and whole
block retirement remain attributable work. Owned-only mutation and virtual-row transfer paths must
reject a shared record before any destructive tree/frame mutation. A dirty View that first emits
an unsupported description keeps its already-authored owned result; it must not be rendered again
merely to switch the storage path. Known noncomposable preserved shapes retain the existing
pre-authoring full-root fallback and its accounting.

### Safety checks at mutation boundaries

The retained-code guarantee is unchanged.
Sealed constructors and mutations establish field classification, exact membership, and ownership invariants before publication.
Immutable reused blocks carry internal validation state bound to their version and relevant owner generations.
Invalidating mutations must invalidate that state before exposing a product.
Mutable kernel interaction state remains behind audited mutation APIs; validation cannot be a stale boolean on a mutable object.

Normal input/layout/paint must not repeat a whole-Window inventory merely to re-prove an unchanged product.
Before removing an existing scan, the owning change must enumerate every mutation/ingress route and prove the replacement rejects forged membership, cycles, stale owners, and postcommit corruption.
Use compiler-enforced private construction plus focused runtime tests; do not implement a Rust parser or provenance inference engine in Python.
Full audits remain available in debug/diagnostics and at destructive lifecycle boundaries where the census requires them.
Extension teardown, Window close, recovery, and any future code patch retain their full proof obligations.

The first maintained proof is limited to immutable Frame data classification. A private Frame
owner keeps the actual data and owned seal together; every raw mutable borrow revokes the seal
before exposing fields, including borrows that make no write. Default and raw-data reconstruction
are unproven. Checked sealing admits captured immutable environment, one exact synthetic Owned
scaffold and otherwise the currently closed Shared descriptions, auditing all retained block tails
and the original legacy-binding/static-pointer/code-free predicates. Other Owned and internally
mutable scroll/virtual shapes continue their original full audit. A temporary exact-owner borrow
may replace only those three Frame predicates in the separately named ordinary phase path; it is
not a transferable authority or an entire-product proof. Default inventories and every existing
construction, attribution, lifecycle and recovery obligation remain full. Constructor validation,
actual proof uses and real fallback scans must be charged separately. This does not remove tree,
element-state or catalog scans, whole target directories, or the remaining U27 cost obligations.

A subsequent ordinary-phase element-state admission may omit only the six closed-data catalog
walks: environment revision/change keys, timer target IDs, node identity records, element-root
bounds, and owned canonical key identities. Their concrete schemas contain only owned data and
runtime-issued/numeric coordinates; this classification is not timer authority, live-node
membership, key equality or Resource freshness. The owner names every retained field and checks
the exact container and leaf representations. Changing a leaf representation reopens admission.
No remembered audit result, mutation epoch or validity boolean is introduced. Every opaque typed
store, legacy observation map, shared ScrollHandle borrow check and remaining state/cache product
keeps its live predicate and short-circuit order. Full construction, diagnostic and destructive
inventories retain the original catalog walks. Ordinary owner calls and actual full-oracle entry
visits are counted separately; this does not certify the mutable tree or all element state.

The later [NodeStore cost experiment](../workstreams/fret-vnext-architecture-refactor-v1/U27_PROGRESS_2026-10-31_NODE_STORE_EXPERIMENT.md)
does not adopt its maintained mutable-node summary. Eliminating reached node visits in an
instrumented query is insufficient when mutation, retirement, storage and full-cycle costs do
not show stable net benefit. Production retains the current node storage and full node oracles;
this bounded prototype disposition neither relaxes U27's target nor closes U29.

That immutable classification does not validate retained layout measurements. The bounded plain
`Word` / `Clip` / `Start` Text path without ink padding may retain Taffy measurements only with
an input fingerprint attached to that exact Taffy node's cache lifetime. The key includes resolved
text and inherited style, captured environment/font identity, and scale. Changed or missing inputs
invalidate the actual measured node and its solved ancestors before reuse. Independent UI
measurement must not overwrite this association. Unkeyed measured-node invalidation revokes
the association before any refill, and active interactive resize retains unkeyed revalidation
because its effective wrap-width normalization can differ. Width and known/available constraints remain
the solver's responsibility; explicit layout invalidation, resize invalidation, paint-height repair,
unsupported text modes and unproven/legacy frames retain their existing paths. This is a content
cache key, not geometry or publication authority. Unsignaled renderer metric/font changes have
no generation query in `TextService` and are not certified by this admission.

Default kernel environment reads must also satisfy these obligations. A process-unique numeric
legacy observation ID does not establish the referenced provider's owner/generation or preserve
its invalidation route. If ordinary Theme/font reads make a publication incomplete, migrate that
environment through the scoped/kernel contract before claiming a representative selective path;
never clear the dependency merely to admit sharing. Keep the full-root correctness path until
the replacement's reads, absence, replacement/removal and global invalidation are proven.

The kernel environment uses the ordinary Runtime-provided `Resource<Theme>` and
`Resource<TextFontStackKey>` declarations, with nearest-provider resolution at App, Workspace,
and Window scope. An absent provider selects the framework default and records absence; the
default must not silently read a legacy Application global. A published capture owns immutable
Theme/font data, the request scope, and the exact Resource dependencies. It retains no typed
observation, callback, or runtime weak reference. Theme's nested payload must be exhaustively
classified as closed data before that capture is admitted as a retained product.
Font feature/axis labels satisfy their data-ownership rule at the portable `TextFontTag` value
boundary defined by ADR 0336, so Theme capture need not maintain a second normalization policy.

Declaring these Resources or comparing their dependencies is not the invalidation cutover.
Every applicable View/publication must subscribe through the existing Resource graph, and all
authoring, measure/layout, prepaint/paint, and text/cache reads must consume the same captured
environment. Replacement with equal Theme revision or font key still changes Resource identity;
cache validation must include the effective scoped Resource generation/revision where needed.
Reject stale captures before publication or presentation execution without losing the retryable
invalidation; input snapshot semantics are specified below.
Legacy reads and their conservative fallback remain until this complete owner path is proven.

The published builder installs one environment before mounting and carries that same value through
full-root authoring, placement patches, shell composition, and the retained frame. Every ordinary
View attempt records both optional dependencies, including absence, against its exact placement.
A placement patch cannot recapture a different environment at composition time. Mount validation
and current-product phase entry reject stale or wrong-Window captures before exposing the candidate
or invoking presentation layout, prepaint, paint or render code. Input dispatch and its explicit
input-geometry layout are the deliberate snapshot exception:
coalesced input already admitted against the current immutable product may finish against that
capture after an earlier event changes a Resource. The following publication boundary must consume
the queued invalidation before layout/paint; otherwise strict dispatch rejection would strand the
event ahead of the fixed Input-before-Publication frame order. Wrong scope and runtime/recovery
failures still reject dispatch. Stale phase rejection preserves the old head and retryable
invalidation; it does not by itself authorize recovery or stale rendering. Legacy retained callers
continue to observe their globals; removing published reads does not authorize clearing existing
observation indexes.

An already-authorized conditional reconstruction uses the draft's existing admission to read
Runtime-provided environment values while ordinary dispatch remains closed. This trusted owner
bridge checks Application affinity, exact pending draft/Window, cleanup barrier and admission
before and after reading; ordinary Resource APIs retain their closing checks. Runtime provider
identity alone does not prove arbitrary typed payloads, reader closures or returned values
code-free. Only independently classified environment data enters a published capture. Pending
draft validation does not guarantee that the expected head can still commit, and reader side
effects have no rollback guarantee. This bridge neither issues reconstruction authority nor enables
the deferred in-process profile.

Paint/prepaint product validation compares the complete scoped dependency identity. Existing text
and legacy View content caches continue to use fingerprints that incorporate this identity; a hash
fingerprint is not an exact generational capability. VirtualList row transfer and extent/range seed
adoption require an equal source environment, independently of matching numeric Theme/font values
or extent revisions. Receiver command history remains placement-owned across an environment change
as specified by ADR 0343. The representation cost of storing complete dependency keys and the
physical work saved by admission require measurement; correctness of this cutover is not U27
locality or a performance result.

### Separate invalidation from presentation

State/dependency changes invalidate the affected authoring, layout, interaction, or scene products.
An OS presentation request alone does not imply rerunning View authoring or painting.
The host requests a frame/presentation through `fret-render`; it does not select a flat-versus-chunk policy.
The UI/frame owner retains previous products, provides scene fragments and their dependencies, and retires them after the renderer contract permits it.

Cache keys include the inputs actually baked into a product: layout constraints, transforms, effective clips, scale/text quality, output encoding, and referenced resource generations as applicable.
Device/atlas replacement invalidates every affected reference before reuse.
An unrelated image registration must not invalidate a resource-free fragment merely because a global registry generation changed.
Window, surface binding, and device generations must prevent cross-window/cross-device aliasing.

### One scene semantics, explicit composition boundaries

The logical input is an ordered composition of immutable scene fragments and explicit clip, transform, opacity, and effect scopes.
Text, images, quads, paths, and embedded viewports may coexist in one input.
A complete ordered directory covers background, interleaved parent/child paint, overlays, cursors, and external viewports; View placements and scene fragments need not correspond one-to-one.
A cache-ineligible operation is encoded normally through this same pipeline; only an unsupported rendering semantic is rejected.
Closed fragments declare the resource and scope dependencies needed for independent reuse; inherited scopes are represented explicitly rather than rediscovered by scanning unrelated subtrees.
Public `Scene` APIs and internal encodings may change without a compatibility facade.

The renderer lowers that input to compact typed primitive streams and a batch schedule.
Simple UI needs no generalized effect traversal beyond identifying its composition boundaries.
Paths and effects may expand into ordered local passes using the existing RenderPlan/pool machinery where it remains useful.
Do not introduce a general DAG scheduler until a measured workload requires it.

Flat assembly is a legitimate internal strategy when measured to be cheaper.
The migration-only `FlatCompat` API/policy must disappear, but renaming it is not success: the final host contract, resource lifetime, mixed-content correctness, and cost gates must pass.
Likewise, demanding chunk-native GPU residency for every supported effect is not a release gate.

The first authoritative mixed-input route may replay individually closed manifest entries into
one internal compact scene, retaining directory order, entry origins and resource indices.
That scene is derived solely from the manifest; an optional diagnostic scene supplies no content
or execution authority. Ineligibility for cached fragment payloads does not relabel this input
as `FlatCompat`. Resource availability and structural/finite-data admission precede preparation
and warm-cache lookup. Validate actual shared target, scissor and mask-exclusion stack domains
rather than imposing a new global LIFO on independently supported effect and ordinary-clip scopes.
An unavailable required SVG raster rejects before encoding/returned commands, even though earlier
preparation may already have occurred. This is not transactional rollback or complete resource
lifetime/producer synchronization. Retain the admitted resource-free payload route and charge
full replay, validation, preparation and upload costs; a correctness cutover is not net-cost proof.

The native lifecycle consumes the complete manifest returned by the lifecycle UI paint owner,
without selecting an input policy or retaining a parallel diagnostic scene. The initial native
directory may contain one independently closed chunk for the entire Window, including base
chrome, interleaved children and overlays. This is a full-frame assembly strategy, not fragment
locality or native presentation acceptance. Consuming the temporary recording avoids extra
intermediate vector clones. The sole immutable chunk may retain those recorded buffers through
one private shared owner when ops are nonempty and both buffers independently satisfy a checked
capacity bound of at most twice their own length; a zero-length stream requires zero capacity.
Otherwise both buffers use the compact slice conversion, with no implicit per-freeze shrink or
unbounded retention of swapped/reserved storage. Supplied shared-slice inputs preserve their
existing payload ownership. All admissions use the same final-content fingerprint, resource
closure and replay semantics. Default and consuming an empty recording retain their respective
existing closure behavior.

Actual retained capacity, spare, shared control storage and enclosing entry footprint remain
costs even when a length-sized destination allocation is avoided. Complete fingerprints/resource
closure scans, directory construction and renderer replay also remain real work. Scene assembly
is measured separately from UI paint; logical op/index payload, new Arc-slice payload, actual
recorded capacities and completed compact conversions have separate meanings. Count the conversion
before an empty output is discarded or later feedback fails. None of these shallow referenced
quantities establishes unique current/candidate/in-flight/cache storage, machine-copy traffic,
renderer retirement or GPU completion. The relative capacity bound does not replace the absolute
publication/live-set or queue budgets. Observation versions advance with this cost boundary;
historical measurements retain their original scope.

A default-off diagnostic may count the unique Recorded payload family at construction and after
both Vec fields are destroyed by its final strong owner. Cloning a chunk or manifest does not
create another payload. Such multi-counter snapshots require caller-established quiescence; they
are neither a concurrent census nor exclusive publication-role or peak memory. Keep diagnostic
guard storage and accounting operations absent from the feature-disabled payload. Destruction of
the two buffers does not certify Arc control-block, closure, resource or GPU retirement.

### Preserve visible order, allow proven equivalent batching

ADR 0009 is amended to permit non-adjacent scheduling only inside a region where equivalence is established.
Ordinary source-over primitives with conservative device-space coverage may be grouped when crossing them cannot change any affected pixel.
Bounds must include antialiasing, strokes, shadows, transforms, and sampling footprints; uncertain bounds preserve source order.
All overlapping dependencies remain ordered, including translucent and equal-order cases.

Backdrop reads, effect/composite scopes, non-source-over blending, unknown custom operations, and external producer synchronization are barriers unless a specific dependency proof permits otherwise.
Clips and masks are part of effective state and resource dependencies.
No material sort may cross an unproven dependency, and GPUI's special non-overlapping paint-layer contract is not assumed for Fret layers.

The batch key describes actual GPU binding state.
Per-instance paint/color/geometry differences should not split draws where the shader already supports them.
Coverage culling and effective clipping are distinct: reducing overdraw with a tight per-label scissor is a measured tradeoff, not a semantic requirement to split every label.
Fallback ordering stays available as a differential pixel oracle during migration, not as a shipped parallel authoring model.

### Measure total work before adding GPU residency

The temporary default-off direct compact reference uses the same renderer and primitive encoder,
with a fresh-only fixed configuration that bypasses fragment and whole-frame scene encoding
caches, their maintenance, and payload alignment. It reuses unkeyed scratch and full uploads while
retaining resource validation/preparation and resource caches. The bypass also applies to literal
FlatCompat differential inputs so an oracle frame cannot populate scene caches; input labels and
manifest authority remain unchanged. This does not admit that migration input as a final host
policy. The [prospective U28 contract](../workstreams/fret-vnext-architecture-refactor-v1/U28_DIRECT_COMPACT_REFERENCE_CONTRACT_2026-11-02.md)
defines the limited configuration, actual call-boundary observations, hardware oracles, and
separate release-comparison gates. Adding the reference does not select a production strategy.

CPU product reuse and GPU resource residency are separate decisions.
The first implementation may upload complete compact instance streams on an actual rendered frame.
Persistent geometry allocation, partial uploads, and more elaborate cache layers require evidence that their net CPU, GPU, memory, and maintenance costs improve the agreed workloads.
Whole-stream upload is reported explicitly; it is never mislabeled as incremental.

Measurements separate authoring, publication preparation, validation, layout/prepaint, scene assembly, resource preparation, batch/plan construction, upload, submission, and presentation.
Counters record visited/cloned/remounted elements, validated records, replayed/encoded primitives, allocated/copied/uploaded bytes, draw/bind changes, and live/retained resources.
GPU execution and input-to-display claims require appropriate timestamps or external measurement; CPU submit duration is not GPU duration.
The product checkpoint requires an observed GPU-completion/presentation boundary with frozen latency and missed-deadline limits; absent required measurements are unverified, not a pass.
Physical scanout claims remain distinct from GPU completion and host presentation acknowledgement.

## Alternatives and tradeoffs

| Alternative | Decision |
| --- | --- |
| Preserve the existing physical publication and add caches around each full scan | Rejected: cannot establish local update cost and compounds invalidation machinery. |
| Rebuild a compact full frame with GPUI-style batching | Keep as the simple benchmark and a valid assembly strategy; it does not justify whole-Window remounting or repeated safety scans. |
| Reuse code-free CPU blocks, then assemble one measured batch stream | Selected target: retains atomic visibility while isolating expensive authoring/publication work. |
| Persist every primitive and effect in GPU storage | Deferred until measured; relocation, eviction, device recovery, and mixed-resource ownership are substantial costs. |
| Replace wgpu or copy GPUI wholesale | Not justified by the observed CPU/dataflow costs; retain a backend-neutral seam for future evidence. |

## Acceptance and implementation boundary

The active plan's U26 freezes the workload and measurement protocol before tuning.
U27 proves publication/mutation locality and safe product reuse.
U28 proves equivalent batching and common mixed-scene execution; U18 integrates scene/resource ownership and removes the legacy input policy.
All are new obligations, not outcomes implied by older U9c/U12 completion audits.

Required adversarial cases include stale events after shared-block reuse, candidate abort, nested modal/focus state, resource eviction, device replacement, two Windows sharing resources, overlapping translucent primitives, backdrop/effect barriers, transformed/antialiased edges, and text with distinct paints and clips.
Scaling tests hold the changed visible region constant while increasing untouched mounted content; virtualization tests separately hold visible rows constant while increasing logical data.
Neither suite demands sublinear work for genuinely global reflow, resize, theme changes, or an actual whole-scene GPU draw.

This ADR accepts the target and contract amendments only.
No implementation, latency improvement, or GPUI performance parity is claimed by its acceptance.
