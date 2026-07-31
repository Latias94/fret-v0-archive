---
name: fret-release-check-and-publish
description: 'This skill should be used when the user asks to "prepare a release", "publish crates", "debug release-plz failures", or "validate release-plz config/workflows". Enforces the vNext publication freeze first, then provides U17 release-wave preflight and publishing guidance.'
---

# Fret release check and publish

Use this skill when the task is about preparing, validating, or troubleshooting a Fret release
wave. Registry publication is frozen while U17 is open; the skill must not recreate a publish
workflow or advise an actual publish before the active vNext plan closes that gate.

## When to use

- You are preparing a new workspace release wave.
- `release-plz` is failing in CI and you need to find the blocking issue.
- You need to check which crates should be in scope for publishing.
- You need to validate `release-plz.toml`, version groups, or release workflow permissions.
- You need to determine whether publishing is currently allowed at all.

## Inputs to collect (ask the user)

- Which release scope is intended (single crate, crate group, full wave)?
- Is this a dry-run/preflight, or are we actually trying to publish?
- Are versions expected to move in lockstep, or should there be multiple version groups?
- Which CI/workflow run is failing, and what is the exact error surface?
- Do we need local evidence artifacts (publish order, planning output, dry-run commands)?

Defaults if unclear:

- Read the active vNext workstream first.
- While U17 is open, treat `release-plz.toml` and closure output as migration inventories and keep
  registry publication unavailable.
- After U17 explicitly opens publishing, start with a dry-run/preflight and make scope explicit.

## Smallest starting point (one command)

- `python3 tools/check_workstream_state.py`

## Quick start

1. Read the active vNext release state and the relevant reference note.
2. If U17 is open, preserve the publication freeze and report closure debt only.
3. If U17 authorizes publishing, make the exact wave explicit and run local preflight.
4. Capture closure/order and workflow evidence so the result is reproducible.

## Workflow

### 0) Read the relevant reference note first

Use these notes to keep the main skill lean:

- Preflight commands, CI flow, and SemVer check boundaries:
  - `.agents/skills/fret-release-check-and-publish/references/release-preflight-checklist.md`
- vNext wave rules and release-task outputs:
  - `.agents/skills/fret-release-check-and-publish/references/vnext-release-wave.md`

Also read the U17 unit and current release gap in:

- `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md`

### 1) Enforce the publication disposition

If U17 is not complete:

- do not publish, create a release PR, add registry credentials, or recreate an automated publish
  workflow;
- treat closure failures and the current `release-plz.toml` contents as migration debt;
- return the blockers and the owning future unit instead of weakening the gate.

Only continue with the remaining steps when the active plan explicitly permits U17 execution.

### 2) Define release scope explicitly

Before changing config or rerunning CI:

- decide which crates are in scope,
- confirm whether they should publish together,
- keep apps/demos/tooling out of the publish wave unless intentionally required.

### 3) Run local preflight before CI

At minimum, validate:

- publishable manifests,
- dependency version requirements,
- closure/order of the release wave,
- `release-plz` planning output.

### 4) Treat CI as execution, not discovery

By the time CI runs, you should already know:

- the intended release scope,
- the expected publish order,
- the version-group policy,
- the likely failure surface if credentials or permissions are wrong.

### 5) Leave bounded release evidence

Keep the release task reviewable by leaving:

- exact commands used,
- planning output or reproducible planning command,
- publish-order evidence,
- the workflow/config files that define release behavior.

## Definition of done (what to leave behind)

- Before U17: publication remains unavailable, current closure debt is named, and no registry
  credential or publish workflow is introduced.
- During U17: the 3-pack is closure/order repro, CI-ready gate, and planning evidence.
- The final package disposition, exact wave, closure order, credentials, and canonical workflow are
  validated together before any irreversible publish.
- If publishing is authorized: the release PR is merged and the publish job completes.

## Examples

- Example: debug a `release-plz` failure
  - User says: "release-plz failed—what do we fix?"
  - Actions: run preflight, identify manifest/version-group/workflow issues, and verify publish permissions.
  - Result: a clear fix list before re-running CI.

## Common pitfalls

- Treating CI as the first place to discover release scope.
- Recreating a deleted publish workflow while U17 is still open.
- Publishing crates with path-only internal dependencies and no crates.io version requirement.
- Letting version groups drift without writing the intended policy down.
- Mixing demos/apps/tooling into the publish whitelist by accident.

## Troubleshooting

- Symptom: publish fails due to missing credentials.
  - Fix: confirm CI secrets/permissions first, then rerun bounded preflight.
- Symptom: workspace versioning becomes inconsistent.
  - Fix: use the configured version-group rules; avoid ad-hoc per-crate bumps.

## Evidence anchors

- `release-plz.toml`
- `.github/workflows/release-guards.yml`
- `STRATEGY.md`
- `docs/workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md`
- `tools/release_closure_check.py`
- This skill’s references:
  - `.agents/skills/fret-release-check-and-publish/references/release-preflight-checklist.md`
  - `.agents/skills/fret-release-check-and-publish/references/vnext-release-wave.md`

## Related skills

- `fret-framework-maintainer-guide`
- `fret-diag-workflow`
- `fret-boundary-checks`
