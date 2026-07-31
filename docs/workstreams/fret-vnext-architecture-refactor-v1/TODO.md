# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-07-31

Plan: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`

This is the sole mutable unit checklist. A unit is complete only when every applicable acceptance
scenario and Verification Contract gate in the plan has an observed result in
`EVIDENCE_AND_GATES.md`.

## Unit status

- [x] **U1 - Freeze vNext contracts and active truth**
- [x] **U2 - Lock baselines, package roles, and migration gates**
- [x] **U3 - Establish concrete runtime and epoch ownership**
- [x] **U4 - Implement scoped Resources**
- [x] **U5 - Implement transactional Extensions**
- [x] **U6 - Make Task and Subscription quiescent**
- [x] **U7 - Remove UiHost propagation and merge UI integration**
- [ ] **U8 - Land the sole View/RenderOnce/IntoElement path** (partial)
- [ ] **U9 - Make retained products code-free and scan-free** (partial)
- [ ] **U25 - Produce trustworthy patch manifests**
- [ ] **U10 - Add the runtime patch coordinator**
- [ ] **U12 - Establish the backend-neutral render contract**
- [ ] **U13 - Establish the native host**
- [ ] **U11 - Isolate Subsecond and supervise native restart**
- [ ] **U18 - Close normal FlatCompat by render class**
- [ ] **U19 - Establish the web host and full-reload truth**
- [ ] **U14 - Establish headless, primitives, and recipe owners**
- [ ] **U15 - Recompose facade, defaults, diagnostics, and startup**
- [ ] **U24 - Run packaged cold-author and Extension preflight**
- [ ] **U16 - Migrate shared component and recipe consumers**
- [ ] **U21 - Migrate domain ecosystem waves**
- [ ] **U22 - Migrate apps, scaffolds, gallery, and current docs**
- [ ] **U20 - Delete the old host stack and aggregate dependents**
- [ ] **U23 - Delete the old API generation and remaining crates**
- [ ] **U17 - Publish coherent vNext V1 and hand off external validation**

## Current execution

U8 has the production Entity/View/RenderOnce/IntoElement path, scoped authoring contexts, atomic
Window publication, exact placement identity, owner-bound work, and production-backed compile
fixtures. It remains open for its own required-missing Resource recovery, complete publication
products, and compiler-backed authoring/lowering gates. Packaged cold-author judgment belongs to
U24; complete hosts, consumer migration, and old-facade deletion belong to their later units and do
not block U8 closure. Do not close U8 by adding a second prelude, feature-gated vNext facade, or
old-to-new forwarding layer.

U9 has sealed concrete stores for framework kernel state, and the retained virtual-list host no
longer uses generic `Any` or `TypeId` dispatch. Legacy `ElementContext` provider values have also
left retained element state: they now exist only for the lexical callback extent as counted
`FrameLocal` carriers, unregister after successful destruction, and leave a poisoned census
blocker plus supervised-restart request if destruction panics. Framework erasure in that active
frame is permitted by ADR 0336; it is not another retained state store. One
`FrameCodeCarrier<T>` owns the provider value and lease, so sibling UI code cannot substitute a
payload or finish through an unrelated `Application`. It intentionally avoids strongly retaining
the full runtime, which would permit retained cycles and relocate shutdown into carrier drop.
Live-runtime destructor, unregister, and owner-reaper failures are isolated and preserve first-fault
restart arbitration; terminal completion after runtime teardown stays bound to the original ledger.
The broader `RuntimeInner::drop_carrier_value` helper still lets an `ActiveExecution` lease run the
owner reaper while a captured value-destructor panic is live. The provider/frame path no longer
uses that helper, but U9 must give Entity, Resource, handler, and other carrier teardown the same
explicit no-reap unregister and first-fault arbitration before final epoch-zero closure.

Stateful and stateless authoring now share publication-owned handler reachability. Runtime
membership is a sealed `WindowRoot | Placement` enum; root handlers use runtime-root code origin,
install inactive, become reachable only with the current Window head, and retire through the same
census and panic-isolated cleanup as Entity listeners. Typed Pressable activation exercises this
path through `ComponentCx::listener`. The legacy `UiTree` event dispatcher and its
callback hooks have not migrated yet. `ActionCx` construction also still crosses a doc-hidden
sibling bridge that exposes `Application` inside `fret-ui`; replace it with sealed runtime action
ports before claiming the final capability boundary. This is not the final callback-state deletion
slice.

The current code contains exactly these two known debts:

- `crates/fret-ui/src/elements/runtime.rs:WindowElementState.next_state`
- `crates/fret-ui/src/elements/runtime.rs:WindowElementState.rendered_state`

These fields currently mix persistent user state, callback registration, and framework mechanism
state. Split those responsibilities into their final owners before deleting the generic maps:

- persistent application state belongs to `Entity<View>` or an exact Resource;
- event and action code belongs to owner/epoch-aware handler bindings with publication membership;
- advanced element values and phase carriers are frame-local;
- code-free framework state belongs to sealed concrete stores.

The former retention parser, generic/universal inventories, policy ledger, and synthetic parser
tests are deleted. `tools/check_u9_retained_state_debt.py` only enforces a shrinking
`LegacyTypedValue` occurrence budget in `runtime.rs` and absence from other `fret-ui` source files;
it recognizes no fields or enclosing owner and proves no Rust semantics or safety. Delete it
atomically when the type and its legacy consumers reach zero.

Authoring evidence is also compiler-owned now. `tools/test_vnext_authoring.py` keeps a compact
rustc compile matrix for independent capability and lifetime categories, while the facade-only
fixture compiles the real stateless, stateful-child, Resource, and owned-work journeys. The former
source-string pseudo-proofs, automated GPUI ceremony parser, examples/IMUI source snapshots, and
unowned one-shot gates are deleted. U24 must obtain cold-author and GPUI ergonomics evidence from
packaged public artifacts and human/external evaluation rather than another source analyzer.

Registry publication is frozen. The transitional 0.1 package graph has no automated release or
release-PR workflow, and CI receives no registry credential. `release-plz.toml` remains a migration
inventory until U17 atomically replaces it with the final package disposition, exact wave, registry
ledger, and registry-only consumer proof.

The legacy public and maintainer `new` commands and their embedded 0.1 templates are deleted. U22
must create the scaffold from the final startup-to-root contract and external compile fixture; it
must not restore the deleted template corpus or expose a placeholder command.

Default docs and skills are also closed against the removed scaffold and frozen authoring APIs.
The old app-builder recipes and architecture notes were deleted rather than maintained as a second
doctrine; specialized component-alignment skills may inspect legacy code only to extract behavior
into the U14 owners.

## Next actions

1. Complete U9 by moving real pointer dispatch to current-publication handlers, deleting legacy
   callback hooks and both generic state maps, replacing the retained virtual-list callback/
   mini-reconcile path with placement-owned rendering, and unifying general carrier teardown on
   no-reap unregister plus first-fault panic arbitration. Do not wrap the old containers in leases.
2. Close the remaining owner/state gaps in the same wave: placement-owned provider carriers,
   symmetric sealed cache membership, host-owned keep-alive membership, and a code-free interaction
   snapshot applied only during atomic candidate commit.
3. Add required-missing Resource interest/retry, a single-use runtime-private Resource batch, and
   production Extension Subscription activation without replacing a valid Window head on failure.
4. Finish the remaining U8 publication and compiler-backed authoring evidence, then continue
   through U25/U10 without beginning broad ecosystem migration early. Keep packaged cold-author and
   GPUI ceremony judgment in U24 after U15 freezes the complete startup/facade corpus.
5. Keep plot, chart, AI, and other deferred ecosystem redesign out of the critical path unless a
   core owner migration requires a minimal compile fix.

## Working rules

- One public doctrine: the 12 vNext nouns from ADR 0334. No compatibility product is published.
- One owner per hard contract. Update its ADR and concise alignment row with implementation changes.
- One machine source per volatile inventory. Narrative docs link to it instead of copying counts.
- Each migration wave deletes the old path when its consumers reach zero.
- Manifestless workstreams are archival and may be reduced to a self-contained closeout or deleted
  when Git or immutable Wiki memory already preserves the redundant execution history.
