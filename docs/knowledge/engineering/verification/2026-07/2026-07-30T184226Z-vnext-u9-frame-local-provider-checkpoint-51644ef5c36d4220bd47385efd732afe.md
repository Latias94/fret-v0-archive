---
type: "Verification Evidence"
title: "vNext U9 frame-local provider checkpoint"
description: "Verifies the bounded migration of legacy provider values from retained Window state to counted lexical frame carriers without closing U9."
timestamp: 2026-07-30T18:42:26Z
record_id: "51644ef5c36d4220bd47385efd732afe"
resource: "docs/workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md"
tags: ["fret", "vnext", "u9", "retention", "provider"]
status: "verified"
producer_id: "codex-vnext-integration"
run_id: "2026-07-30-u9-frame-local-provider"
related_plan: "docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md"
git_branch: "refactor/fret-vnext-architecture"
verified_by: "runtime carrier 5/5; runtime 276/276; provider 8/8; UI 1391/1391; retention 170/170"
supersedes: "ff23b785b0a94b078462ecaccbc5decd"
---

# Verification

This checkpoint updates the prior governed U8/U9 checkpoint with the bounded U9 provider-carrier
slice. It verifies that migration slice only; U8 and U9 remain partial and the legacy public
surface remains frozen for migration.

# Result

- `ElementContext::provide` no longer writes `ProvidedState<T>` into either generic
  `WindowElementState` map. A provider now exists only for the lexical callback extent as a
  counted `FrameLocal` carrier, so it cannot survive into a cache, retained publication, or later
  frame.
- Nested provider shadowing, descendant visibility, root isolation, and callback-panic scope
  restoration are covered. A provider value is destroyed before its carrier unregisters.
- Provider destructor failures and pending-owner reaper failures are isolated. The runtime leaves
  a census blocker, poisons the accountable owner, requests supervised restart, and does not
  replace an earlier callback panic.
- The runtime/UI completion bridge is `#[doc(hidden)]` sibling integration machinery. It is not an
  `Application`, `fret`, or prelude authoring API.
- The temporary Application-origin attribution is intentional for this erased legacy API. A
  placement-owned provider capability remains required before U9 can close.

# Evidence

- `cargo nextest run -p fret-runtime --lib -E 'test(/frame_carrier/)' --no-fail-fast`: 5 passed.
- `cargo nextest run -p fret-runtime --lib --no-fail-fast`: 276 passed.
- `cargo nextest run -p fret-ui --lib -E 'test(/provider/)' --no-fail-fast`: 8 passed.
- `cargo nextest run -p fret-ui --all-targets --no-fail-fast`: 1,391 passed.
- `cargo clippy -p fret-runtime -p fret-ui -p fret --all-targets -- -D warnings`: passed.
- `cargo check -p fret --no-default-features`: passed.
- `python3 tools/test_vnext_authoring.py`: 8 scenarios passed.
- `python3 tools/test_vnext_facade_authoring.py`: passed.
- `python3 tools/test_check_code_retention_zones.py`: 170 passed.
- The production retention policy continues to allow exactly two retained typed-`Any` debts:
  `WindowElementState.next_state` and `WindowElementState.rendered_state`.

# Follow-up

Split the two remaining generic state maps into Entity-owned persistent state,
publication-membership handler bindings, frame-local advanced-element carriers, and sealed
concrete kernel stores. Then replace the legacy provider API with a placement-owned capability,
complete missing-Resource retry interest and complete Window interaction products before treating
live patching or release publication as available.

# Citations

- [Current evidence and gates](../../../../workstreams/fret-vnext-architecture-refactor-v1/EVIDENCE_AND_GATES.md)
- [Current unit checklist](../../../../workstreams/fret-vnext-architecture-refactor-v1/TODO.md)
- [vNext architecture plan](../../../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
- [Implementation alignment](../../../../adr/IMPLEMENTATION_ALIGNMENT.md)
