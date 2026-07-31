---
name: fret-app-ui-builder
description: "This skill should be used when the user asks to \"build a Fret app UI\", \"refactor an existing Fret UI\", \"pick a theme/tokens baseline\", or \"compose a workbench surface\". It keeps app work honest during the vNext migration and provides design, polish, and evidence workflows for explicitly named internal probes."
---

# Fret app UI builder

Use this skill for product-level UI composition only after classifying whether the request targets a
supported consumer path or an internal migration probe.

## Current vNext status

Fret does not currently ship a supported startup-to-root application path. The legacy public and
maintainer scaffold commands are deleted, existing cookbook/gallery applications are frozen 0.1
behavior probes, and registry publication is closed. U22 owns the next scaffold after the facade,
native/web hosts, examples, and external compile fixture agree.

Before U22:

- do not generate a new application or restore a deleted template;
- do not teach an existing cookbook, gallery, or demo module as public authoring guidance;
- do not introduce another state wrapper, compatibility prelude, or app-local bridge to make a
  frozen recipe appear current;
- use a named internal probe only when the user explicitly wants migration or visual verification;
- treat a missing public startup path as a framework blocker, not as a documentation gap.

## When to use

- Refactor or visually polish an explicitly named in-tree migration probe.
- Establish a design direction, theme baseline, density, or interaction evidence independent of the
  authoring API generation.
- Build a vertical vNext workbench slice after its facade and host path exists.
- Turn a request for a new application into a precise U15/U22/U24 blocker or implementation slice
  while the public path is unavailable.

Use `fret-framework-consumer-audit` when the goal is to measure authoring friction. Use
`fret-shadcn-source-alignment`, `fret-material-source-alignment`, or `fret-ui-review` when the target
is an existing component or UI surface rather than an application composition contract.

## Inputs to collect

- Consumer status: new external application, final vNext path, or named internal migration probe.
- Surface: editor workspace, settings, data table, content view, or another explicit screen.
- Design direction: scheme, density, typography, contrast, motion tolerance, and differentiation.
- Primary flows: commands, forms, overlays, docking, async work, or data-heavy interaction.
- Ownership pressure: persistent view state, exact Resource, frame-local value, or an unresolved
  contract that must be routed back to the framework.
- Required evidence: compile fixture, focused test, diagnostic bundle, screenshot, layout sidecar,
  or performance probe.

## Quick start

Run the current facade-only consumer proof first:

- `python3 tools/test_vnext_facade_authoring.py`

This proves only that the bounded public nouns can be consumed through `fret`; it does not prove
Window startup, root publication, host composition, or a usable application. If the request needs
those capabilities before U22, record that as the result and work on the owning architecture unit
instead of fabricating an app path.

## Workflow

### 1) Classify the lane before editing

- **New consumer app before U22:** do not author the app. Identify the first missing startup-to-root
  contract and route it to the active vNext workstream.
- **Named internal probe:** keep the probe explicitly non-public, preserve its behavior evidence,
  and avoid widening frozen API use.
- **Final vNext consumer path:** use only the facade, host, state, and publication contracts accepted
  by the current ADRs and compile fixtures.

### 2) Lock a one-minute design brief

Write down:

- three to five product keywords;
- the first screen or workflow that must feel correct;
- density, keyboard/mouse modality, and viewport constraints;
- one differentiation hook;
- the evidence that will prove the result.

Read only the API-independent references needed for the task:

- `references/mind-models/mm-design-direction.md`
- `references/mind-models/mm-theme-and-tokens.md`
- `references/mind-models/mm-a11y-and-testid.md`
- `references/mind-models/mm-overlays-and-focus.md`
- `references/mind-models/mm-diagnostics-and-regression-gates.md`
- `references/polish/polish-pass.md`
- `references/theme/token-groups.md`
- `references/theme/editor-presets.md`

The deleted recipe and state-model notes described the frozen 0.1 implementation. Recovering them
from Git is historical research, not permission to use them as current guidance.

### 3) Keep ownership explicit

For vNext work, durable user state belongs to `Entity<View>` or an exact Resource. Handler code is
publication-owned, advanced element data is frame-local, and code-free interaction state belongs to
the atomic Window product. If the current implementation cannot express that split, stop and fix the
owner contract; do not add a generic retained container or compatibility helper in app code.

For a frozen internal probe, preserve its current ownership shape only as migration evidence. Do not
copy that shape into another app or describe it as the framework recommendation.

### 4) Compose one vertical surface

- Choose one shell and one primary interaction flow.
- Keep one scroll owner per pane and stable identity for repeated or virtualized items.
- Reuse the behavior outcome of an existing first-party probe only after checking its status in
  `docs/examples/README.md`; internal source is evidence, not public API.
- Add stable `test_id` values before the surface grows.
- Keep interaction policy in the eventual component/recipe owner, not in `crates/fret-ui`.

### 5) Prove behavior before polish

- Use focused compile/tests for ownership and authoring contracts.
- Use `capture_layout_sidecar` for clipping, stretch, and viewport ownership.
- Use `capture_screenshot` for visible hierarchy, spacing, focus rings, and chrome.
- Use `capture_bundle` for focus restore, dismissal, commands, and multi-step interaction.
- Use a performance probe for large tables, virtualized views, or worst-frame claims.

### 6) Apply visual polish last

Use the retained design and polish references for tokens, typography, density, contrast, focus
visibility, and reduced motion. The style generator may suggest a token baseline:

- `python3 .agents/skills/fret-app-ui-builder/scripts/stylegen.py --suggest "dark compact editor"`

Token output is visual input, not proof that a current application authoring path exists.

## Examples

- **New application request before U22:** run the facade fixture, identify the missing host/startup
  contract, and propose or implement the owning vNext unit. Do not create a legacy app.
- **Existing gallery polish:** state that the target is a frozen behavior probe, make the smallest
  visual/interaction change, and leave diagnostic evidence without exporting its authoring pattern.
- **Post-U22 workbench:** start from the compile-checked generated application, add one realistic
  workflow, and report any framework-owned friction rather than hiding it in app helpers.

## Troubleshooting

- **The user asks for a runnable new app now:** explain that the supported path is intentionally
  closed and route work to facade/host/scaffold completion.
- **An internal recipe requires frozen state/context types:** treat it as migration debt; do not add
  another adapter.
- **Visual changes keep regressing:** move stable decisions into tokens or the real recipe owner and
  add a layout/screenshot gate.
- **Automation cannot select the UI reliably:** add stable `test_id` values and use
  `fret-diag-workflow`.

## Evidence anchors

- Public status: `README.md`, `docs/examples/README.md`
- vNext authoring contract: `docs/adr/0334-public-authoring-and-element-lowering-v2.md`
- vNext topology and host contract: `docs/adr/0338-vnext-crate-topology-and-host-boundaries.md`
- Active plan: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`
- Facade-only fixture: `tools/test_vnext_facade_authoring.py`
- Design direction: `references/mind-models/mm-design-direction.md`
- Polish pass: `references/polish/polish-pass.md`
- Diagnostics workflow: `.agents/skills/fret-diag-workflow/SKILL.md`

## Common pitfalls

- Restoring a deleted scaffold because a UI request needs a runnable shell.
- Treating an in-tree behavior probe as a supported consumer example.
- Hiding an ownership or host gap behind app-local glue.
- Polishing a large surface before one vertical flow has compile and interaction evidence.
- Turning temporary migration APIs into permanent skill guidance.

## Related skills

- `fret-framework-consumer-audit`
- `fret-framework-maintainer-guide`
- `fret-workstream-lifecycle`
- `fret-external-app-mode`
- `fret-diag-workflow`
- `fret-ui-review`
- `fret-shadcn-source-alignment`
