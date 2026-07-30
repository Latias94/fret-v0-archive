# GPUI Ergonomics And Boundary Audit (2026-07)

Status: historical comparison evidence for the vNext architecture. This audit is non-normative.
ADR 0334 and `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md` own the resulting
contracts and execution. Names such as `FretApp`, `AppUi`, `LocalState`, `WorkspaceApp`, and
`UiAppDriver` describe the pre-vNext baseline; they are not current authoring guidance.

## Scope

This audit compared the pinned Zed/GPUI source under `repo-ref/zed` with Fret's first-contact and
editor-workbench authoring surfaces. It focused on:

- the number and clarity of concepts an application author must learn;
- state identity and ownership outside the element tree;
- context authority and global extension points;
- child lowering and stateless component ergonomics;
- startup, Window, async, and diagnostics composition; and
- second-hour probes for Workspace, DataTable, and editor binding.

Behavior-specific keyboard, focus, semantics, and diagnostics results remain owned by executable
tests. This note intentionally does not mirror test counts, run identifiers, or migration progress.

## GPUI Reference Shape

GPUI's productive authoring model is compact:

- create an `Application`, open a Window, and create a root `Entity<T>`;
- keep persistent state in `Entity<T>`, outside the element tree;
- implement `Render` for stateful views and lower transient values through `IntoElement`;
- compose UI with dense element builders; and
- use contexts for entity observation, events, async work, focus, and Window access.

Reference anchors:

- `repo-ref/zed/crates/gpui/README.md`
- `repo-ref/zed/crates/gpui/src/gpui.rs`
- `repo-ref/zed/crates/gpui/src/view.rs`
- `repo-ref/zed/crates/gpui/src/element.rs`
- `repo-ref/zed/crates/gpui/src/elements/div.rs`
- `repo-ref/zed/crates/gpui/examples/data_table.rs`

The density is valuable, but GPUI's broad `AppContext` and `VisualContext` authority is not a
requirement for equivalent ergonomics. A framework can keep the short authoring path while exposing
narrower capabilities and more explicit lifecycle ownership.

## Baseline Findings Carried Into vNext

### One state identity model

The strongest GPUI property is not retained rendering or a particular builder syntax. It is the
single rule that durable component state belongs to an Entity and transient elements are rebuilt.
Fret's pre-vNext split across models, local element state, globals, retained callbacks, and app
facades forced authors to learn ownership exceptions. vNext should converge durable state on typed
`Entity<T>` ownership and keep `RenderOnce` values stateless.

### One public generation

The old facade made a clean first demo possible, but realistic examples escaped into raw tree,
driver, model-store, frame-stage, and string-command APIs. More wrappers would preserve two
generations of concepts. The public surface should instead expose one coherent
`Entity`/`View`/`RenderOnce`/`IntoElement` model and delete the old authoring generation after
consumer migration.

### Capability-restricted contexts

GPUI proves that a context-centered API can be concise. Fret should retain narrower contexts:
rendering should not imply unrestricted application mutation, and Window-scoped work should carry
Window authority explicitly. This is a useful difference from GPUI, provided common listeners,
tasks, resources, focus, and child composition remain short at call sites.

### Explicit ambient state and extension ownership

GPUI's globals and application context are flexible but make ownership and teardown less visible.
Fret's target split is stronger for hot replacement and multi-window isolation:

- `Entity<T>` for durable typed identity;
- `Resource<T>` for ambient state with explicit scope;
- `Extension` for attributable registration and teardown; and
- `Task<T>` for supervised asynchronous work.

These abstractions are only an ergonomic improvement if ordinary applications do not need raw IDs,
untyped registries, or lifecycle coordinators.

### Deep application-facing modules

The baseline probes showed that mechanism coverage alone did not form an adoptable framework:

| Probe | Pre-vNext friction | Durable requirement |
| --- | --- | --- |
| Workspace shell | Manual frame driving, raw tree/model access, string commands, and diagnostics wiring | One startup-to-root path with typed actions, Window ownership, and preserved docking/focus behavior |
| Data-heavy table | Repeated state, column, row-key, output, toolbar, pagination, and selector plumbing | A compact recipe above a lower-level headless table contract |
| Editor binding | Controlled draft state leaked model-store transactions and activation closures | Typed Entity-derived bindings with explicit ownership and update scope |

This evidence supports deep ecosystem modules. It does not justify moving Workspace, table, editor,
overlay, or design-system policy into the UI kernel.

## Borrow And Reject

Borrow from GPUI:

- a small, memorable set of authoring nouns;
- Entity-owned state with weak identity and observation;
- consuming stateless component lowering;
- compact listeners and supervised async helpers; and
- tests and examples that use the same public interface as applications.

Reject as Fret defaults:

- a broad root prelude spanning mechanism, policy, and platform details;
- an all-purpose mutable application context available from rendering;
- unscoped global state as the main extension mechanism;
- host or backend types in first-hour UI code; and
- treating an in-repository demo as proof of a packageable external framework.

## Decision Boundary

Fret can be more lifecycle-safe than GPUI without becoming harder to author. The falsification test
for vNext is external application code: if a representative workbench still needs raw publication,
runtime, host, or erased-state machinery after one owner-layer design pass, the public model is not
deep enough. That result should trigger an owner/API redesign, not another compatibility facade.

The external validation plan and vNext architecture plan define the current gates. This audit only
preserves the comparative evidence that motivated them.
