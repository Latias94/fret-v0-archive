# U15a: explicit legacy Model source boundary

Date: 2026-11-02. Source base: `3c3dc5c6444c09837dcbcade066699eec6d139ea`.
Status: runtime off/on suites, final independent compiler gate, actual rustc source-membership,
affected UI/domain/executor tests, twenty native CI packages and selected strict lint profiles pass.
Final repository gates pass against this slice's own base; pure-domain lint and the inherited
surface comparison retain independently reproduced baseline failures. The bounded source slice
is accepted; U15a/U24a and U26-U29 remain open.

The [prospective contract](U15A_RUNTIME_MODEL_BOUNDARY_CONTRACT_2026-11-02.md) makes the existing
runtime Model owner default-off through `legacy-model`. Module/root exports, Application's old
model field/accessors and ModelHost implementation, and the Model-specific inbox method use the
same compile selector. Ordinary inbox redraw/effects, Entity/Resource/Extension storage, and
global/drag epoch blockers retain their original owners. The original Model implementation is
neither moved nor copied; the selector introduces no store, wrapper/alias or facade forwarding API.
U9b/U23 delete the selector and implementation before publication.

Existing old consumers select the capability at their runtime dependency edges. Docking is the
intentional shared-edge case: only its already-explicit `legacy-runtime` profile selects the
runtime capability, while `extension-contract` retains defaults-off. The ordinary facade gains
no feature/default forwarding; its still-frozen old source declares the dependency it already uses.
A one-time text inventory helps locate existing uses but makes no Rust semantic or migration claim.
Cargo compilation and independent feature resolution own the actual evidence.

## Executed boundaries

| Boundary | Actual result |
| --- | --- |
| Runtime without Model | Full independent `fret-runtime --no-default-features` nextest suite PASS1078, zero skips. |
| Runtime with old owner selected | Full `--features legacy-model` runtime suite PASS1102, zero skips. Original Model behavior is retained; the old combined services test is split without losing model update/read/change-drain/host assertions. |
| Lone Model census | A Model alone yields global0/model1/drag0 and exact UiEpochBlockersLive, then returns to an empty census after its last handle drops. The original mixed blocker test is retained under its owner feature. |
| Final standalone compiler gate | Independent docking graph remains 54 packages; official provider definition executes, and DockSurface, Model, WeakModel and the model module each reject with E0432. Runtime legacy-model is absent. This is source/path evidence, not package isolation. |
| Actual compiler source inputs | Paired rustc `--emit=dep-info=...,link` builds pass. All six Model source files are absent off and present on; Entity, Resource store and ExtensionPoint source files are present in both. Raw dependency files and source-membership checks are retained. |
| UI/facade/docking behavior | Combined defaults-off suite with explicit docking legacy/imui/contract features PASS2079, with one existing manual skip. It includes the retained legacy-publication restart-only regression. |
| Pure domain and executor behavior | Query/mutation/selector/executor PASS56, zero skips; the separately selected Tokio executor suite PASS29, zero skips. |
| Strict affected lint | Runtime off and on, UI/facade/docking, and query/mutation/selector with their existing UI features pass all-target Clippy with warnings denied. |
| Existing native consumers | All twenty packages in the canonical native CI profile compile all targets with the frozen workspace lock and offline resolution. This is compile evidence, not native execution. |

The pure-domain all-target Clippy command fails101 on ten existing dead-code diagnostics in
`fret-mutation`. The exact command is independently replayed on the clean source base and fails101
with identical diagnostics after removing only Cargo's progress lines. The mutation source is
byte-identical to that base. Both original outputs are retained; no lint allowance, source deletion,
or feature substitution turns this default-profile failure into a PASS. The separately reported
UI-feature lint passes but is a different profile.

The first membership reader used absolute paths while rustc emitted workspace-relative paths;
that reader assertion failure is preserved and corrected using the actual emitted spelling.
Neither compiler command nor the original dependency artifacts is rerun or rewritten for that
correction. This is compiler source-membership evidence, not a size, timing or memory comparison.

The first own-base surface check fails in two documentation lines that repeat an old storage
type name. The source owner and implementation do not grow. Original prose/output are retained;
the documentation is rewritten in terms of responsibilities with the source anchor preserved.
No source alias, checker, comparison ref or budget is changed for that correction.

Final workspace formatting, layering105, topology106, retained debt9/9, ADR supersession, five
workstream states, nineteen strict skill contracts, teaching policy, driver syntax and whitespace
pass. The own-base surface comparison passes. The inherited comparison against
`7c9c5362d2e275badd59a57f64657204a60c0638` still fails14/exit1: an independent clean-base replay
has exactly the same fourteen rule/root/count messages. Diagnostic example anchors may differ;
both complete outputs and their comparison are retained. Neither inherited failure is waived or
relabeled as a repository-wide PASS.

The final bounded Codex review reports zero confirmed P1/P2 and binds ten key file identities.
Its source review is separate from the parent-run execution evidence. The
[sealed evidence](evidence/u15a-runtime-model-boundary-2026-11-02/README.md) retains original
failures, commands, outputs, reviews, compiler dependency files and exact source/configuration.
All Cargo builds use Rust1.92, one job, the existing target and no incremental compilation;
only fret-ui uses the established package-specific debug-symbol override.

## Remaining contract/package work

This boundary does not declare the larger UI/facade graph Model-free: old UI owners still select
their existing implementation until their planned migration. The independent profile and default
runtime tests must remain separate from a workspace build that unifies those features. The owning
ADR retains its no-Model meaning; the dependency tree alone is not accepted as source exclusion.

The earlier single-package offline FAIL101 on optional `fret-authoring` remains immutable. A
separate read-only package audit identifies Cargo's native multiple-package preparation as the
next actual experiment on unchanged producer archives; that experiment is not executed by this
source-boundary slice. Formal U24a must clarify early staged producer inputs before admitting a
journey; final U24b/U17 still require the coherent, journey-backed support closure without deferred
or 0.1 Fret packages. No rewritten archives, missing index entries or deferred publication wrappers
are admitted by this change.

The facade app/kit cut and pending old-consumer admission proposal, public native startup/restart,
independent packaged TestApp/Extension/cold-author journeys, complete cost/memory evidence and U29
remain open. No native OS run is inferred from compiler, unit or UI-test results.
