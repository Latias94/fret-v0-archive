# Workstreams

Workstreams are execution memory, not public framework documentation. They preserve plans,
checkpoints, evidence, and closeout records for bounded engineering lanes. Start with the public
documentation in `docs/README.md` when learning or using Fret.

## Current Repository-Wide Lane

The sole cross-cutting execution priority is the vNext architecture refactor:

- `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/DESIGN.md`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/TODO.md`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/MILESTONES.md`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md`

Other lanes may remain useful as mechanism or product evidence, but they do not override this plan.

## Authority

Read workstream material in this order:

1. An accepted ADR owns a stable cross-crate decision.
2. The current repository-wide plan owns sequencing and destructive migration boundaries.
3. `WORKSTREAM.json` owns a lane's current state and first-open document set.
4. A closeout record owns the final result of a closed lane.
5. `TODO.md`, `MILESTONES.md`, and `HANDOFF.md` are mutable execution aids only while a lane is
   active. They do not remain current guidance after closeout.

Historical API names in closed workstreams are evidence, not supported authoring guidance.

## Lifecycle

- `active`: current execution is allowed. Keep the TODO and evidence current.
- `maintenance`: retained as a narrow oracle or support lane, not a broad feature roadmap.
- Closing a lane removes its `WORKSTREAM.json`; its closeout becomes the final authority.
- A directory without `WORKSTREAM.json` is archival by default. Add a new current manifest only
  when the lane genuinely resumes.

Do not mark a stale lane active merely to preserve its history. Do not create a follow-on inside a
closed lane; create a narrower workstream and link back to the closeout.

## Layout

- Dedicated lanes live in `docs/workstreams/<slug>/`.
- Compact single-file notes live in `docs/workstreams/standalone/`.
- A dedicated lane should have one `WORKSTREAM.json` before it becomes active or maintenance work.
- Detailed progress logs belong in immutable engineering-memory records, not in ever-growing ADRs
  or workstream indexes.

The repository intentionally has no hand-maintained directory catalog. Closed and manifestless
lanes are discovered on demand instead of being injected into normal maintainer or agent context.

## Discovery

Validate structured lane state:

```bash
python3 tools/check_workstream_state.py
```

List current lanes:

```bash
find docs/workstreams -name WORKSTREAM.json -print0 \
  | xargs -0 jq -r '[.status, .updated, .slug] | @tsv' \
  | sort
```

Find a historical lane or decision:

```bash
rg -n '<term>' docs/workstreams docs/adr docs/knowledge/engineering
git log --follow -- docs/workstreams/<path>
```

## Retention And Deletion

Keep stable decisions, unique failure evidence, canonical closeouts, and behavior or performance
oracles that still constrain vNext. Exclude closed lanes from default navigation and source-policy
scans.

A historical execution file may be deleted when all of the following hold:

- its lane has an authoritative closeout;
- it contains no unique decision or failure evidence;
- current docs and manifests do not link to it;
- any still-valid conclusion has moved to an ADR, closeout, test, or immutable memory record.

Git history is the recovery path for deleted migration logistics. It is not a reason to keep every
temporary TODO, backport plan, journal, or generated inventory in the live tree.
