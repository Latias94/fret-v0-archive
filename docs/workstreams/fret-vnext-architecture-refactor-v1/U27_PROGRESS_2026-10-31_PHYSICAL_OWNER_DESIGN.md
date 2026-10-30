# U27 physical owner and topology locality design

Status: Design intake and contract boundary only; no implementation or execution result. U27,
U26, and U29 remain open.

Baseline: `bf22903725630e40af3070cfe000b0f653873312` (`fix(ui): retire renderer resources during
publication handoff`).

## Decision boundary

The current detached publication path is correct because it keeps the source tree, frame, Taffy
engine, interaction state, and renderer-owned resources untouched until the Window head swap. A
same-tree detached mount is not an equivalent preparation mechanism. `UiTree` mutations enter the
SlotMap, live indexes, invalidation counters, view-boundary state, frame directories, and Taffy
state even when the new nodes are not reachable from a layer root. Layout and measurement also
write node geometry, caches, observations, engine generations, and may acquire renderer resources.
Restoring a child vector or a rectangle cannot roll those effects back.

The first physical-locality implementation therefore uses a private move-only physical-owner
handoff. Its preparation phase may own dirty payloads and a source-authenticated plan, but it does
not modify installed source nodes, frame directories, Taffy mappings, constraints, interaction
state, or source resources. The source physical owner remains in linear custody until the existing
runtime head swap. A target plan is not executable publication authority before installation.

The first admitted shape is deliberately narrow:

- one ordinary placement with a fixed enclosing layout boundary;
- the source and target have the same ordered physical Node and child sequence at that boundary;
- closed element kinds and exact occurrence/binding/environment identity;
- no insertion, removal, reorder, reparenting, overlay, VirtualList, scroll owner, managed owner,
  or ancestor reflow in the first physical-reuse path.

Other shapes retain the existing counted full-detached fallback. Stable topology by itself is not a
geometry proof and a numeric NodeId is not publication authority.

## Geometry and commit order

The existing contract requires a coherent logical candidate before publication, but it does not
require numerical layout to be solved before the head swap. Detached mount currently creates dirty
geometry; the native frame order runs publication before layout and paint. The physical path must
invalidate dirty nodes and affected ancestors during installation, then use the existing layout
entrypoint to produce fresh geometry before any phase that requires it. It must never copy or
fabricate solved stamps from a scratch tree, run a partial Taffy frame that can delete clean
mapping, or treat an `Option` result from a Taffy setter as an installation receipt.

The commit sequence remains:

1. Read the source and prepare independent dirty payloads, exact occurrence mappings, frame/index
   facts, handler dispositions, interaction cancellation or fallback, environment and stale keys.
2. Revalidate the complete plan while the source remains in linear custody.
3. Publish the one runtime Window head.
4. Move the unique physical owner and install the authenticated dirty payload and topology plan.
5. Invalidate the affected geometry, dispatch, hit-test, semantics, paint, and interaction caches;
   keep geometry-dependent consumption gated.
6. Partition the displaced dirty Node/kernel/frame/typed-state custody into an exact retired
   fragment. Release its renderer resources through the exact Window services, then accept the
   existing retirement proof and activate the new publication.
7. Run the ordinary post-publication layout entrypoint before a phase that requires fresh geometry.

Any post-swap installation or resource failure keeps the new head, retains forward recovery
custody, and prevents retirement acceptance and activation. A later ordinary layout fault follows
the current-head phase failure contract; it cannot retroactively revoke completed retirement.
Neither failure restores the old head or retries an ambiguous resource release. The whole-tree
cleanup path remains for a whole owner; it cannot be used to clean a retired fragment after clean
resources have moved into the new owner.

## Required proof before implementation admission

The implementation must provide one private, move-only plan with these facts:

- exact Window, scope, source head, target publication, environment, scale, boundary and binding
  generations;
- one-to-one dirty occurrence-to-physical-node mapping with exact old and new child sequences;
- complete capacity and reverse-index accounting for every Node, frame, handler, child directory,
  live-topology, and retired-fragment write;
- an explicit policy for active pointer gestures, capture, focus, hover, IME, dispatch snapshots,
  and view/paint caches when a physical Node survives a publication boundary;
- an attribution and retained-product census covering both the source-referenced clean physical
  owner and every staged/retired payload, without replacing the existing code-free proof;
- checked installation and stale rejection before the first destructive write; failure custody
  must cover the physical owner, dirty payload, and displaced fragment together.

The first gate should prove zero clean Node construction/slot replacement, unchanged clean Taffy
mapping identity, source preservation on abort/stale input, no delayed old gesture activating a new
handler, and exact release of the displaced fragment without touching resources transferred to the
new owner. Directory/reference writes, full census work, normal layout traversal, and allocation
costs remain separately measured. No U27 locality or performance budget is admitted by this design
document.

## Evidence and remaining work

The read-only intake and two bounded Codex reviews are preserved in
`evidence/u27-physical-owner-design-2026-10-31/`. They did not run Cargo, rustfmt, tests, or
production mutation. The feasibility review initially described a scratch geometry preparation
option; the adversarial review and follow-up correction distinguish that optional future seam from
the current post-publication layout contract. No second geometry solver or general topology
manifest is selected. The next implementation review should start with the fixed-topology dirty
payload path and update ADR 0345/0344 only if the concrete private seams require a further contract
amendment.
