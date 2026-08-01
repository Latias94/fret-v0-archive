# Fret vNext Architecture Refactor v1 - Design

Status: Active execution lane

Last updated: 2026-08-01

Authoritative plan:
`docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`

## Purpose

This lane executes the pre-release vNext replacement defined by the authoritative plan. It keeps
Fret's characterized GPU UI mechanisms while replacing the competing public authoring, state,
extension, host, crate, and live-code ownership models with one coherent generation.

The lane is deletion-biased. Temporary old and new implementations may coexist only while an
unpublished migration wave remains buildable. Forwarding public adapters, compatibility crates,
deprecated aliases, and a released dual track are not deliverables.

## Owned scope

- Freeze and implement the Entity/View/RenderOnce/IntoElement authoring language.
- Establish scoped Resources and transactional Extensions.
- Make code ownership, async work, retained products, and live-code epochs explicit.
- Separate portable runtime and backend-neutral rendering from native/web hosts and Subsecond.
- Recompose the taught `fret` facade and migrate all in-tree consumers.
- Delete the superseded API and crate generation.
- Prove package-boundary use, publish one coherent vNext release wave, and hand later V1-to-V2
  external validation to the existing external-workbench plan.

## Preserved mechanisms

Layout, focus, input, hit testing, text, paint, semantics, docking, renderer residency, diagnostics,
and established performance behavior remain protected by characterization evidence. Moving their
owner or call path is not permission to change their observable contract.

## Deferred scope

Plot/chart, Material, AI, node-graph, and other peripheral feature redesign is deferred. The
editor-workbench cohort remains in scope only to prove the kernel, host, docking, command, table,
text, and accessibility contracts required by V1; broader editor feature redesign is deferred.
Only behavior evidence required by the active cohort is extracted from deferred consumers. A
package that still depends on the retired generation is deleted from active source by U23 and may
later be reintroduced against vNext from Git/evidence; it is not kept as a hidden non-workspace
island. Broader patch domains, transactional wasm patching, non-wgpu renderers, and final
general-purpose positioning remain follow-up work under the plan's explicit boundaries.

## Execution rules

1. Work units follow the plan's dependency graph, not file proximity.
2. Each unit leaves one repro, one gate, and commit-addressable evidence.
3. Current documentation distinguishes accepted target contracts from implementation state.
4. Behavior and performance expectations change only through an explicit owning ADR/unit.
5. Aggregate retired-rule debt never grows and every migrated root reaches zero before final deletion.
6. Progress, validation, and residual risk are recorded in this lane, never in the plan body.

## Goal-backward truths

| Truth | Required artifacts | Critical wiring | Proof |
| --- | --- | --- | --- |
| One public language owns ordinary authoring | ADR 0334, runtime/UI implementations, facade fixtures | `Entity<V>` and `RenderOnce` meet the same child lowering contract | Downstream compile matrix and cold-author probes |
| Shared state and global extension have explicit lifetimes | ADR 0335, Resource/Extension runtime owners | scopes, owners, observations, close/quiesce/swap | Runtime state-machine tests and third-party Extension preflight |
| No old code survives an accepted epoch change | ADRs 0336-0337, owner/census runtime, manifest producer, adapter | producer session -> runtime validation -> safe point -> one engine call | Fake-engine failure matrix and native supervised smoke |
| Hosts and renderers remain independently replaceable | ADR 0338, render port, native/web hosts, wgpu composition | generational target lease and release acknowledgement | Dependency profiles, drop-order fixtures, native/web smoke |
| vNext is externally consumable as one graph | package/release gates, public scaffold, external workbench | exact-version wave and registry-only dependency graph | Cold package preflight and immutable registry V1 evidence |

## First executable slice

U1 froze ADRs 0334-0344 after standalone models proved the hard contract set. U8
retired that model once `tools/test_vnext_authoring.py` proved the same positive and negative cases
against the production `fret-ui` implementation. The slice also removes contradictory current
doctrine, marks superseded plans and ADRs as historical, and establishes automated bidirectional
supersession checks.
