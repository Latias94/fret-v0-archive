---
type: Current State
title: Engineering Memory Index
tags: fret,engineering-memory
timestamp: 2026-07-29
---

# Engineering Memory Index

This bundle is continuity memory for long-running engineering work. It is not public framework
documentation and does not replace ADRs, plans, tests, or workstream state.

## Current Pointers

- [Derived current state](current-state.md)
- [Derived chronological log](log.md)
- [Current vNext registration](registry/2026-07/2026-07-29T155104Z-fret-vnext-architecture-refactor-v1-5259452f5b4840c8a69a06378ba5f0ff.md)
- `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json`

`current-state.md` and `log.md` are generated rollups. Do not edit them directly.

## Storage Model

- `registry/`: immutable work-lane registration snapshots.
- `progress/`: immutable implementation checkpoints.
- `sessions/`: immutable handoffs needed for continuity.
- `subagents/`: immutable distilled audit findings.
- `verification/`: immutable test or benchmark evidence.
- `legacy/`: snapshots preserved before generated rollups replaced old hand-written views.

Legacy shards remain searchable evidence but are intentionally not enumerated here. Use the derived
views or search for a specific decision, failure, or unit:

```bash
rg -n '<term>' docs/knowledge/engineering
```

## Write Policy

Create a shard only at a unit, decision, verification, blocker, or handoff boundary. Do not create a
new progress file for every small commit. Register mutable external work through its
`WORKSTREAM.json` instead of copying live TODO state into memory.

After integrating new shards, render and validate the bundle:

```bash
python3 "$HOME/.codex/skills/engineering-wiki-memory/scripts/wiki_memory.py" render \
  --root docs/knowledge/engineering --owner <integration-owner>
python3 "$HOME/.codex/skills/engineering-wiki-memory/scripts/wiki_memory.py" validate \
  --root docs/knowledge/engineering
```
