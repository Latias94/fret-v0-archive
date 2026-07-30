---
type: "Verification Evidence"
title: "vNext publication freeze checkpoint"
description: "Verifies that transitional release automation and registry credentials remain absent until U17 introduces a coherent vNext wave."
timestamp: 2026-07-30T19:55:50Z
record_id: "e5e7897b8efe468a8cb37c91ec5cd8a5"
resource: ".github/workflows"
tags: ["fret", "vnext", "u17", "release"]
status: "verified"
producer_id: "codex-vnext-integration"
run_id: "2026-07-31-publication-freeze"
related_plan: "docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md"
git_branch: "refactor/fret-vnext-architecture"
verified_by: "workflow source scan; workstream check; ADR graph; vNext topology"
---

# Verification

This checkpoint verifies the pre-U17 safety state. It does not claim that the transitional
`release-plz.toml` package set is coherent or ready for publication.

# Result

- The legacy `.github/workflows/release-plz.yml` automation is absent. A push to `main` or manual
  workflow dispatch can no longer invoke `release-plz release` or create a release PR for the
  transitional 0.1 graph.
- No active workflow names `CARGO_REGISTRY_TOKEN`, `release-plz/action`, or a release command.
- `release-plz.toml` remains a bounded migration inventory. It grants no CI publication authority
  and must be replaced atomically by U17 rather than incrementally treated as the vNext graph.
- Historical v0.1 release evidence remains explicitly historical and outside the current public
  documentation entry graph.

# Evidence

- `rg -n "CARGO_REGISTRY_TOKEN|release-plz/action|command:[[:space:]]+release([[:space:]]|$)" .github/workflows`:
  expected no matches.
- `python3 tools/check_workstream_state.py`: 5 workstream manifests validated.
- `python3 tools/check_adr_supersession.py`: passed.
- `python3 tools/check_vnext_topology.py`: 105 packages classified and 22 app-only profiles
  validated.
- `git diff --check`: passed.

# Follow-up

U17 must introduce the release workflow, registry credentials, final package disposition, exact
internal dependency wave, resumable registry ledger, and registry-only consumer proof as one
reviewable release-authority change.

# Citations

- [Crate topology and release-wave contract](../../../../adr/0338-vnext-crate-topology-and-host-boundaries.md)
- [U17 release unit](../../../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md#u17-vnext-v1-handoff)
- [Current unit checklist](../../../../workstreams/fret-vnext-architecture-refactor-v1/TODO.md)
