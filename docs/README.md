# Fret Documentation

Fret is converging on a vNext architecture. The accepted target is partially implemented, while the
0.1 application surface remains runnable only as migration and behavior evidence. Do not infer that
an API or crate is current merely because its documentation still exists.

## Current Status

The ordinary public control-plane vocabulary is frozen to twelve nouns:

- `Entity`, `View`, `ViewCx`, `UpdateCx`
- `RenderOnce`, `ComponentCx`, `IntoElement`
- `Resource`, `Extension`, `ExtensionPoint`
- `Task`, `Subscription`

The competing 0.1 authoring, state, extension, bootstrap, launch, framework, and UI-kit generations
remain only until their consumers migrate and the deletion units close. They are migration inputs,
not parallel public vocabulary.

Read [implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md) before relying on any vNext
surface. Accepted means the target contract is frozen; it does not mean the implementation is
complete.

## Start Here

For prospective framework users:

- [README](../README.md) for product positioning and release honesty.
- [Example status](./examples/README.md) for the distinction between internal probes and public
  onboarding. There is no supported copyable application path on this branch until U22.
- [Known issues](./known-issues.md) for current platform limitations.

For contributors:

- [Architecture](./architecture.md) for system boundaries.
- [ADR index](./adr/README.md) for active contract owners and decision discovery.
- [Implementation alignment](./adr/IMPLEMENTATION_ALIGNMENT.md) for honest contract/code state.
- [Golden architecture](./golden-architecture.md) for code and test entry points.
- [Dependency policy](./dependency-policy.md) and [repository structure](./repo-structure.md) for
  crate boundaries.

For the active refactor:

- [vNext plan](./plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) for ordering and exit
  criteria.
- [vNext workstream](./workstreams/fret-vnext-architecture-refactor-v1/) for current execution
  state and evidence.
- [Strategy](../STRATEGY.md) for product scope and validation thresholds.

## Authority

The [ADR authority rules](./adr/README.md#authority) own contract conflict resolution. Public guides
describe only the current consumable surface; the active plan and workstream own delivery order;
historical workstreams, audits, plans, and wiki shards are context only.

The characterized layout, input, focus, text, semantics, paint, rendering, docking, and diagnostics
mechanisms remain valuable unless a current ADR changes their observable contract.

## Contract Maps

- [UI closure map](./ui-closure-map.md): subsystem contracts, code, and behavior evidence.
- [Repository reference policy](./repo-ref.md): pinned, non-normative upstream sources.

Application ecosystem topics such as Plot remain outside the current architecture-critical path.
Their documents are discoverable by repository search but are intentionally absent from this start
page.

## Documentation Layers

Fret documentation has three ownership layers:

1. **Public truth**: root README, architecture, and current release guides. These either compile
   against the supported release or state explicitly that no supported path exists.
2. **Contracts**: ADRs plus the compact implementation alignment view. ADRs hold stable decisions,
   not implementation journals.
3. **Execution memory**: plans, workstreams, audits, archives, and engineering wiki shards. These
   preserve evidence but do not appear in default user navigation.

The [workstream index](./workstreams/README.md) explains lifecycle and discovery without maintaining
a manual catalog of thousands of historical files. The [engineering memory index](./knowledge/engineering/index.md)
exposes current rollups while immutable legacy shards remain available for forensic lookup.

## Governance Rules

- Keep one owner for every fact. Do not copy volatile counts between documents.
- Link to machine state rather than pasting command output or generated inventories.
- Move execution detail out of ADRs and public guides.
- Delete duplicate tutorials, orphan examples, superseded plans, and redundant journals once a
  canonical replacement exists and active references are updated.
- Keep accepted and superseded ADRs as decision evidence; old does not automatically mean useless.
- Keep historical workstreams out of default navigation and agent startup context.
- Public examples, crate rustdoc, the facade, and scaffold must switch API generations atomically.

Repository search is the complete historical index:

```bash
rg --files docs/adr | sort
rg --files docs/workstreams | rg 'WORKSTREAM.json|FINAL_STATUS|CLOSEOUT'
rg -n "search terms" docs
```

## Command Conventions

Run commands from the repository root. Prefer `cargo nextest run` for Rust tests and `cargo fmt` for
formatting. `fretboard` currently exposes project utilities, while repository-only demos,
diagnostics catalogs, and maintenance flows use `fretboard-dev`. Application scaffolding is
intentionally unavailable until U22 ships one compile-checked vNext path.

## Current architecture reassessment

The [October rendering reassessment](./audits/rendering-architecture-reassessment-2026-10.md) grounds [ADR 0345](./adr/0345-incremental-window-products-and-scene-execution.md) and the active plan’s U26-U29. These are accepted targets; read implementation alignment for current code status.
