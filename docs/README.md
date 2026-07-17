# Fret Docs — Start Here

This repository is documentation-driven. During the vNext refactor, every current document must
distinguish the accepted target contract from the still-runnable 0.1 implementation. An accepted
target is not an implementation claim; consult the alignment index before using an API or package.

## vNext Contract First

The ordinary public control-plane vocabulary is frozen to twelve nouns:

- `Entity`, `View`, `ViewCx`, `UpdateCx`
- `RenderOnce`, `ComponentCx`, `IntoElement`
- `Resource`, `Extension`, `ExtensionPoint`
- `Task`, `Subscription`

`Entity` is the sole independently allocated dynamic value identity. `Resource` supplies scoped
ambient/shared state. `Extension` installs an inert contribution graph through a transactional
activation boundary. Stateful authoring uses `Entity<V: View>`; stateless authoring implements
`RenderOnce`; both lower through one `IntoElement` child contract.

These contracts are accepted and partially implemented. Alignment is tracked per ADR; open these
sources in order:

1. [vNext architecture refactor plan](./plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
2. [active execution lane](./workstreams/fret-vnext-architecture-refactor-v1/DESIGN.md)
3. [ADRs 0334-0344](./adr/README.md#active-vnext-contract-owners)
4. [implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md)

`Model`, `Global`, `LocalState`, `Plugin`, `AppUi`, `UiHost`, `UiAppDriver`, `FretApp`,
`fret-ui-kit`, `fret-framework`, and `fret-launch` are not parallel vNext vocabulary or target
owners. Their current code remains only until the migration and deletion units finish.

## Current 0.1 Runnable Baseline

The links and examples below describe the current checkout and remain useful as behavior probes and
migration evidence. They must not be read as the target vNext API.

New to the repo? Start with:

- First hour onboarding (native): [docs/first-hour.md](./first-hour.md)
- Setup (native: toolchain + OS deps + fast builds): [docs/setup.md](./setup.md)
- Examples index (templates + cookbook + gallery + labs): [docs/examples/README.md](./examples/README.md)

Default onboarding ladder:

- **Default**: `hello` → `simple-todo` → `todo`
  `todo` is the richer third rung product baseline, with deletable selector/query seams when you
  actually need derived or async state.
- **Comparison**: `simple_todo_v2_target` when you want to compare authoring density or local-state/list tradeoffs
- **Advanced**: gallery, interop, docking, renderer, and maintainer harnesses

Current 0.1 app-author surface (scheduled for replacement):

- `use fret::app::prelude::*;`
- `FretApp::new(...).window(...).view::<MyView>()?.run()`
- `impl View for MyView { fn render(&mut self, cx: &mut AppUi<'_, '_>) -> Ui { ... } }`
- grouped defaults first: `cx.state()`, `cx.actions()`, `cx.data()`, `cx.effects()`
- first-contact state/identity: `LocalState<T>` for view-owned state, and
  `ui::for_each_keyed(...)` / `ui::for_each_keyed_with_cx(...)` for dynamic collections

## Active Architecture Lane

The [vNext plan](./plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](./workstreams/fret-vnext-architecture-refactor-v1/DESIGN.md) are the current ordering
authority. They freeze one authoring/state/extension/live-code/host contract, migrate all in-tree
consumers, delete the superseded generation, and produce one coherent vNext release wave.

The [external workbench validation plan](./plans/2026-07-12-001-refactor-external-workbench-validation-plan.md)
is an active follow-on. It begins from the coherent vNext V1 handoff; it does not preserve or
re-publish the 0.1 surface. Feature breadth and peripheral ecosystem redesign remain frozen except
for behavior-preserving migration required by vNext.

## Command conventions (docs)

Unless a document says otherwise:

- Run commands from the repository root.
- Current shipped public CLI surface is `assets`, `config`, `dev`, `diag`, and `new`.
  - Use `cargo run -p fretboard -- ...` or an installed `fretboard` binary.
- Public project-facing examples:
  - `cargo run -p fretboard -- dev native --manifest-path ./Cargo.toml`
  - `cargo run -p fretboard -- dev web --manifest-path ./Cargo.toml --no-open`
  - `dev` launches default to strict runtime diagnostics; pass `--no-strict-runtime` when you intentionally want to inspect fallback/recovery behavior
  - `cargo run -p fretboard -- diag latest`
  - `cargo run -p fretboard -- diag run ./diag/script.json --launch -- cargo run --manifest-path ./Cargo.toml`
- Current repo-maintainer / workspace-only commands stay on `cargo run -p fretboard-dev -- ...`:
  - `hotpatch`
  - `list`
  - `theme`
  - repo-local `new`
  - repo-local `dev` shortcuts (`--demo`, cookbook `--example`, chooser flows, hotpatch-oriented flags)
  - maintainer-only `diag` taxonomy and catalogs (`suite`, `campaign`, `registry`, promoted script inventory)
  - Example (cookbook): `cargo run -p fretboard-dev -- dev native --example simple_todo`
  - Example (native demo bin): `cargo run -p fretboard-dev -- dev native --bin todo_demo`
  - Maintainer `dev` launches also default to strict runtime diagnostics; use `--no-strict-runtime` only when auditing non-strict fallback paths
  - DevTools discoverability: `cargo run -p fretboard-dev -- list tool-apps` (or `--json` for machine-readable entrypoints and `product_workflows`)
  - Repo-owned diagnostics campaign preflight: `cargo run -p fretboard-dev -- diag doctor campaigns`
- Public `dev` / `diag` implementation and the remaining hotpatch / theme posture are tracked in:
  - `docs/workstreams/fretboard-public-dev-implementation-v1/README.md`
  - `docs/workstreams/fretboard-public-app-author-surface-v1/FINAL_STATUS.md`
  - `docs/workstreams/fretboard-public-diag-implementation-v1/README.md`
- Some maintainer/labs docs reference the broad harness app directly:
  - `cargo run -p fret-demo --bin <name>`
  - This is not the first-hour onboarding path; start from [docs/first-hour.md](./first-hour.md) and
    [docs/examples/README.md](./examples/README.md) instead.

## Sources of Truth

- Current implementation authority: the
  [vNext plan](./plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md), its
  [execution lane](./workstreams/fret-vnext-architecture-refactor-v1/DESIGN.md), and
  [ADRs 0334-0344](./adr/README.md#active-vnext-contract-owners)
- Product strategy and ordering: [`STRATEGY.md`](../STRATEGY.md) and [docs/roadmap.md](./roadmap.md)
- Honest contract/code state: [docs/adr/IMPLEMENTATION_ALIGNMENT.md](./adr/IMPLEMENTATION_ALIGNMENT.md)
- Post-vNext external validation: the
  [external workbench plan](./plans/2026-07-12-001-refactor-external-workbench-validation-plan.md)
- Product and domain glossary: [`CONTEXT.md`](../CONTEXT.md)
- Progress inventory: `docs/roadmap.md` and `docs/shadcn-declarative-progress.md` (subject to the
  vNext dependency graph and stop line)
- Ecosystem surface maturity gates: [docs/ecosystem-surface-maturity.md](./ecosystem-surface-maturity.md)
- Code editor app-author surface: [docs/code-editor.md](./code-editor.md)

The remaining links in this section are a mechanism and workstream inventory. Labels preserved in
those older artifacts do not override the vNext plan, current roadmap, or workstream catalog.
- Historical shadcn recipe focus + builder render closure evidence: `docs/workstreams/shadcn-recipe-focus-and-builder-render-closure-v1/DESIGN.md`, `docs/workstreams/shadcn-recipe-focus-and-builder-render-closure-v1/TODO.md`, and `docs/workstreams/shadcn-recipe-focus-and-builder-render-closure-v1/MILESTONES.md`
- Historical portable shadow softness evidence: `docs/workstreams/shadow-portable-softness-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/shadow-portable-softness-fearless-refactor-v1/TODO.md`, and `docs/workstreams/shadow-portable-softness-fearless-refactor-v1/MILESTONES.md`
- Action-first authoring + view runtime refactor (closed lane): `docs/workstreams/action-first-authoring-fearless-refactor-v1/DESIGN.md`
  - Closeout read: `docs/workstreams/action-first-authoring-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-16.md`, `docs/workstreams/action-first-authoring-fearless-refactor-v1/POST_V1_ENDGAME_SUMMARY.md`
- Post-v1 authoring density reduction (closed closeout lane): `docs/workstreams/authoring-density-reduction-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/authoring-density-reduction-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`, `docs/workstreams/authoring-density-reduction-fearless-refactor-v1/MILESTONES.md`, `docs/workstreams/authoring-density-reduction-fearless-refactor-v1/TODO.md`, `docs/workstreams/authoring-density-reduction-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-16.md`, and the post-closeout Todo/scaffold interpretation addendum `docs/workstreams/authoring-density-reduction-fearless-refactor-v1/TODO_LADDER_AUDIT_2026-03-20.md`
- Dataflow authoring surface (closed closeout lane for selector/query + ecosystem/router boundary conclusions): `docs/workstreams/dataflow-authoring-surface-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/dataflow-authoring-surface-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`, `docs/workstreams/dataflow-authoring-surface-fearless-refactor-v1/MILESTONES.md`, `docs/workstreams/dataflow-authoring-surface-fearless-refactor-v1/TODO.md`, and `docs/workstreams/dataflow-authoring-surface-fearless-refactor-v1/MIGRATION_MATRIX.md`
- Into-element surface cleanup (closed closeout lane for conversion-vocabulary collapse and typed first-party teaching surfaces): `docs/workstreams/into-element-surface-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/into-element-surface-fearless-refactor-v1/TODO.md`, `docs/workstreams/into-element-surface-fearless-refactor-v1/MILESTONES.md`, `docs/workstreams/into-element-surface-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`, `docs/workstreams/into-element-surface-fearless-refactor-v1/MIGRATION_MATRIX.md`, and `docs/workstreams/into-element-surface-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-20.md`
- Selector/query authoring density (closed closeout lane for the remaining default-path selector/query density question): `docs/workstreams/selector-query-authoring-density-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/selector-query-authoring-density-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`, `docs/workstreams/selector-query-authoring-density-fearless-refactor-v1/MILESTONES.md`, `docs/workstreams/selector-query-authoring-density-fearless-refactor-v1/TODO.md`, `docs/workstreams/selector-query-authoring-density-fearless-refactor-v1/SELECTOR_BORROWED_INPUT_AUDIT_2026-03-20.md`, and `docs/workstreams/selector-query-authoring-density-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-20.md`
- View-locals authoring (closed closeout lane for grouped view-owned `LocalState<T>` organization): `docs/workstreams/view-locals-authoring-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/view-locals-authoring-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`, `docs/workstreams/view-locals-authoring-fearless-refactor-v1/MILESTONES.md`, `docs/workstreams/view-locals-authoring-fearless-refactor-v1/TODO.md`, and `docs/workstreams/view-locals-authoring-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-20.md`
- Action write surface (closed closeout lane for the default app-lane write budget): `docs/workstreams/action-write-surface-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/action-write-surface-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`, `docs/workstreams/action-write-surface-fearless-refactor-v1/MILESTONES.md`, `docs/workstreams/action-write-surface-fearless-refactor-v1/TODO.md`, and `docs/workstreams/action-write-surface-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-17.md`
- App composition density follow-on (closeout / maintenance lane: M1 closed on a no-new-API verdict, M2 closed on grouped query invalidation, router excluded): `docs/workstreams/app-composition-density-follow-on-v1/DESIGN.md`, `docs/workstreams/app-composition-density-follow-on-v1/TARGET_INTERFACE_STATE.md`, `docs/workstreams/app-composition-density-follow-on-v1/MILESTONES.md`, and `docs/workstreams/app-composition-density-follow-on-v1/TODO.md`
- Local-state architecture follow-on (closed decision lane; reopen only with fresh cross-surface evidence): `docs/workstreams/local-state-architecture-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/local-state-architecture-fearless-refactor-v1/MILESTONES.md`, `docs/workstreams/local-state-architecture-fearless-refactor-v1/TODO.md`, and `docs/workstreams/local-state-architecture-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-16.md`
- Local-state facade boundary hardening (closed maintenance lane): `docs/workstreams/local-state-facade-boundary-hardening-v1/DESIGN.md`, `docs/workstreams/local-state-facade-boundary-hardening-v1/MILESTONES.md`, `docs/workstreams/local-state-facade-boundary-hardening-v1/TODO.md`, `docs/workstreams/local-state-facade-boundary-hardening-v1/SURFACE_INVENTORY_2026-03-16.md`, and `docs/workstreams/local-state-facade-boundary-hardening-v1/CLOSEOUT_AUDIT_2026-03-16.md`
- Historical 0.1 authoring-state lane (superseded by ADR 0334): `docs/workstreams/public-authoring-state-lanes-and-identity-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/public-authoring-state-lanes-and-identity-fearless-refactor-v1/MIGRATION_MATRIX.md`, and `docs/adr/0319-public-authoring-state-lanes-and-identity-contract-v1.md`
- Examples redesign (Flutter-like ladder + cookbook + labs + gates): `docs/workstreams/example-suite-fearless-refactor-v1/design.md`
- Open source readiness (README + examples + defaults polish): [docs/workstreams/open-source-readiness-fearless-refactor-v1/DESIGN.md](./workstreams/open-source-readiness-fearless-refactor-v1/DESIGN.md)
- Framework modularity (Bevy-like consumption profiles): `docs/workstreams/framework-modularity-fearless-refactor-v1/design.md`
- Architecture surface fearless refactor (closed lane for narrowing `fret` / `fret-bootstrap`
  feature boundaries, ecosystem taxonomy, menu/select policy ownership, and renderer facade
  ownership): `docs/workstreams/architecture-surface-fearless-refactor-v1/DESIGN.md`
- Shell composition fearless refactor (window bootstrap vs page shell vs workspace shell ownership): `docs/workstreams/shell-composition-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/shell-composition-fearless-refactor-v1/TODO.md`, and `docs/workstreams/shell-composition-fearless-refactor-v1/MILESTONES.md`
- Default app productization (closed release-facing lane for blessed-path convergence, richer todo template productization, recipe-promotion audits, and resize/layout proof artifacts): `docs/workstreams/default-app-productization-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/default-app-productization-fearless-refactor-v1/TODO.md`, `docs/workstreams/default-app-productization-fearless-refactor-v1/MILESTONES.md`, `docs/workstreams/default-app-productization-fearless-refactor-v1/DRIFT_AUDIT_2026-04-02.md`, `docs/workstreams/default-app-productization-fearless-refactor-v1/RICH_TEMPLATE_PRODUCTIZATION_AUDIT_2026-04-02.md`, `docs/workstreams/default-app-productization-fearless-refactor-v1/RECIPE_PROMOTION_AUDIT_2026-04-02.md`, and `docs/workstreams/default-app-productization-fearless-refactor-v1/RESIZE_LAYOUT_PROOF_2026-04-02.md`
- Launch/app public surface refactor (`fret-launch` + `fret` facade + GPUI comparison): `docs/workstreams/fret-launch-app-surface-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/fret-launch-app-surface-fearless-refactor-v1/EXPORT_INVENTORY.md`, `docs/workstreams/fret-launch-app-surface-fearless-refactor-v1/CONFIG_INVENTORY.md`, `docs/workstreams/fret-launch-app-surface-fearless-refactor-v1/SURFACE_AUDIT.md`, `docs/workstreams/fret-launch-app-surface-fearless-refactor-v1/TODO.md`, `docs/workstreams/fret-launch-app-surface-fearless-refactor-v1/MILESTONES.md`, and `docs/workstreams/fret-launch-app-surface-fearless-refactor-v1/FINAL_STATUS.md`
- App entry builder v1 (`fret::FretApp` onboarding + builder/hook story): `docs/workstreams/app-entry-builder-v1/DESIGN.md`, `docs/workstreams/app-entry-builder-v1/TODO.md`, and `docs/workstreams/app-entry-builder-v1/MILESTONES.md`
- Authoring surface + ecosystem reset (pre-release, no-compat cleanup): `docs/workstreams/authoring-surface-and-ecosystem-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/authoring-surface-and-ecosystem-fearless-refactor-v1/TODO.md`, `docs/workstreams/authoring-surface-and-ecosystem-fearless-refactor-v1/MILESTONES.md`, `docs/workstreams/authoring-surface-and-ecosystem-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`, and `docs/workstreams/authoring-surface-and-ecosystem-fearless-refactor-v1/MIGRATION_MATRIX.md`
- Immediate-mode compatibility retained surface reduction (closed closeout lane for public/proof retained-compatibility surface deletion): `docs/workstreams/imui-compat-retained-surface-v1/DESIGN.md`, `docs/workstreams/imui-compat-retained-surface-v1/TODO.md`, `docs/workstreams/imui-compat-retained-surface-v1/MILESTONES.md`, `docs/workstreams/imui-compat-retained-surface-v1/BASELINE_AUDIT_2026-03-31.md`, and `docs/workstreams/imui-compat-retained-surface-v1/CLOSEOUT_AUDIT_2026-03-31.md`
- Immediate-mode stack v2 closeout record (stack reset + editor adapter closure + teaching-surface cleanup): `docs/workstreams/imui-stack-fearless-refactor-v2/CLOSEOUT_AUDIT_2026-03-31.md`
- Immediate-mode archive map (older `imui` workstreams and parity notes): `docs/workstreams/README.md#immediate-mode-workstream-map`
- Ecosystem integration traits budget (install/router/docking/query/catalog seams): `docs/workstreams/ecosystem-integration-traits-v1/DESIGN.md`, `docs/workstreams/ecosystem-integration-traits-v1/TODO.md`, `docs/workstreams/ecosystem-integration-traits-v1/MILESTONES.md`, `docs/workstreams/ecosystem-integration-traits-v1/TARGET_INTERFACE_STATE.md`, and `docs/workstreams/ecosystem-integration-traits-v1/MIGRATION_MATRIX.md`
- Into-element surface cleanup (follow-on to the authoring reset; collapse public conversion vocabulary): `docs/workstreams/into-element-surface-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/into-element-surface-fearless-refactor-v1/TODO.md`, `docs/workstreams/into-element-surface-fearless-refactor-v1/MILESTONES.md`, `docs/workstreams/into-element-surface-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`, and `docs/workstreams/into-element-surface-fearless-refactor-v1/MIGRATION_MATRIX.md`
- Overlay + input arbitration v2: `docs/overlay-and-input-arbitration-v2-refactor-roadmap.md`
- Overlay + pointer occlusion v2 progress: `docs/workstreams/overlay-input-arbitration-v2/overlay-input-arbitration-v2.md`
- UI focus + overlay focus containment (fearless refactor v1): `docs/workstreams/ui-focus-overlay-fearless-refactor-v1/DESIGN.md`
- Foreground style context refactor (inheritance is context, not a wrapper fragment): `docs/workstreams/foreground-style-context-fearless-refactor-v1/DESIGN.md`
- Foundation closure (P0, cross-workstream milestones): `docs/workstreams/foundation-closure-p0/foundation-closure-p0.md` and `docs/workstreams/foundation-closure-p0/foundation-closure-p0-todo.md`
- Headless table engine parity (TanStack Table core): `docs/workstreams/headless-table-tanstack-parity/headless-table-tanstack-parity.md` and `docs/workstreams/headless-table-tanstack-parity/headless-table-tanstack-parity-todo.md`
- Theme token alignment (semantic vs named vs component-derived): `docs/workstreams/theme-token-alignment-v1/design.md`, `docs/workstreams/theme-token-alignment-v1/todo.md`, and `docs/workstreams/theme-token-alignment-v1/milestones.md`
- Charts (ECharts alignment): `docs/audits/echarts-alignment.md` and `docs/delinea-echarts-alignment.md`
- Text system v2 tracker: `docs/workstreams/standalone/text-system-v2-parley.md`
- UI typography presets (stable control text line boxes): `docs/workstreams/ui-typography-presets-v1/ui-typography-presets-v1.md`
- Text style cascade fearless refactor (GPUI-style subtree text refinement for passive text): `docs/workstreams/text-style-cascade-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/text-style-cascade-fearless-refactor-v1/TODO.md`, and `docs/workstreams/text-style-cascade-fearless-refactor-v1/MILESTONES.md`
- Font system background roadmap + contract rationale (historical background; active execution moved to the fearless-refactor lane): `docs/workstreams/standalone/font-system-v1.md`
- Font system fearless refactor (active execution tracker for the pre-release hard reset around publication order, bundled profiles, and rescan semantics): `docs/workstreams/font-system-fearless-refactor-v1/DESIGN.md`, `docs/workstreams/font-system-fearless-refactor-v1/TODO.md`, and `docs/workstreams/font-system-fearless-refactor-v1/MILESTONES.md`
- Input dispatch v2 tracker: `docs/workstreams/input-dispatch-v2/input-dispatch-v2.md`
- Mobile bring-up v1 (scroll + IME + keyboard avoidance): `docs/workstreams/mobile-bringup-v1/mobile-bringup-v1.md`, `docs/workstreams/mobile-bringup-v1/mobile-bringup-v1-todo.md`, and `docs/workstreams/mobile-bringup-v1/mobile-bringup-v1-milestones.md`
- Mobile graphics backend selection v1 (Vulkan/Metal-first + override + diagnostics): `docs/workstreams/mobile-gfx-backend-v1/design.md`, `docs/workstreams/mobile-gfx-backend-v1/todo.md`, and `docs/workstreams/mobile-gfx-backend-v1/milestones.md`
- Gesture recognizers v1 (component-layer policy): `docs/workstreams/gesture-recognizers-v1/gesture-recognizers-v1.md`, `docs/workstreams/gesture-recognizers-v1/gesture-recognizers-v1-todo.md`, and `docs/workstreams/gesture-recognizers-v1/gesture-recognizers-v1-milestones.md`
- Node graph roadmap: `docs/node-graph-roadmap.md`
- Layout engine refactor: `docs/layout-engine-refactor-roadmap.md`
- Percent sizing semantics v1 (percent/fraction closure): `docs/workstreams/length-percentage-semantics-v1/length-percentage-semantics-v1.md` and `docs/workstreams/length-percentage-semantics-v1/length-percentage-semantics-v1-todo.md`
- Renderer refactor: `docs/renderer-refactor-roadmap.md`
- Renderer contract surface summary: `docs/renderer-contracts.md`
- GPU debugging (RenderDoc): `docs/renderdoc-inspection.md`
- Debugging playbook: `docs/debugging-playbook.md`
- CPU timeline profiling (Tracy): `docs/tracy.md`
- UI gallery profiling report (native): `docs/perf/ui-gallery-profile-report.md`
- UI Gallery docs-style component pages tracker: `docs/workstreams/standalone/ui-gallery-docs-page-layout-refactor.md`
- AI Elements port + selector surface alignment: `docs/workstreams/ai-elements-port/ai-elements-port.md`, `docs/workstreams/ai-elements-port/ai-elements-port-todo.md`, and `docs/workstreams/standalone/ai-elements-upstream-alignment.md`
- Diagnostics first-open workflow: `docs/diagnostics-first-open.md`
- UI diagnostics + scripted repros: `docs/ui-diagnostics-and-scripted-tests.md`
- DevTools GUI/MCP tool entrypoints and product workflows:
  `cargo run -p fretboard-dev -- list tool-apps` (or
  `cargo run -p fretboard-dev -- list tool-apps --json`)
- Repo-owned diagnostics campaign preflight: `cargo run -p fretboard-dev -- diag doctor campaigns` (or `cargo run -p fretboard-dev -- diag doctor campaigns --json`)
- Diag artifact + evidence model (M2): `docs/workstreams/diag-fearless-refactor-v2/ARTIFACT_AND_EVIDENCE_MODEL_V1.md`
- Inspect workflow branch (picker + scripts): `docs/debugging-ui-with-inspector-and-scripts.md`
- Window style profiles (ecosystem recipes): `docs/window-style-profiles.md`
- Viewport panels (engine/video): `docs/viewport-panels.md`
- Gizmo + viewport integration: `docs/gizmo-viewport-integration.md`
- Docking multi-window parity (ImGui-style tear-off): `docs/workstreams/docking-multiwindow-imgui-parity/docking-multiwindow-imgui-parity.md` (macOS: `docs/workstreams/standalone/macos-docking-multiwindow-imgui-parity.md`)
- Docking diagnostics hardening (multi-window arbitration scripts + bounded evidence): `docs/workstreams/docking-arbitration-diag-hardening-v1/`
- UI diagnostics timebase decoupling v1 (no-frame liveness + `reason_code=timeout.no_frames`): `docs/workstreams/ui-diagnostics-timebase-decoupling-v1/README.md`
- Localization/i18n v1 tracker: `docs/workstreams/localization-i18n-v1/localization-i18n-v1.md` and `docs/workstreams/localization-i18n-v1/localization-i18n-v1-todo.md`
- Contracts: `docs/adr/`
- Audit notes index (non-authoritative): `docs/audits/README.md`
- Workstream notes (non-authoritative): `docs/workstreams/`
- Historical planning docs: `docs/archive/`

## Target Public Crate Surfaces

ADR 0338 freezes these target ownership boundaries. Most are not implemented yet.

- `fret`: the sole taught app-facing composition root; it selects defaults, one target host, and one
  renderer backend.
- `fretboard`: public scaffolding, development, diagnostics, and trusted patch-manifest tooling.
- `fret-core`, `fret-platform`, `fret-runtime`, `fret-ui`, and `fret-render`: focused portable or
  backend-neutral mechanism contracts for advanced consumers.
- `fret-render-wgpu`: the concrete GPU renderer; `fret-host-winit` and `fret-host-web`: focused
  target hosts that depend only on backend-neutral render contracts.
- `fret-live-subsecond`: optional native `PatchEngine` adapter only; runtime retains transaction
  policy and the host retains supervision.
- `fret-ui-headless`, `fret-ui-primitives`, and focused recipe/domain crates: pure state,
  design-system-neutral interaction, and policy/recipe owners respectively.
- `fret-diag-runtime`: optional runtime diagnostics extracted from the old bootstrap aggregate.

The target graph deletes `fret-ui-kit`, `fret-framework`, `fret-bootstrap`, `fret-launch`,
`fret-app`, `fret-ui-app`, the old runners/platform implementations, and the old render facade/core
split after all reverse dependencies reach zero. No tombstone or compatibility package is shipped.

Repo maintainers use the non-published `fretboard-dev` package for repo-local templates, demo runners,
maintainer-only diagnostics taxonomy, hotpatch, theme conversion, and other workspace-only flows.

CLI split note:

- shipped public `fretboard`: `new`, `assets`, `config`, `dev`, `diag`
- repo-only `fretboard-dev`: maintainer-only `diag` verbs (`suite`, `campaign`, `registry`, promoted catalogs), `hotpatch`, `list`, `theme`, and repo-owned `dev` shortcuts
- current public `dev` / `diag` implementation lanes + remaining non-public theme posture:
  - `docs/workstreams/fretboard-public-dev-implementation-v1/README.md`
  - `docs/workstreams/fretboard-public-app-author-surface-v1/FINAL_STATUS.md`
  - `docs/workstreams/fretboard-public-diag-implementation-v1/README.md`

Current 0.1 web/wasm runs through tooling; vNext moves ordinary target selection into `fret`:

- public project-facing workflow: `cargo run -p fretboard -- dev web --manifest-path ./Cargo.toml --no-open`
- repo demo-shell workflow: `cargo run -p fretboard-dev -- dev web --demo ui_gallery`

## Consumption profiles (modularity)

The vNext modularity contract is responsibility-based rather than feature-matrix-based:

- code-free values: `fret-core`
- portable lifecycle and services: `fret-platform` + `fret-runtime`
- backend-neutral UI and rendering: `fret-ui` + `fret-render`
- concrete backend/target assembly: `fret-render-wgpu` + exactly one host
- ordinary application composition: `fret`

The old `fret-framework` feature/re-export matrix is migration evidence, not a target profile.
Portable, backend, host, and live-code exclusion are enforced as dependency gates during U2.

## State Management: Target And Migration Evidence

vNext has one identity-bearing state primitive: `Entity<T>`. A stateful `View` stores identity-local
state directly in `V`; independently owned children are explicit `Entity<ChildView>` handles.
Ambient or shared state lives in App/Workspace/Window scoped `Resource` slots with stable
`ResourceId`s. There is no parallel `Model`, `LocalState`, raw `Global`, or hidden hook-store
doctrine.

Everything below in this section records the current 0.1 implementation for migration and behavior
comparison. It is not vNext authoring guidance.

- Workstream: `docs/workstreams/state-management-v1/state-management-v1.md` and `docs/workstreams/state-management-v1/state-management-v1-todo.md`
- Action-first authoring + view runtime (current 0.1, available as migration evidence):
  - Workstream: `docs/workstreams/action-first-authoring-fearless-refactor-v1/DESIGN.md`
  - Closeout read: `docs/workstreams/action-first-authoring-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-16.md`, `docs/workstreams/action-first-authoring-fearless-refactor-v1/POST_V1_ENDGAME_SUMMARY.md`
  - ADRs: `docs/adr/0307-action-registry-and-typed-action-dispatch-v1.md`, `docs/adr/0308-view-authoring-runtime-and-hooks-v1.md`
  - Template entry points: `fretboard new hello`, `fretboard new simple-todo`, `fretboard new todo`
- Dataflow authoring surface follow-on (closed selector/query closeout lane):
  - Workstream: `docs/workstreams/dataflow-authoring-surface-fearless-refactor-v1/DESIGN.md`
  - Target state: `docs/workstreams/dataflow-authoring-surface-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`
  - Scope note: the selector/query posture and ecosystem/router boundary are closed there; write-side follow-on moved out
- Selector/query authoring density (closed narrow closeout lane):
  - Workstream: `docs/workstreams/selector-query-authoring-density-fearless-refactor-v1/DESIGN.md`
  - Target state: `docs/workstreams/selector-query-authoring-density-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`
  - Scope note: this lane is now closed on query semantic projections plus a no-new-API selector verdict; read the closeout before reopening
- View-locals authoring (closed closeout lane):
  - Workstream: `docs/workstreams/view-locals-authoring-fearless-refactor-v1/DESIGN.md`
  - Target state: `docs/workstreams/view-locals-authoring-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`
  - Closeout: `docs/workstreams/view-locals-authoring-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-20.md`
  - Scope note: this lane now closes on the shipped `1-2 inline / 3+ bundle` rule; reopen only if fresh cross-surface evidence exceeds the closeout audit
- Action write surface follow-on (closed closeout lane for the default app-lane write budget):
  - Workstream: `docs/workstreams/action-write-surface-fearless-refactor-v1/DESIGN.md`
  - Target state: `docs/workstreams/action-write-surface-fearless-refactor-v1/TARGET_INTERFACE_STATE.md`
  - Closeout: `docs/workstreams/action-write-surface-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-17.md`
  - Scope note: the default app-lane `cx.actions()` write budget is now frozen there; selector/query/router stay out unless a new narrower follow-on reopens them separately
  - Post-closeout retained-seam audit: `docs/workstreams/action-write-surface-fearless-refactor-v1/RETAINED_PAYLOAD_SURFACE_AUDIT_2026-03-17.md`
  - Scope note: keep payload retained-seam dedup/delete-ready notes inside the original action-write folder unless the question expands beyond payload-surface residue
- App composition density follow-on (closeout / maintenance lane):
  - Workstream: `docs/workstreams/app-composition-density-follow-on-v1/DESIGN.md`
  - Target state: `docs/workstreams/app-composition-density-follow-on-v1/TARGET_INTERFACE_STATE.md`
  - Scope note: M1 is now closed on a no-new-API composition verdict, M2 is now closed on grouped `cx.data().invalidate_query*`, and remaining work is closeout / maintenance only
- Local-state architecture (closed contract-decision lane):
  - Workstream: `docs/workstreams/local-state-architecture-fearless-refactor-v1/DESIGN.md`
  - Closeout: `docs/workstreams/local-state-architecture-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-16.md`
  - Purpose: record why the long-term `LocalState<T>` contract stays model-backed in v1, keep
    `AppUiRawModelExt::raw_model::<T>()` as the explicit raw-model seam, and name the evidence
    required before reopening a narrower storage-model lane.
- Local-state facade boundary hardening (closed narrow follow-on):
  - Workstream: `docs/workstreams/local-state-facade-boundary-hardening-v1/DESIGN.md`
  - Inventory: `docs/workstreams/local-state-facade-boundary-hardening-v1/SURFACE_INVENTORY_2026-03-16.md`
  - Closeout: `docs/workstreams/local-state-facade-boundary-hardening-v1/CLOSEOUT_AUDIT_2026-03-16.md`
  - Purpose: translate the O1 decision into a hardened public facade by classifying the explicit
    raw-model seam (`AppUiRawModelExt::raw_model::<T>()`), `LocalState::{model, clone_model}`,
    `LocalState::*_in(...)`, and helper-context bridge surfaces without changing the storage model.
- Current 0.1 building blocks:
  - View runtime + hooks + typed unit actions (golden path): `ecosystem/fret` (`View`, `AppUi`, `fret::actions!`)
  - Derived state (selectors/computed): `ecosystem/fret-selector`
  - Async resources (loading/error/cache/invalidation): `ecosystem/fret-query`
- Current 0.1 startup/import reminder:
  - app-facing imports live under `use fret::app::prelude::*;`
  - default native startup uses `FretApp::new(...).window(...).view::<MyView>()?.run()`
- Keyed row payloads (default when rows are view-owned): `fret::payload_actions!` + `ui::for_each_keyed(...)` + `.action_payload(...)`, with `cx.actions().local(&rows_state).payload_update_if::<A>(...)` as the default row write path.
- Current 0.1 entrypoints:
  - `LocalState<T>` / `LocalState<Vec<_>>` - default for view-owned state, including starter keyed lists.
  - Keep one or two trivial locals inline; once a view owns several related `LocalState<T>` slots, prefer a small `*Locals` bundle with `new(cx)` and optional `bind_actions(&self, cx)`.
  - `cx.actions().locals_with((...)).on::<A>(|tx, (...)| ...)` - default transaction form inside that bundle for typed UI actions coordinating view-owned `LocalState<T>` slots.
  - `cx.actions().transient::<A>(...)` - default when the real work must happen with `&mut fret_runtime::Application` in `render()`.
  - `cx.actions().models::<A>(|models| ...)` - drop down when coordinating shared `Model<T>` graphs (cross-view ownership).
- widget-local `.action(...)` / `.action_payload(...)` / `.listen(...)` - use this only when a control exposes activation glue rather than a narrower widget-owned app-facing helper. Import `use fret::app::AppActivateExt as _;` explicitly for that bridge; raw `on_activate*` helper families stay component/advanced-oriented.
  - Treat raw `on_action_notify` / `on_payload_action_notify` as advanced shorthands; `on_action`, `on_payload_action`, and the former single-model aliases are deleted, so keep first-contact docs and templates focused on the default entrypoints above plus keyed-row payload binding. The remaining in-tree examples are cookbook-only host-side categories (toasts, background scheduling, RAF effects).
- Surface taxonomy:
  - **Default**: `hello`, `simple-todo`, `todo`, plus stable cookbook lessons
  - **Comparison**: `simple_todo_v2_target` and other evidence-oriented side-by-side samples
  - **Advanced**: gallery, viewport/interop, docking, renderer, maintainer harnesses
- Upgrade guidance (app authors): `docs/fearless-refactoring.md`
- Authoring golden path: `docs/authoring-golden-path.md`
- Integration guidance:
  - Async fetch (tokio/wasm): `docs/integrating-tokio-and-reqwest.md`
  - Persistence (sqlite/sqlx): `docs/integrating-sqlite-and-sqlx.md`
  - Service injection + subtree overrides: `docs/service-injection-and-overrides.md`

## Recommended reading order (for a new contributor or AI agent)

1. `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md` and
   `docs/workstreams/fret-vnext-architecture-refactor-v1/DESIGN.md` — current target and execution order.
2. `docs/adr/0334-*.md` through `docs/adr/0338-*.md`, plus
   `docs/adr/IMPLEMENTATION_ALIGNMENT.md` — accepted target contracts and honest code state.
3. `docs/architecture.md` — what Fret is, what it is not, and how crates fit together.
   - Repository layout (core vs ecosystem): `docs/repo-structure.md`
4. `docs/golden-architecture.md` — module closure index (docs/ADRs/code/tests entry points).
5. `docs/ui-closure-map.md` — closure-oriented UI subsystem map (overlays/transform/clip/a11y/docking).
6. `docs/runtime-contract-matrix.md` — a compact map of target and current runtime contracts.
7. `docs/roadmap.md` — priorities, decision gates, and milestones.
8. `docs/shadcn-declarative-progress.md` — shadcn/ui v4 parity and the declarative-only migration tracker.
9. `docs/action-hooks.md` — current mechanism evidence for moving interaction policy out of `fret-ui`.
10. `docs/component-authoring-contracts.md` — current 0.1 component API evidence; check it against ADR 0334 before use.
11. `docs/adr/README.md` — module-oriented ADR index (where to find the relevant contracts fast).
   - Tip: ADRs marked `Status: Proposed` are “decision gates” and should be treated as changeable until accepted.
12. `docs/repo-ref.md` — pinned local reference sources (where to read upstream code without version drift).
13. `docs/dependency-policy.md` — dependency and MSRV policy (how we keep contracts portable).
14. `docs/todo-tracker.md` — review-driven TODO list (action items linked back to ADRs).
15. `docs/workstreams/action-first-authoring-fearless-refactor-v1/POST_V1_ENDGAME_SUMMARY.md` — historical 0.1 authoring evidence.
16. `docs/workstreams/local-state-architecture-fearless-refactor-v1/DESIGN.md` and `docs/workstreams/local-state-architecture-fearless-refactor-v1/CLOSEOUT_AUDIT_2026-03-16.md` — historical evidence for the superseded `LocalState<T>` contract.
17. `docs/known-issues.md` — common diagnostics and current platform limitations.
18. Archived MVP planning docs (historical): `docs/archive/mvp.md`, `docs/archive/mvp/active-plan.md`, `docs/archive/mvp-archive.md`
19. Historical/current-mechanism ADR deep dives (pick by subsystem and check supersession metadata):
   - UI execution model: `docs/adr/0028-declarative-elements-and-element-state.md`
   - Component authoring: `docs/adr/0039-component-authoring-model-render-renderonce-and-intoelement.md`
   - Ownership/data flow: `docs/adr/0031-app-owned-models-and-leasing-updates.md`
   - Scheduling/observability: `docs/adr/0034-timers-animation-and-redraw-scheduling.md`, `docs/adr/0036-observability-tracing-and-ui-inspector-hooks.md`
   - Color/compositing: `docs/adr/0040-color-management-and-compositing-contracts.md`
   - Drag & drop / clipboard: `docs/adr/0041-drag-and-drop-clipboard-and-cross-window-drag-sessions.md`
   - Text + SDF: `docs/adr/0029-text-pipeline-and-atlas-strategy.md`, `docs/adr/0030-shape-rendering-and-sdf-semantics.md`
   - Docking + multi-window: `docs/adr/0013-docking-ops-and-persistence.md`, `docs/adr/0017-multi-window-display-and-dpi.md`

## Current 0.1 Code Entry Points (Migration Evidence)

These paths are runnable characterization anchors. ADR 0338, not their current location, defines
their target owner; U20-U23 remove the superseded owners after migration.

- End-to-end demo wiring (effects → runner → render): [apps/fret-examples/src/components_gallery.rs](../apps/fret-examples/src/components_gallery.rs)
  - Run: `cargo run -p fretboard-dev -- dev native --bin components_gallery`
- Starter todo public proof surface (default app lane, no selector/query): [apps/fret-examples/src/simple_todo_demo.rs](../apps/fret-examples/src/simple_todo_demo.rs)
  - Run: `cargo run -p fretboard-dev -- dev native --bin simple_todo_demo`
- Todo app “golden path” (richer third-rung product baseline; shadcn + bootstrap + selector/query seams): [apps/fret-examples/src/todo_demo.rs](../apps/fret-examples/src/todo_demo.rs)
  - Run: `cargo run -p fretboard-dev -- dev native --bin todo_demo`
- Default starter template generator (second rung, no selector/query): `fretboard new simple-todo --name my-simple-todo`
  - Guide: [docs/first-hour.md](./first-hour.md)
- Richer todo template generator (third-rung product baseline with deletable selector/query slices): `fretboard new todo --name my-todo`
  - Guide: [docs/examples/todo-app-golden-path.md](./examples/todo-app-golden-path.md)
- Windows build speed note: prefer `fretboard-dev dev native ...` (defaults to `--profile dev-fast` on Windows).
- Docking + viewport + overlays conformance harness (ADR 0072): [apps/fret-examples/src/docking_arbitration_demo.rs](../apps/fret-examples/src/docking_arbitration_demo.rs)
  - Run: `cargo run -p fretboard-dev -- dev native --bin docking_arbitration_demo`
  - Checklist: [docs/docking-arbitration-checklist.md](./docking-arbitration-checklist.md)
- Default app plot demo (FretApp + View): [apps/fret-examples/src/plot_declarative_demo.rs](../apps/fret-examples/src/plot_declarative_demo.rs)
- Manual plot harnesses (driver-level declarative panels): [apps/fret-examples/src/plot_demo.rs](../apps/fret-examples/src/plot_demo.rs)
- Manual plot stress harness (desktop-only): [apps/fret-examples/src/plot_stress_demo.rs](../apps/fret-examples/src/plot_stress_demo.rs)
- A11y manual acceptance checklist (overlays + demo): [docs/a11y-acceptance-checklist.md](./a11y-acceptance-checklist.md)
- App runtime (effects + models + commands): [crates/fret-app/src/app.rs](../crates/fret-app/src/app.rs)
- Desktop runner (integrated example; winit window lifecycle + scheduling): [crates/fret-launch/src/runner/mod.rs](../crates/fret-launch/src/runner/mod.rs)
  - Crate boundaries (ADR 0092): [docs/adr/0092-crate-structure-core-backends-apps.md](./adr/0092-crate-structure-core-backends-apps.md)
- UI runtime substrate (UiTree + declarative bridge): [crates/fret-ui/src/tree/mod.rs](../crates/fret-ui/src/tree/mod.rs) and [crates/fret-ui/src/declarative/](../crates/fret-ui/src/declarative/)
- Docking surface and policy-heavy host: [ecosystem/fret-docking/src/facade.rs](../ecosystem/fret-docking/src/facade.rs), [ecosystem/fret-docking/src/dock/declarative.rs](../ecosystem/fret-docking/src/dock/declarative.rs)
- Renderer (display list → wgpu pipelines; SDF AA lives here): [crates/fret-render-wgpu/src/renderer/mod.rs](../crates/fret-render-wgpu/src/renderer/mod.rs)

## Repository references

These upstream repositories are used as non-normative reference sources (design + implementation vocabulary):

- Zed/GPUI: https://github.com/zed-industries/zed
- GPUI component experiments: https://github.com/zed-industries/zed
- Godot editor workflows: https://github.com/godotengine/godot

If you want local, pinned snapshots for alignment work, see `docs/repo-ref.md`.

These references are not required to build Fret, but they are helpful when validating architectural decisions.
