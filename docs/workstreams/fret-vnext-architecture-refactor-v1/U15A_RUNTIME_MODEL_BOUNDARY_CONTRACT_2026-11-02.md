# U15a: exclude the legacy Model owner from contract-only compilation

Date: 2026-11-02. Source base: `3c3dc5c6444c09837dcbcade066699eec6d139ea`.
Prospective implementation contract. U15a requires the independent docking Extension profile to
compile no Model/UiHost; U9b/U23 still own physical deletion after retained consumers are gone.

## Assumptions

| Assumption | Evidence | Confidence | Consequence if wrong |
| --- | --- | --- | --- |
| Entity does not share Model storage. | `entity.rs` has its own SlotMap/owner/carrier and no Model dependency. | Confident | Stop rather than clone a store or weaken Entity ownership. |
| The production coupling is bounded. | Model module/root exports, `LegacyTypedState.models`, Application accessors/ModelHost and InboxDrainHost method. | Confident | Let actual rustc errors identify another direct owner; do not add a name-resolution script. |
| Existing old consumers must keep their real behavior until their planned migration/deletion. | U3/U15a/U9b/U23 and current retained UI/app owners. | Confident | Keep their original source/tests and explicit legacy selection; do not silently suppress tests. |
| A source profile does not fix package availability. | Prior real offline package FAIL101 on optional fret-authoring. | Confident | Preserve that failure and require actual archive/resolution evidence separately. |

## Selected owner boundary

`fret-runtime` gains one **default-off**, unpublished migration selector, `legacy-model`. It gates
the existing Model module and exports, Application's ModelStore field/access methods/ModelHost
implementation, and the Model-specific InboxDrainHost method. Ordinary inbox redraw/effect
capabilities remain available. No implementation moves, no additional store, alias/wrapper,
forwarding crate, runtime or facade is introduced. The existing Entity/Resource/Extension/Task
owners and global/drag safety obligations are unchanged.

The model count in the epoch blocker census is zero only when the Model storage is not compiled.
With the legacy feature active, the original store's actual live count remains authoritative;
one live Model by itself must block epoch-zero. No conditional branch may hide a live store or
replace cleanup with a fake acknowledgment.

Existing direct Model consumers explicitly choose the selector at their own dependency edge.
The taught `fret` facade adds no feature/default forwarding. New runtime/Extension-only consumers
do not select legacy, and the standalone docking graph must prove this without workspace feature
unification. UI's old owner still selects the existing implementation until U9b removes its
consumers; this does not declare all UI code Model-free. U9b/U23 delete the selector and old code
before publication. This is source isolation of a pre-existing migration owner, not a supported
legacy product profile or a release compatibility promise.

## Acceptance

1. The independent defaults-off docking fixture runs with runtime legacy-model absent and rejects
   a direct Model/WeakModel import through actual compiler diagnostics. Existing DockSurface and
   UI/host/renderer graph exclusions remain intact.
2. Default runtime tests preserve Entity/resource/Extension/lifecycle behavior without Model code.
   Legacy-enabled runtime tests preserve original Model behavior. Integration tests distinguish
   global/command services, Model services, and a lone Model epoch blocker; no mixed blocker may
   mask failure to count the Model.
3. Existing UI/facade/docking and direct legacy consumers compile/test under their explicit edges.
   Use rustc/Cargo to find missing owners rather than an API parser; no broad feature is added to
   the ordinary facade merely to make workspace feature unification pass.
4. Run serial nextest, strict affected Clippy, cargo fmt and existing architecture/surface gates.
   Preserve all failures and test-review corrections, independently review the owner/census seam,
   bind exact source/commands/results and commit only this slice's files.

No package-registry/root admission, U15a/U24a completion, native surface/restart, cold-author,
complete cost/memory or U29 result follows from this boundary alone. The separate old-facade
admission proposal remains unadopted, and both native protocols retain their frozen identities.
