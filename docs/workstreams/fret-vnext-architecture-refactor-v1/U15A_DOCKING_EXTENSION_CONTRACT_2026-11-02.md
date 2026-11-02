# U15a: permanent docking Extension contract

Date: 2026-11-02. Source base: `5f2f84bcf12880d4995c8fef071027d8e7021043`.
Prospective contract before implementation. The active plan's U15a explicitly owns this
dependency-light prerequisite; U21 owns the final docking runtime. U24a still owns independent
package/author acceptance. The separate old-facade consumer-admission proposal is not adopted.

## Assumptions and ownership

| Assumption | Evidence | Confidence | Consequence if wrong |
| --- | --- | --- | --- |
| The current active lane owns this work. | Active WORKSTREAM, plan U15a/U24a and pending M3. | Confident | Stop rather than reopen a historical lane. |
| Current docking defaults-off still compiles the old UI graph. | Unconditional manifest dependencies and root modules at the source base. | Confident | Actual Cargo metadata/compiled consumers decide the graph. |
| Existing ExtensionPoint mechanisms are sufficient for panel metadata. | ADR 0335, typed builder, provider-local keys and synchronous View lowering. | Confident | Revise the owning contract before adding a registry or a decode escape. |
| Contract feature separation can proceed without the pending old-facade import waiver. | Plan U15a names the permanent profile and temporary legacy-runtime boundary independently. | Confident | Preserve any unrelated source/gate rejection and do not admit that candidate. |

`fret-docking::extension` permanently owns one `PanelDescriptor { title: String }` and the
`PANELS: ExtensionPoint<PanelDescriptor>` declaration. The declaration has stable ID
`667265742e646f636b696e670000000001`, diagnostic name `fret.docking.panels`, schema 1,
App scope, Multiple cardinality and the runtime's existing deterministic ordering.
All entries inherit to attached Window observations through the normal resolution chain.

The host declares the point once through its existing Extension builder. Providers use
`contribute_app` and their own LocalContributionKey; identity is the runtime's exact
`(ExtensionId, LocalContributionKey)`, never a title, array position, hand-coordinated global
PanelKind or a second registry key. Duplicate titles are allowed. Duplicate provider-local keys
and incompatible point declarations use existing transactional rejection. Provider generation
and payload changes use existing observation invalidation.

Schema 1 contains only owned text with framework-provided serde code; unknown fields are rejected.
It stores no Element, View, factory, callback, decoder, mutable runtime, renderer or provider lease.
Ordinary Views observe it only through the existing `ViewCx::observe_extension_point` synchronous
element lowering. No helper returns a decoded value or invents a provider carrier. U21 later binds
panel runtime/content to exact contribution identities; metadata alone creates no DockSurface
and makes no drag/drop, persistence, native, pixel or retained-UI departure claim.

## Feature and manifest boundary

- `default = []` remains unchanged. Neither defaults nor `extension-contract` select legacy-runtime.
- `extension-contract` selects only core/runtime/serde; it must compile no UI, target host, renderer,
  or old docking module. The complete plan also requires no Model/UiHost. Current fret-runtime still
  compiles its old Model module unconditionally: this slice must disclose that remaining owner
  boundary rather than claim the plan's entire no-Model requirement from a clean package tree.
- The existing modules/exports and their extra dependencies move behind explicit temporary
  `legacy-runtime`. The unused no-op ui feature is deleted; imui selects that boundary. Retained consumers
  select it explicitly in their manifests. U21 must delete the feature and replace that runtime.
  No old implementation moves, no new legacy dependency allowance or forwarding facade is added.
- All docking Fret dependencies receive real version requirements alongside producer paths.
  This does not make the still-unmigrated optional package graph publishable or admitted.
- Legacy integration tests require their feature. Contract-only tests compile independently.
  Workspace-wide feature unification cannot substitute for a standalone defaults-off consumer.

## Acceptance and evidence

1. Freeze an external defaults-off, extension-contract-only consumer. Compile its official
   descriptor contribution with the existing builder, and inspect actual Cargo graph/feature
   resolution. It contains no UI/host/renderer/legacy dependency or module. A compiled negative
   import rejects DockSurface; no lexical-source proof or custom resolver replaces rustc.
2. Owner tests freeze the declaration/schema and demonstrate independent providers using the
   same local key/title without conflation. All code-free payloads use existing runtime boundaries.
3. A facade TestApp regression installs the host/provider Extensions and synchronously lowers
   official descriptors to published elements. Provider install, payload replacement and uninstall
   affect the exact observations; a second unrelated View does not rerender. Preserve the public
   retained-UI RecoveryRequired outcome if it is required by the actual lifecycle, rather than
   weakening safe-point/census rules for an in-place success.
4. Run original docking behavior/feature tests under legacy-runtime, affected facade tests,
   strict Clippy and cargo fmt serially using the shared target. Run layering/topology/debt,
   own-base and inherited surface gates, ADR/workstream/skills gates. Preserve every failure.
5. Independently review the bounded API/graph/observation boundary, then archive exact source,
   actual commands/metadata/negative diagnostics and results before precise commit.

No public root, package-isolated TestApp/native/Extension journey, cold-author verdict, U15a/U24a
completion, full frame-cost/memory result or U29 disposition follows from this prerequisite.
Unselected optional legacy dependencies remain in archive metadata and require real package
resolution evidence. Their absence from a compiled normal/build graph does not prove that gate.
