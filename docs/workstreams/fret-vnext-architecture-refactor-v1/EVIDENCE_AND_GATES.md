# Fret vNext Architecture Refactor v1 - Evidence and Gates

Status: Active evidence

Last updated: 2026-07-31

This file records only the current reproducible checkpoint. It is not an append-only build log.
The former full checkpoint ledger remains available in Git at `7c9c5362d2`; immutable engineering
memory lives under `docs/knowledge/engineering/`.

## Current checkpoint

| Area | Command | Observed result |
| --- | --- | --- |
| Format | `cargo fmt --all --check` | Pass |
| Runtime View publication | `cargo nextest run -p fret-runtime --test view_publication` | Pass: 38 tests |
| Runtime handler publication | `cargo nextest run -p fret-runtime --test window_handler_publication --no-fail-fast` | Pass: 16 tests |
| Window UI publication and shutdown | `cargo nextest run -p fret-ui --test window_ui_publication` | Pass: 23 tests |
| Stateful/stateless listener publication | `cargo nextest run -p fret-ui --test stateless_listener_publication --test view_listener_publication --test render_once_into_element --no-fail-fast` | Pass: 5 tests |
| Retained virtual list | `cargo nextest run -p fret-ui --lib -E 'test(/virtual_list/)' --no-fail-fast` | Pass: 69 tests |
| Frame-local provider | `cargo nextest run -p fret-ui --lib -E 'test(/provider/)' --no-fail-fast` | Pass: 8 tests |
| Runtime frame carrier | `cargo nextest run -p fret-runtime --lib -E 'test(/frame_carrier/)' --no-fail-fast` | Pass: 5 tests |
| Runtime library | `cargo nextest run -p fret-runtime --lib --no-fail-fast` | Pass: 276 tests |
| UI all targets | `cargo nextest run -p fret-ui --all-targets --no-fail-fast` | Pass: 1,391 tests |
| Runtime, UI, and facade lint | `cargo clippy -p fret-runtime -p fret-ui -p fret --all-targets -- -D warnings` | Pass |
| Facade without defaults | `cargo check -p fret --no-default-features` | Pass |
| Node policy cleanup | `cargo nextest run -p fret-node --lib -E 'test(/surface_policy/)'` | Pass: 24 tests |
| Retention checker tests | `python3 tools/test_check_code_retention_zones.py` | Pass: 170 tests |
| Retention production policy | `python3 tools/check_code_retention_zones.py --root .` | Pass: 132 fields, 18 owners, 2 debts |
| Compiled mechanism sentinels | `python3 tools/check_vnext_mechanism_sentinels.py` | Pass: 27 critical tests compile; behavior remains owned by package tests and fixtures |
| Retention zero-debt policy | `python3 tools/check_code_retention_zones.py --root . --require-zero-debt` | Expected fail: only `WindowElementState.next_state` and `WindowElementState.rendered_state` remain |
| Legacy delta tests | `python3 tools/test_legacy_surface_policy.py` | Pass: 22 tests |
| Legacy surface monotonicity | `python3 tools/check_surface_policy.py --compare-ref 7c9c5362d2e275badd59a57f64657204a60c0638` | Pass |
| Package layering | `python3 tools/check_layering.py` | Pass: all declared edges for 104 package roles |
| vNext topology | `python3 tools/check_vnext_topology.py` | Pass: 105 classified packages and 22 explicit app-only CI profiles |
| Workstream metadata | `python3 tools/check_workstream_state.py` | Pass |
| ADR ownership graph | `python3 tools/check_adr_supersession.py` | Pass |
| vNext authoring fixtures | `python3 tools/test_vnext_authoring.py` | Pass: 8 compile scenarios |
| Facade-only downstream fixture | `python3 tools/test_vnext_facade_authoring.py` | Pass |
| Skill anchors and symbols | `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass: 19 skills |
| Default teaching surfaces | `python3 tools/gate_default_teaching_surfaces.py` | Pass: no removed scaffold or frozen authoring API is taught |
| Whitespace | `git diff --check` | Pass |

The retained virtual-list slice moves `RetainedVirtualListHostState` from generic `Any` storage to
the sealed two-frame kernel store. The tests cover cross-frame cache replay, retained window updates
without rerendering the owning cache root, detached-row reuse, expiry, layout, paint, semantics,
scrolling, and prepaint behavior.

`ElementContext::provide` no longer writes `ProvidedState<T>` into either generic Window state map.
Provider values are lexical `FrameLocal` carriers: normal and callback-panic exits destroy them
before census unregister, while a destructor panic is isolated and leaves a restart-visible
blocker rather than producing false zero. The runtime completion hook is a `#[doc(hidden)]`
sibling-crate bridge, never an `Application` or `fret` facade API; a cleanup/reaper fault is
isolated before the original callback panic is resumed.

`ComponentCx::listener` now produces a publication-owned stateless handler rather than a retained
callback. Runtime membership is exhaustively `WindowRoot | Placement`; both variants share exact
candidate-local site joining, inactive preparation, current-head reachability, stale-binding
rejection, census accounting, and panic-isolated retirement. Typed activation invocation is proven
for root and View-nested `RenderOnce` components. The doc-hidden sibling bridge used to
construct `ActionCx` still exposes `Application` inside `fret-ui`; real pointer dispatch still uses
the legacy callback path. Both remain open U9 authority/deletion items.

## Open contract gaps

- U8 is partial. The sole View/RenderOnce/IntoElement path exists, but final consumer migration,
  complete publication products, the external authoring workbench, and old facade deletion belong
  to later units.
- U9 is partial. `WindowElementState.next_state` and `WindowElementState.rendered_state` still retain
  arbitrary typed values. They must be replaced by Entity-owned state, publication-scoped handler
  bindings, active-frame carriers, or sealed concrete kernel stores. Erasure is allowed only inside
  a counted active frame and must not cross publication; another retained erased container is not
  an acceptable replacement. Legacy pointer dispatch must also move to the current publication
  before its callback hooks can be deleted.
- Required Resource absence still needs dependency-aware retry semantics without replacing the
  current Window head on a failed candidate.
- The retention checker and legacy-surface gate are migration inventories, not permanent
  correctness proofs. The old fingerprint ledgers and replay generators are deleted; the remaining
  aggregate delta gate excludes all historical workstreams and may only shrink. The final U9
  type-closure slice deletes the retention checker; U23 deletes the legacy-surface gate after its
  corresponding contracts are closed in Rust types and compile fixtures.
- Public documentation now refuses to teach the frozen 0.1 generation, and both legacy `new`
  implementations plus their embedded templates are absent. U22 must create one compile-checked
  facade, scaffold, rustdoc, and onboarding path atomically; no compatibility layer or placeholder
  command may be added in the meantime.
- Default skills now refuse the removed scaffold and frozen authoring generation. The app-builder
  corpus retains only API-independent design and verification guidance; owner-specific alignment
  skills may read legacy components solely as extraction evidence for U14 migration.
- Public documentation has one vNext-oriented entry graph. Superseded plans, redundant audits,
  hand-maintained parity ledgers, temporary root plans, and narrative test journals were deleted;
  immutable engineering memory and Git preserve history without placing it in default navigation.
- Registry publication is deliberately unavailable before U17: there is no automated release or
  release-PR workflow and no workflow receives a registry credential. The existing
  `release-plz.toml` describes migration debt; it is not current publication authority.

## Canonical gates

Run the focused gate for the changed owner first, then the following current workstream gates:

```text
python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols
python3 tools/check_workstream_state.py
python3 tools/check_adr_supersession.py
python3 tools/check_layering.py
python3 tools/check_vnext_topology.py
python3 tools/test_vnext_authoring.py
python3 tools/gate_default_teaching_surfaces.py
python3 tools/test_legacy_surface_policy.py
python3 tools/check_code_retention_zones.py --root .
python3 tools/check_surface_policy.py --compare-ref 7c9c5362d2e275badd59a57f64657204a60c0638
git diff --check
```

The Verification Contract in the authoritative plan decides which native, web, performance,
packaging, and external-consumer gates apply to a closing unit. A skipped required environment is
an open item, not a pass.

## Evidence ownership

- Stable decisions: `docs/adr/0334-*.md` through `docs/adr/0344-*.md`.
- Current implementation alignment: `docs/adr/IMPLEMENTATION_ALIGNMENT.md`.
- Unit ordering and acceptance criteria:
  `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`.
- Mutable execution state: `TODO.md` and this file.
- Historical command output and checkpoint narratives: Git history and immutable Wiki memory.

Do not copy volatile debt counts, digests, package totals, or scanner inventories into
architecture documents. The owning machine-readable policy or command output is the source of
truth.
