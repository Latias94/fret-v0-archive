---
type: "Verification Evidence"
title: "vNext U8-U9 governed refactor checkpoint"
description: "Verifies panic-isolated legacy typed-state teardown, bounded migration gates, external authoring fixtures, and the simplified vNext documentation graph without closing U8 or U9."
timestamp: 2026-07-30T12:11:34Z
record_id: "ff23b785b0a94b078462ecaccbc5decd"
resource: "docs/workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md"
tags: ["fret", "vnext", "u8", "u9", "documentation-governance"]
status: "verified"
producer_id: "codex-vnext-integration"
run_id: "2026-07-30-u8-u9-governed-checkpoint"
related_plan: "docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md"
git_branch: "refactor/fret-vnext-architecture"
verified_by: "fret-ui 1341/1341; legacy policy 22/22; retention 170/170"
supersedes: ["cb2ed61747e14bdc91dc1293c6b31539", "80b4b79f7ac9435e8d1190d1ab0d6251"]
---

# Verification

This successor replaces both prior checkpoint records with the final observed results for the
current integration. It verifies a safe partial U8/U9 checkpoint and the documentation-governance
reset; it does not close either unit.

# Result

- `WindowElementState` no longer implements `Drop` or directly retains raw typed boxes. Each of the
  two temporary typed-state maps uses a private per-value carrier that catches destructor panics,
  so ordinary state destruction, stale-frame advancement, and explicit Window publication teardown
  all continue after a user destructor panics. The carrier is migration safety, not the final U9
  owner model.
- The production retention gate reports 132 exact retained fields, 18 owners, and exactly two
  temporary debts: `WindowElementState.next_state` and `WindowElementState.rendered_state`.
  Zero-debt mode rejects those two coordinates and no others.
- Runtime and UI publication tests cover exact placement identity, tear-out, candidate retirement,
  Window shutdown, sticky restart reasons, and panic-isolated cleanup. The retained virtual-list
  host state remains in a sealed two-frame kernel store.
- The root facade and downstream fixtures exercise the vNext authoring nouns without requiring a
  second feature or prelude. The old authoring generation remains frozen migration surface.
- The legacy gate is now one bounded aggregate scanner with 22 tests. Its contract binds rule
  patterns, path/masking policy, semantic probes, and normalized ASTs for the critical scan and
  delta functions. Generic local `Model<T>` or `AppUi<T>` definitions and prose are not classified
  as legacy API usage.
- Public documentation now has one vNext-oriented navigation graph. Redundant audits, generated
  parity journals, obsolete root plans, historical test ledgers, and unneeded workstream execution
  files were removed; Git and immutable Wiki records preserve the useful historical evidence.

# Evidence

- `cargo nextest run -p fret-ui --lib`: 1,341 passed.
- `cargo nextest run -p fret-runtime --test view_publication`: 38 passed.
- `cargo nextest run -p fret-ui --test window_ui_publication`: 23 passed.
- `cargo nextest run -p fret --no-default-features`: 77 passed.
- `cargo nextest run -p fret-node --lib -E 'test(/surface_policy/)'`: 24 passed.
- `cargo clippy -p fret-ui --lib --features diagnostics -- -D warnings`: passed.
- `python3 tools/test_vnext_authoring.py`: 8 passed; the facade-only downstream fixture passed.
- `python3 tools/test_legacy_surface_policy.py`: 22 passed; the monotonic comparison against
  `7c9c5362d2e275badd59a57f64657204a60c0638` passed.
- `python3 tools/test_check_code_retention_zones.py`: 170 passed; the production policy passed with
  exactly two declared debts and zero-debt mode rejected exactly those two debts.
- Formatting, layering (104 package roles), topology (105 classified packages), ADR ownership,
  workstream state, skill anchors, CI wiring, boundary tests, and whitespace gates passed.

# Follow-up

Delete both generic typed-state maps by splitting persistent state into `Entity<View>` or exact
Resources, user callbacks into owner/epoch-aware publication bindings, provider and advanced
element values into frame-local carriers, and framework mechanism state into sealed concrete
stores. Then add missing-Resource retry interest, finish the remaining U8 external publication
evidence, and continue in plan order through U25 and U10. Do not expand either temporary migration
scanner.

# Citations

- [Current evidence and gates](../../../../workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md)
- [Current unit checklist](../../../../workstreams/fret-vnext-architecture-refactor-v1/TODO.md)
- [vNext architecture plan](../../../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
- [Implementation alignment](../../../../adr/IMPLEMENTATION_ALIGNMENT.md)
