# U15a: docking descriptor and compiled profile separation

Date: 2026-11-02. Source base: `5f2f84bcf12880d4995c8fef071027d8e7021043`.
Status: implementation, source/behavior checks and affected lint pass; the real offline package
attempt fails. Repository checks are recorded in the evidence receipt. Complete U15a/U24a and
U26-U29 remain open.

The [prospective contract](U15A_DOCKING_EXTENSION_CONTRACT_2026-11-02.md) owns the bounded
descriptor/profile boundary. `fret-docking::extension::{PanelDescriptor, PANELS}` is permanent;
the current docking modules, root exports and extra dependencies require explicit temporary
`legacy-runtime`, deleted by U21. Defaults remain empty, the unused `ui` alias is removed, and
the three retained old consumers choose legacy at their existing feature owner. Their source
implementations and original tests remain in place. This does not adopt the separate pending
facade consumer-admission proposal or alter its failed surface-gate history.

Panel schema 1 carries only an owned title. Identity is the exact Extension provider/local-key
pair; independent providers can reuse local keys and titles. A host declares the point once,
providers use the existing builder and App contributions, and View observations lower through
the existing synchronous element boundary. There is no new catalog, handler bridge, raw decoder,
global contribution key or second facade. ADRs 0335/0338 own that contract; older docking ADRs
0075/0333 now explicitly qualify their current runtime profile without changing placement rules.

## Executed evidence

| Boundary | Result |
| --- | --- |
| Default package | Empty default library check PASS. No default legacy activation is added. |
| Contract owners | Four tests PASS: stable declaration, owned schema/unknown-field rejection, same-title/local-key providers with deterministic attribution, incompatible schema rejection preserving the live graph. |
| Independent source fixture | An independent workspace resolves 54 packages with docking's exact `extension-contract` feature set; normal graph has no UI/host/renderer/legacy docking dependency. The official inert provider definition executes. A separate DockSurface import fails with E0432. Original Cargo metadata and compiler diagnostics are retained. This is source/path evidence only. |
| Public lifecycle observation | Two public TestApp tests PASS: empty→provider→two independent same-title entries, exact payload replacement and sequential uninstall, old snapshot before frame and exact new snapshot afterward, an unrelated Window unchanged at one render, bounded Window close and consuming final exit. Assertions use published element IDs, not observer-synthesized results. |
| Retained docking behavior | Combined legacy-runtime/imui/contract suite PASS175; original runtime and integration tests retain their source and run through the explicit profile. |
| Complete defaults-off facade | PASS88, including the two new observation regressions and original child Dialog, controlled text and scoped environment cases. |
| Existing direct consumers | `fret-examples --lib` and cookbook `docking_basics` with its named feature both check successfully. |
| Existing tooling regression | Eleven consumption-profile helper tests PASS. The portable gate now fetches the fixture's locked graph and invokes its standalone compiler gate. |
| Strict lint/format | Contract-only and combined legacy all-target Clippy, complete defaults-off facade Clippy, standalone positive Clippy, workspace cargo fmt and fixture rustfmt PASS. The final owner-only schema correction is rechecked separately with four passing tests and strict contract lint. |
| Actual package attempt | `cargo package --locked --offline --allow-dirty -p fret-docking --no-default-features --features extension-contract` fails with exit101: the current crates.io index cannot resolve optional `fret-authoring`. No verified archive or package-journey acceptance is produced. This is a pinned local offline outcome, not a remote registry-existence claim. |
| Repository checks | Layering, topology, retained debt, own-base surface delta, ADR graph, workstream state, strict skills, teaching and whitespace PASS. Frozen inherited surface policy remains FAIL14 with unchanged checker/rules/ref/budgets; it is not waived by this profile. |

The independent source reviewer identifies one P2 in the first schema test: a second declaration
was rejected before schema validation. That original test and passing outputs remain historical.
The corrected test keeps one host and contributes the incompatible schema, requiring the exact
`ExtensionError::Point(DeclarationConflict)` rather than any rejection. Four owner tests and the
affected strict lint pass after correction; the independent addendum closes the P2. The final
bounded source review has no unresolved P0-P2; it does not certify execution it did not perform.

All Cargo commands are serial with one build job, existing target reuse and debug-symbol omission
only for `fret-ui` where required by the existing validation profile. No actual native OS surface,
GPU or performance campaign is repeated by this contract work.

## Remaining owner and package boundaries

The clean graph does **not** satisfy the plan's literal complete no-Model requirement:
`crates/fret-runtime/src/lib.rs` still unconditionally declares and re-exports its old Model
module. This slice neither uses nor forwards it, but does not claim it is absent from compilation.
That is a real remaining runtime-owner obligation, not a lexical gate waiver or reason to create
another runtime crate/facade.

Inactive optional legacy dependencies remain in normalized package/index metadata. Adding version
requirements to docking's Fret edges removes one source defect; it does not establish that their
archives exist or may join the V1 cohort. Actual packaging and independent archive resolution
remain distinct from this source fixture. The actual offline failure demonstrates that an
inactive optional edge still participates in package preparation. No archive may be rewritten and no deferred package
may receive a publication wrapper just to make the contract profile resolve.

The facade still contains its app/kit island; public native startup/restart, independent packaged
TestApp/Extension tasks, retained-UI RecoveryRequired proof, cold-author scorecards, root admission,
full costs/memory, actual native presentation and the U29 disposition remain open.

The [sealed evidence receipt](evidence/u15a-docking-contract-2026-11-02/README.md) records exact
source, commands and original/final diagnostics. The latest passive observation at
`2026-11-01T23:56:13.528188Z` is still locked/on-console; no OS child, surface or session
intervention is attempted. Both existing native protocols remain separate and unexecuted.
