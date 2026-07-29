# Fret vNext Architecture Refactor v1 - Evidence and Gates

Status: Active evidence ledger

Last updated: 2026-07-29

## Baseline

| Date | Unit | Command | Result | Evidence |
| --- | --- | --- | --- | --- |
| 2026-07-12 | U1 | `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass: 19 skills checked | Terminal transcript |
| 2026-07-12 | U1 | `python3 -m unittest tools.test_check_adr_supersession -v` | Pass: 15 tests | `tools/test_check_adr_supersession.py` |
| 2026-07-12 | U1 | `python3 tools/check_adr_supersession.py` | Pass: replacement, amendment, and active-domain graph coherent | `tools/check_adr_supersession.py` |
| 2026-07-12 | U1 | Historical `test_vnext_coherence.py` gate | Pass: 4 downstream Rust 1.92 coherence scenarios; retired in U8 after production replacement | Git history at U1; successor `tools/test_vnext_authoring.py` |
| 2026-07-12 | U1 | `python3 tools/check_adr_numbers.py` | Pass | `docs/adr/0334-public-authoring-and-element-lowering-v2.md` through `0338-vnext-crate-topology-and-host-boundaries.md` |
| 2026-07-12 | U1 | `python3 tools/check_workstream_catalog.py` | Pass: 544 dedicated directories and 47 standalone notes | `docs/workstreams/README.md` |
| 2026-07-12 | U1 | `python3 tools/check_layering.py` | Pass | `docs/dependency-policy.md` |
| 2026-07-12 | U1 | `cargo fmt --all -- --check` | Pass | Workspace |
| 2026-07-12 | U1 | `git diff --check` | Pass | Working tree |

Initial worktree evidence: execution began from `2d35b5e84c` on
`refactor/fret-vnext-architecture`; only the authoritative vNext plan was untracked before this lane
was created.

## U1 gates

Run all of these before closing U1:

```bash
python3 tools/test_check_adr_supersession.py
python3 tools/check_adr_supersession.py
python3 tools/test_vnext_authoring.py
python3 tools/check_workstream_catalog.py
python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols
python3 tools/check_layering.py
git diff --check
```

U1 evidence must include:

- the accepted ADR 0334-0338 contract set with `Not implemented` alignment,
- a passing downstream RenderOnce/IntoElement compile matrix,
- negative tests for missing, one-way, and duplicate-active ADR ownership,
- explicit supersession headers on every replaced ADR and implementation plan,
- current-doc scans showing one target doctrine and honest implementation-state labels,
- and exact local/documented Zed and Dioxus SHAs.

## U1 closeout

- ADRs 0334-0338 are accepted target contracts with `Not implemented` alignment; no plan or
  coherence fixture is cited as implementation evidence.
- U1's standalone coherence model was historical contract-freeze evidence. U8 deleted it after the
  production-backed `tools/test_vnext_authoring.py` gate subsumed its positive and negative cases.
- The alignment index contains 338 rows: 115 `Aligned`, 104 `Aligned (with known gaps)`, 24
  `N/A (superseded)`, 47 `Not audited`, 10 `Not implemented`, and 38 `Partially aligned`.
- Eight earlier implementation plans are marked historical and point to the vNext plan. The
  external-workbench plan is an active follow-on whose executable V1 starts from U17's immutable
  handoff rather than republishing the 0.1 generation.
- Current architecture entry documents distinguish accepted vNext target contracts from runnable
  0.1 migration evidence. Remaining obsolete-name occurrences in current docs are deletion,
  historical, or explicitly labeled current-implementation references.
- At U1 closeout, `repo-ref/zed` and `docs/repo-ref.md` agreed on the then-current
  `65e1c5af258d4c80036467d583691f3f9ded0897` snapshot; U8 refreshed the local comparison checkout
  and current pin to `97110fd5a119eb5fad49524dc04d7c042193e8ab` on 2026-07-18. `repo-ref/dioxus`
  remains aligned with the documented `f717a8e184a522d078b70bb4b4d62a5f9a99ddfc` snapshot.
- Module-size drift was recorded with
  `python3 tools/report_largest_files.py --top 30 --min-lines 800`. The largest files are existing
  ecosystem/test owners; U1 added no Rust module growth. Their decomposition is not silently added
  to this architecture lane unless an owning migration unit requires it.

## Cumulative verification

The plan's Verification Contract is cumulative. Add each observed command, target, environment,
result, and evidence anchor here as its owning unit closes. A skipped target or environment gate is
not a pass and must remain an explicit open item until the plan says it is inapplicable.

## U2 evidence (complete 2026-07-13)

### Static topology, surface, and mechanism gates

Latest static results observed through 2026-07-13 against the active worktree:

| Command | Result | Evidence |
| --- | --- | --- |
| `python3 tools/test_check_vnext_topology.py` | Pass: 4 CLI/integration tests | `tools/test_check_vnext_topology.py` |
| `python3 tools/test_vnext_topology_ledger.py` | Pass: 18 ledger-contract tests | `tools/vnext_topology/ledger.py` |
| `python3 tools/test_vnext_topology_workspace.py` | Pass: 11 workspace-projection tests | `tools/vnext_topology/workspace.py` |
| `python3 tools/test_vnext_topology_references.py` | Pass: 9 reference-scanning tests; topology/generated subtrees are pruned | `tools/vnext_topology/references.py` |
| `python3 tools/check_vnext_topology.py` | Pass: 102 classified packages; 22 app-only packages have explicit CI profiles | `tools/vnext/package_disposition.toml` |
| `python3 tools/test_check_layering.py` | Pass: 22 tests | `tools/test_check_layering.py` |
| `python3 tools/check_layering.py` | Pass: 102 package roles and declared dependency edges checked | `tools/check_layering.py` |
| `python3 tools/test_check_consumption_profiles.py` | Pass: 11 tests | `tools/test_check_consumption_profiles.py` |
| `python3 tools/check_consumption_profiles.py` | Pass | `tools/check_consumption_profiles.py` |
| `python3 tools/test_check_surface_policy.py` | Pass: 126 surface-policy tests | `tools/test_check_surface_policy.py` |
| `python3 tools/test_legacy_surface_policy.py` | Pass: 27 legacy-ledger tests, including explicit atomic bootstrap replacement | `tools/_legacy_surface_policy.py`, `tools/generate_legacy_surface_baseline.py` |
| `python3 tools/check_surface_policy.py --compare-ref 2d35b5e84ca5b4a000ac45d8379b7f615797f42a` | Pass: initial ledger introduction rebuilt and verified the foundation-bound baseline from Git blobs | `tools/vnext/legacy_surface_allowance.toml` |
| `python3 tools/check_surface_policy.py --compare-ref 357e06e29eed6ad78967e2c0973145e0e807ab7f` | Pass: ordinary monotonic comparison rejects allowance growth or baseline rebinding | `tools/vnext/legacy_surface_allowance.toml` |
| `python3 tools/test_vnext_ci_wiring.py` | Pass: 15 tests | `.github/workflows/ci.yml`, `.github/workflows/consistency-checks.yml`, `tools/pre_release.py` |
| `python3 tools/pre_release.py --compare-ref 357e06e29e --skip-icons --skip-release-closure` | Pass: all U2-applicable policy gates, fmt, workspace clippy, and 11,636 workspace tests; four tests skipped by their declared nextest policy | `tools/pre_release.py` |
| `python3 tools/test_vnext_mechanism_manifest_contract.py` | Pass: 5 manifest-contract tests | `tools/vnext_mechanism_baseline/manifest_contract.py` |
| `python3 tools/test_vnext_mechanism_snapshots.py` | Pass: 4 immutable/working snapshot tests | `tools/vnext_mechanism_baseline/snapshots.py` |
| `python3 tools/test_vnext_mechanism_rust_tests.py` | Pass: 4 Rust discovery and compiled-inventory tests | `tools/vnext_mechanism_baseline/rust_tests.py` |
| `python3 tools/test_vnext_mechanism_checker.py` | Pass: 50 checker fact/composition tests | `tools/vnext_mechanism_baseline/checker.py` |
| `python3 tools/test_check_vnext_mechanism_baseline.py` | Pass: 6 CLI facade tests | `tools/check_vnext_mechanism_baseline.py` |
| `python3 tools/test_generate_vnext_mechanism_oracles.py` | Pass: 9 generator tests; preview and `--write` share one prospective manifest, including immutable SHA binding, path/symlink confinement, TOML validation, and atomic failure preservation | `tools/generate_vnext_mechanism_oracles.py` |
| `python3 tools/check_vnext_mechanism_baseline.py` | Pass | `tools/vnext/mechanism_baseline.toml` |
| `python3 tools/check_vnext_mechanism_baseline.py --verify-compiled-inventory` | Pass: declared test inventory compiled through `cargo nextest list --all-features` | `tools/check_vnext_mechanism_baseline.py` |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 2d35b5e84ca5b4a000ac45d8379b7f615797f42a --initial-baseline --verify-compiled-inventory` | Pass: explicit first introduction at the pre-vNext ancestor | `tools/vnext/mechanism_baseline.toml` |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 357e06e29e --verify-compiled-inventory` | Pass: ordinary immutable-baseline comparison | `tools/vnext/mechanism_baseline.toml` |
| `python3 tools/test_vnext_live_code_protocol.py` | Pass: 10 protocol/statistics tests | `tools/vnext_live_code_latency/protocol.py` |
| `python3 tools/test_vnext_live_code_artifacts.py` | Pass: 10 artifact/atomic-publication tests | `tools/vnext_live_code_latency/artifacts.py` |
| `python3 tools/test_vnext_live_code_environment.py` | Pass: 6 environment-qualification tests | `tools/vnext_live_code_latency/environment.py` |
| `python3 tools/test_vnext_live_code_runner.py` | Pass: 8 process/deadline tests | `tools/vnext_live_code_latency/runner.py` |
| `python3 tools/test_measure_vnext_live_code_latency.py` | Pass: 7 CLI facade tests; total live-code harness coverage is 41 tests | `tools/measure_vnext_live_code_latency.py` |
| `cargo nextest run -p fretboard --lib` | Pass: 96 tests, including complete probe-tuple, sample-monotonicity, custom-probe-subtree, monotonic-timeout, parent-terminal, and terminal-schema paths | `crates/fretboard/src/dev/live_code_latency.rs`, `crates/fretboard/src/dev/native.rs` |
| `cargo nextest run -p fret-launch --lib` | Pass: 103 tests | `crates/fret-launch/src/runner/desktop/runner/committed_frame_probe.rs` |
| `cargo clippy -p fretboard -p fret-launch --all-targets -- -D warnings` | Pass | `crates/fretboard/`, `crates/fret-launch/` |
| `python3 tools/check_portable_time.py` | Pass after routing live-code and editor timing through `fret_core::time::Instant` in `a4364c4ef4` | `crates/fretboard/src/dev/live_code_latency.rs`, `ecosystem/fret-code-editor/src/editor/` |
| `cargo fmt --all -- --check` | Pass | Workspace |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass | Workspace |
| `actionlint .github/workflows/ci.yml .github/workflows/consistency-checks.yml` | Pass | GitHub Actions workflows |
| `git diff --check` | Pass | Working tree |

### Immutable U2 baseline bootstrap

The first immutable legacy-surface and mechanism baselines use two ordered commits. The U1/U2
foundation commit deliberately excludes both `tools/vnext/legacy_surface_allowance.toml` and
`tools/vnext/mechanism_baseline.toml`. U1 changed current contract documents before U2, so binding
the legacy allowance to the pre-vNext ancestor would freeze the wrong callsites; that ancestor is
only the first-introduction comparison point. Both manifests must describe the immutable foundation
tree that immediately precedes runtime mutation. After the foundation SHA exists:

1. Run `python3 tools/generate_legacy_surface_baseline.py --baseline-commit <foundation-sha> --replace-existing`.
2. Run `python3 tools/generate_vnext_mechanism_oracles.py --source-ref <foundation-sha> --write`.
3. Add both generated manifests in one dedicated binding commit.
4. Run `python3 tools/check_surface_policy.py --compare-ref 2d35b5e84ca5b4a000ac45d8379b7f615797f42a`.
5. Run `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 2d35b5e84ca5b4a000ac45d8379b7f615797f42a --initial-baseline --verify-compiled-inventory`.
6. For later commits, compare both gates against the binding commit without `--initial-baseline`;
   ordinary change control then rejects allowance growth, baseline weakening, or SHA rebinding.

`--replace-existing` is only for replacing the uncommitted bootstrap preview. Once the binding
commit exists, the compare gate makes any rebind or baseline rewrite fail closed.

The completed ordering is foundation `ed8bb2934cd0bc0e621d9e6faadb6f3b630d6b2a`, then dedicated
binding commit `357e06e29eed6ad78967e2c0973145e0e807ab7f`. Both manifests name the
foundation SHA. Initial comparisons against `2d35b5e84ca5b4a000ac45d8379b7f615797f42a` and ordinary
comparisons against the binding commit pass with compiled inventory verification.

### Live-code preflight, smoke, and formal campaign

The U2 harness now measures an atomic application-tip source save through the public supervised
restart loop to a receipt emitted only after `SurfaceTexture::present()` returns and Fret records
the presented frame. It has four source-shape corpus IDs, fixed warmup/sample attempt budgets,
right-censor preservation, environment and executable fingerprints, and a validator that refuses
to emit a valid result if any required attempt is censored. Wall-clock fields are tuple-correlation
only; probe deadlines use the local monotonic acceptance time. Every censored outcome has a closed
reason enum and an explicit nullable `build_exit_code`, with the Python and Rust decoders both
rejecting a missing field or an invalid reason.

Review hardening on 2026-07-12 made a parent deadline an irreversible campaign boundary: a child
terminal artifact that wins after the parent deadline causes a fail-closed harness error and remains
available as raw evidence. Invalid campaigns now expose no partial latency statistics; artifact
references are relative to their campaign directory so an external archive works; and a custom
probe directory inside a workspace is excluded from source watching. The CI test job fetches the
baseline ancestor, while consistency and pre-release execute the live-code harness tests.

The 2026-07-13 simplification pass reused the legacy scanner's text-suffix and crate-name boundary
contracts in the topology scanner, removed one unused live-code protocol alias, and limited full
history checkout in the cross-platform CI matrix to the Linux job that runs the ancestor-based
mechanism gate. The behavior-preserving pass retained topology `42/42`, legacy ledger `27/27`,
surface policy `126/126`, live-code harness `41/41`, and CI wiring `15/15`; the real topology gate,
Python compilation, `actionlint`, and `git diff --check` also passed. Larger N+1 Git snapshot,
token-indexing, environment-concurrency, and schema decomposition suggestions remain deliberately
deferred because they expand behavior risk without closing a U2 contract gap.

The first native smoke is diagnostic evidence only. The host reported an online but sleeping
display, so the surface was occluded and the one attempt ended as `present_timeout`. The script
correctly recorded `campaign_status=invalid`; it produced no p50/p95 and does not satisfy U2
scenario 7, R33, or AE15. See
`docs/workstreams/fret-vnext-architecture-refactor-v1/evidence/u2-live-code-preflight-2026-07-12.json`.
The later formal preflight recheck is also blocked: the display remains online, but the current
system report omits an explicit awake state, so the harness refuses to infer it. See
`docs/workstreams/fret-vnext-architecture-refactor-v1/evidence/u2-live-code-preflight-recheck-2026-07-12.json`.
An intentionally invalid one-sample smoke then exercised the full parent deadline path: it preserved
a `harness_timeout` outcome with the parent-issued run ID and emitted no percentile. See
`docs/workstreams/fret-vnext-architecture-refactor-v1/evidence/u2-live-code-parent-deadline-smoke-2026-07-12.json`.

The formal campaign ran from clean commit `a4364c4ef437435397fb3be52e4303147404aac6` on AC power,
with the UGREEN display online and a current `UserIsActive 1` assertion. Preflight reported no
blockers. The campaign completed all fixed attempts without censorship:

| Corpus | Warmups | Valid samples | p50 | p95 | Censored |
| --- | ---: | ---: | ---: | ---: | ---: |
| `render-once-body-edit` | 3 | 30 | 2266.376 ms | 3075.756 ms | 0 |
| `view-body-edit` | 3 | 30 | 2313.156 ms | 3685.628 ms | 0 |
| `handler-body-edit` | 3 | 30 | 2280.701 ms | 3057.851 ms | 0 |
| `extension-registration-edit` | 3 | 30 | 2268.273 ms | 3049.341 ms | 0 |

The complete 272-file evidence set is retained as
`docs/workstreams/fret-vnext-architecture-refactor-v1/evidence/u2-live-code-campaign-2026-07-13.tar.gz`.
The archive has SHA-256
`d5f29ce55a06eefa89f0cb15ce2f6f30f8d9b4090d78cc25fb6c6d703091d8ca` and contains the fixture,
preflight, measurement, process logs, 132 accepted save records, and 132 terminal outcome records.
The archived `measurement.json` has SHA-256
`05b51a8af9d42e76b3627ed4f587445399533edc0854e4e28bc32bac102072b5`; the relative-path content
inventory digest for all 272 files is
`dcab61d109dca57646b6bbe267d379e7da8e2f7343251c5cecb84c4c39577cba`; and the 132-outcome inventory
digest is `f29617f8cf8f9fe31782789ae4f0bc7a18fd97c1e2c12e03e1faac9119941194`.

### U2 closeout

- Foundation and binding commits are immutable and both initial-introduction and ordinary
  comparison paths pass.
- Package disposition, topology, layering, consumption profiles, surface policy, mechanism
  oracles, live-code harness tests, CI wiring, fmt, workspace clippy, and workspace nextest pass.
- The formal four-corpus campaign is valid: 132/132 committed attempts, 120 measured samples, and
  zero censored outcomes.
- The unskipped release-closure step still reports seven old dependency edges: five optional old
  ecosystem dependencies from `fret` and two `fret-mechanism-harness` dev-dependency edges. The
  Verification Contract assigns their migration/deletion and coherent release-wave closure to
  U15/U21/U23/U17, so U2 records the red result and does not widen the old 0.1 publication set.
- U2 is complete. U3 may begin from the frozen foundation, monotonic migration ledgers, and formal
  supervised-restart baseline.

## U3 evidence (complete 2026-07-13)

### Runtime ownership and lifecycle gates

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-runtime` | Pass: 198 tests across 6 binaries | `crates/fret-runtime/src/`, `crates/fret-runtime/tests/` |
| `cargo clippy -p fret-runtime --all-targets -- -D warnings` | Pass | `crates/fret-runtime/` |
| `cargo fmt --all -- --check` | Pass | Workspace |
| `python3 -m unittest tools.test_check_adr_supersession -v` | Pass: 17 tests, including valid alignment advancement and unknown-alignment rejection | `tools/test_check_adr_supersession.py` |
| `python3 tools/check_adr_supersession.py` | Pass: replacement, amendment, active-domain, and implementation-alignment metadata coherent | `tools/check_adr_supersession.py`, ADRs 0334 and 0336 |
| `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass: 19 skills checked | `.agents/skills/` |
| `python3 tools/check_workstream_catalog.py` | Pass: 544 dedicated directories and 47 standalone notes | `docs/workstreams/README.md` |
| `python3 tools/check_layering.py` | Pass: 102 package roles and declared dependency edges checked | `docs/dependency-policy.md` |
| `python3 tools/check_vnext_topology.py` | Pass: 102 classified packages; 22 app-only packages have explicit CI profiles | `tools/vnext/package_disposition.toml` |
| `python3 tools/check_surface_policy.py --compare-ref 357e06e29eed6ad78967e2c0973145e0e807ab7f` | Pass: no old-surface allowance growth | `tools/vnext/legacy_surface_allowance.toml` |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 357e06e29e --verify-compiled-inventory` | Pass: immutable mechanism manifest and compiled test inventory preserved | `tools/vnext/mechanism_baseline.toml` |
| `cargo tree -p fret-runtime -e normal --depth 1` | Pass: no pre-vNext application, backend, host, renderer, or ecosystem dependency | `crates/fret-runtime/Cargo.toml` |
| `git diff --check` | Pass | Working tree |

### Scenario closure

1. `owner_close_and_generation_reuse_leave_old_identity_stale` and the runtime-scoped identity
   tests prove generation reuse, wrong-Application rejection, and stale lookup failure.
2. Handler invocation plus Entity read/update tests prove active execution accounting returns to
   zero after normal return and panic; ledger duplicate-unregister injection permanently poisons
   zero certification instead of underflowing or reporting a false zero.
3. `stale_handler_cannot_call_replacement_in_a_reused_slot` proves owner/epoch validation precedes
   route and slot dispatch, so a stale `HandlerId` cannot invoke replacement code.
4. Parent/child/grandchild closure is atomically fenced, handler teardown is descendants-first, new
   registration and entry fail closed, and existing frame leases delay final owner removal.
5. Entity coverage proves independent typed identity, strong/weak release, observation and targeted
   change reporting, reentrant access failure, wrong-Application rejection, handler-target staleness,
   and restoration before panic resumes.
6. The frame canary names its owner, epoch, carrier kind, and static diagnostic label while blocking
   epoch zero; poisoned accounting cannot authenticate zero even after the visible carrier is gone.
7. `cargo tree` plus layering prove the vNext Application is owned by `fret-runtime` without a
   pre-vNext application dependency or forwarding path. The old package remains physically present and
   isolated for migration; U23 still owns deletion.

Additional hardening covers origin-bearing command/effect queue leases and typed drain rejections,
Entity-owned handler teardown before typed state, explicit RuntimeInner destruction order, continued
cleanup after one or multiple destructor panics, O(1) sibling unlink, owner-indexed handler removal,
owner-indexed carrier closure checks, deferred Entity subtree reaping until every descendant carrier
releases, and mandatory Application origin revalidation at final command/effect dispatch. ADR 0334
and ADR 0336 advance to `Partially aligned` with current code/test anchors; their
U4/U6/U8-U10/U13/U19 gaps remain explicit.

The U3 simplification pass removed redundant owner counts and `!Send` markers, centralized Entity
access restoration, reused owner postorder, consumed registry indexes directly, retained accepted
queue allocations, drained Entity slots directly, and removed dynamic per-frame label conversion.
Static `assert_not_impl_any!` tests preserve main-thread-only Application, Entity, context, and
handler contracts.

### U3 closeout

- `fret-runtime` is the sole vNext Application owner and has no pre-vNext application dependency.
- All seven U3 scenarios and applicable Runtime semantics, boundary, old-surface, mechanism, ADR,
  formatting, clippy, and workstream gates have observed passing results.
- This slice does not claim scoped Resources, Extension transactions, async quiescence, code-free
  retention, a complete safe point, or old-epoch-zero proof. Those remain dependency-ordered U4-U10
  work.
- U3 is complete. U4 may build scoped Resources on the generational owner, Entity, registry, lease,
  queue, and census substrate.

## U4 evidence (complete 2026-07-13)

### Scoped Resource and migration gates

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-runtime --no-fail-fast` | Pass: 256 tests across 9 binaries | `crates/fret-runtime/src/resource/`, `crates/fret-runtime/tests/resource_*.rs` |
| `cargo nextest run --release -p fret-runtime --no-fail-fast` | Pass: 255 tests across 9 binaries | `crates/fret-runtime/src/resource/`, `crates/fret-runtime/tests/resource_*.rs` |
| `cargo check -p fret-runtime --tests` | Pass | `crates/fret-runtime/` |
| `cargo clippy -p fret-runtime --all-targets -- -D warnings` | Pass | `crates/fret-runtime/` |
| `cargo fmt --all -- --check` | Pass | Workspace |
| `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass: 19 skills checked | `.agents/skills/` |
| `python3 tools/check_workstream_catalog.py` | Pass: 544 dedicated directories and 47 standalone notes | `docs/workstreams/README.md` |
| `python3 tools/check_adr_supersession.py` | Pass: replacement, amendment, active-domain, and implementation-alignment metadata coherent | ADRs 0335 and 0336 |
| `python3 tools/check_layering.py` | Pass: 102 package roles and declared dependency edges checked | `docs/dependency-policy.md` |
| `python3 tools/check_vnext_topology.py` | Pass: 102 classified packages; 22 app-only packages have explicit CI profiles | `tools/vnext/package_disposition.toml` |
| `python3 tools/check_surface_policy.py --compare-ref 357e06e29eed6ad78967e2c0973145e0e807ab7f` | Pass: no old-surface allowance growth | `tools/vnext/legacy_surface_allowance.toml` |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 357e06e29e --verify-compiled-inventory` | Pass: immutable mechanism manifest and compiled test inventory preserved | `tools/vnext/mechanism_baseline.toml` |
| `cargo tree -p fret-runtime -e normal --depth 1` | Pass: no pre-vNext application, backend, host, renderer, or ecosystem dependency | `crates/fret-runtime/Cargo.toml` |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Reviewed: no U4 file enters the workspace top 30; the largest new production owner is `resource/application.rs` at 1,367 lines | `crates/fret-runtime/src/resource/application.rs` |
| `git diff --check` | Pass | Working tree |

### Scenario closure

1. `app_workspace_and_window_slots_are_distinct_and_resolve_nearest`, exact weak-slot handles, and
   foreign/stale scope tests prove independent generational bindings and nearest App/Workspace/Window
   resolution without widening Resource into Entity identity.
2. `window_reattachment_invalidates_only_observations_whose_resolution_changes` proves Workspace
   movement and detach preserve Window lifetime while invalidating only consumers whose provider
   resolution changes.
3. Explicit Window/Workspace close, scope-aware multi-root owner postorder, Application shutdown,
   active-carrier preflight, and panic-continuation tests prove deterministic
   handler-before-Resource, Window-before-Workspace-before-App, and descendants-before-parent
   teardown. A cleanup retry cannot erase an external provider's poison or epoch-census blocker.
4. Required and optional absence share one dependency state; shadowed-provider changes remain quiet,
   override insertion/removal each publish one re-resolution change, and Resource dependencies mark
   only affected Entity IDs.
5. Same-slot reentry returns `Busy` in debug and release, successful updates restore the slot before
   one revision/change publication, a caught nested panic under the same provider owner cannot
   commit an outer update, and stale dependency replacement is atomic in every input position.
6. Stable `ResourceId`, schema, and scope descriptors serialize without `TypeId` or typed state.
   Snapshot/migration fixtures reconstruct a distinct Rust type in another kernel, while the
   same-kernel epoch test proves the old epoch-local type declaration is cleared before rebase.
7. Encode/decode errors and panics, wrong/future schema or scope, duplicate/declaration/type
   conflicts, stale generations, destructive snapshot success, and rejected provider values all
   preserve their declared phase semantics, notifications, Entity invalidation, and carrier census.

Additional hardening limits providers to Runtime and Extension owners; uses explicit
`RejectedResource<T>` ownership so failed origin/scope/declaration validation never executes
unowned user `Drop` code; revalidates provider origin after decode and before publication; maintains
an exact-slot reverse dependency index; and keeps active execution leases through typed restore or
destruction. Code-free snapshot wire validation precedes decode, successful snapshot removal stays
destructive when value `Drop` panics, Entity dependency indexes clear at last-strong release, mixed
Handler/Resource teardown shares one owner/scope order, and a secondary panic payload cannot stop
sibling cleanup or authenticate epoch zero.

### Contract boundary

- ADR 0335 advances to `Partially aligned`: its scoped Resource half is implemented; U5 still owns
  transactional Extensions, ExtensionPoints, contribution fingerprints, and staged visibility.
- `take_resource_snapshot` is a public, destructive per-slot U4 mechanism for direct tests. It is not
  a safe-point proof, multi-slot prepare/commit transaction, replay defense, or patch authorization.
  U10 must place it behind a runtime-private single-use teardown capability before live-code use.
- U6 still owns Task/Subscription cancellation and `QuiescenceProof`; U9 owns sealed code-free
  retained products. The U4 epoch-rebase seam is crate-private proof scaffolding, not a public epoch
  setter or `OldEpochZeroProof`.
- No old crate or public 0.1 compatibility surface was deleted in U4. U20/U23 remain the physical
  deletion units after all in-tree consumers migrate.
- U4 Resource updates are per-slot transactions, not a cross-owner multi-Resource transaction. U5
  owns atomic contribution-graph visibility and U10 owns capability-bound epoch batching.

### U4 closeout

- All seven U4 scenarios and applicable runtime, release, ADR, skill, catalog, layering, topology,
  surface, mechanism, formatting, clippy, and dependency gates have observed passing results.
- `fret-runtime` is the single owner of the vNext Resource store and has no old-app, backend,
  renderer, host, Subsecond, or ecosystem dependency.
- U4 is complete. U5 may build one staged Extension contribution graph on the stable Resource,
  owner, epoch, registry, teardown, observation, and census substrate.

### U4 review closeout

The full simplification and independent review pass found and closed provider-owner leakage,
post-decode origin publication, cross-registry teardown ordering, exact-slot invalidation fan-out,
snapshot retry ownership, secondary panic-payload interruption, handle-affinity coverage,
post-removal snapshot `Drop` panic coverage, and the incomplete release gate. A proposed permanent
scope-cleanup retry failure was disproved by
`scope_cleanup_retry_never_clears_an_external_provider_drop_failure`.

A final targeted review of the scope-aware shutdown repair found no actionable issue. It verified
ordered, deduplicated owner subtrees, Window-before-Workspace-before-App scope teardown, ordinary
root-child completion, poisoned-owner traversal, and the fail-closed fallback. The remaining test
risk is only that these independently covered dimensions are not repeated in one brittle total-order
fixture.

The line-count-only split proposal was not applied. `resource/application.rs` contains one cohesive
Application Resource facade plus its private tests; moving only the tests would not deepen the
module. The Resource-aware `RuntimeInner` block coordinates handlers, Resources, owners, census,
and panic payloads, so moving it behind a Resource-only module would obscure rather than reduce the
coupling. A future split should follow a real runtime lifecycle boundary established by U5/U6, not
an arbitrary line threshold.

## U5 evidence (complete 2026-07-13)

### Transactional Extension gates

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-runtime --no-fail-fast` | Pass: 295 tests across 13 binaries | `crates/fret-runtime/src/extension/`, `crates/fret-runtime/tests/extension_*.rs` |
| `cargo nextest run --release -p fret-runtime --no-fail-fast` | Pass: 294 tests across 13 binaries | `crates/fret-runtime/` |
| `cargo nextest run -p fret-runtime --test extension_transactions --test extension_replacement --test extension_dependency_teardown --no-fail-fast` | Pass: 38 tests | `crates/fret-runtime/tests/{extension_transactions,extension_replacement,extension_dependency_teardown}.rs` |
| `cargo test -p fret-runtime --doc` | Pass: 5 doctests; one unrelated host-trait doctest ignored | `crates/fret-runtime/src/extension/registrar.rs` |
| `cargo clippy -p fret-runtime --all-targets -- -D warnings` | Pass | `crates/fret-runtime/` |
| `cargo fmt --all -- --check` | Pass | Workspace |
| `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass: 19 skills checked | `.agents/skills/` |
| `python3 tools/check_workstream_catalog.py` | Pass: 544 dedicated directories and 47 standalone notes | `docs/workstreams/README.md` |
| `python3 tools/check_adr_supersession.py` | Pass: frozen replacement/amendment and vNext domain graph coherent | ADR 0335 and alignment matrix |
| `python3 tools/check_layering.py` | Pass: 102 package roles and declared dependency edges checked | `docs/dependency-policy.md` |
| `python3 tools/check_vnext_topology.py` | Pass: 102 classified packages; 22 app-only packages have explicit CI profiles | `tools/vnext/package_disposition.toml` |
| `python3 tools/check_surface_policy.py --compare-ref 357e06e29eed6ad78967e2c0973145e0e807ab7f` | Pass: no old-surface allowance growth | `tools/vnext/legacy_surface_allowance.toml` |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 357e06e29e --verify-compiled-inventory` | Pass: immutable mechanism baseline and compiled inventory preserved | `tools/vnext/mechanism_baseline.toml` |
| `git diff --check` | Pass | Working tree |

### Scenario closure

1. Inert registrars and complete-graph validation reject malformed manifests, staging panics,
   dependency/version/cycle errors, duplicate contribution identities, scope mismatches, Resource
   conflicts, and command/keymap/menu conflicts before any live graph or Resource revision changes.
2. Duplicate active or batch-local `ExtensionId` values fail explicitly and return staged ownership
   without opening an owner or incrementing the graph revision.
3. Exclusive Resource, command, keymap, menu, and ExtensionPoint overrides require declared
   authority; legal overrides publish once and uninstall restores the shadowed provider.
4. Replacement validates v2 while v1 remains live, rejects active execution before close, tears v1
   down synchronously, publishes one graph revision, and issues one fresh activation capability.
   Validation failure leaves v1's graph, Resource, revision, and activation capability unchanged.
5. Non-cascade uninstall names active dependents. Cascade uses reverse dependency topology, drops
   dependent contributions before providers, and returns the visible graph fingerprint to empty.
6. Typed multi-provider ExtensionPoints use deterministic topology/priority/stable-ID ordering.
   Retained entries revalidate scope, descriptor, provider generation, and visibility around decode;
   `DecodedExtensionPoint<T>` holds an active execution lease for the decoded value's lifetime.
7. Compile-fail doctests prove the registrar exposes no Application, host, spawn, Subscription, or
   live-registry capability. Handler installation requires a declared single-use activation token;
   direct public unregister/provision cannot desynchronize Extension ownership.
8. Teardown and activation errors/panics preserve the first failure, clean partial handlers in
   reverse order, and make restart sticky after the destructive boundary. The runtime restart gate
   rejects new typed/user dispatch while keeping code-free Extension payload diagnostics visible.

### Contract boundary

- U5 implements the synchronous Extension transaction slice. Its pre-close execution preflight
  covers all `ActiveExecution` and `FrameLocal` carriers, and its close guard blocks new user entry;
  it is not ADR 0336's complete `LiveCodeSafePoint` or a `QuiescenceProof`.
- U6 owns Task, Subscription, external-registration cancellation acknowledgement, stale completion,
  bounded timeout, and executor/query adaptation. No U5 result claims those lifecycles exist.
- U10 owns the runtime-private single-use teardown capability, old-epoch-zero proof, replay defense,
  and allocation-free multi-slot patch transaction. Typed Resource materialization in U5 remains
  restart-guarded after close rather than being described as an infallible live-code patch swap.
- U15/U24 still own panel/host integration and independently packaged third-party Extension
  preflight. U5 exposes the mechanism but does not claim the final public facade or packaging proof.

### U5 review closeout

The hardening pass boxed large conflict/error payloads, removed redundant origin validation,
prevented optional dependencies from granting override authority, made retained ExtensionPoint
decodes census-bound, caught opening-owner panic cleanup, preconstructed commit maps before close,
and made handler self-close discard its taken callback without leaking the owner. The full debug
gate then exposed a regression where ordinary handler panic left the callback busy; restoration now
runs on every exit path and preserves the callback panic over any secondary cleanup panic. The
unused `OwnerActivation` restart variant was deleted instead of becoming speculative public API.

U5 is complete. U6 may now build owner-bound work and quiescence on the Extension owner graph,
runtime entry gate, checked origins, carrier census, and sticky restart substrate.

## U6 evidence (complete 2026-07-14)

### Owner-bound async lifecycle gates

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo check -p fret-runtime -p fret-executor -p fret-query -p fret-mutation --all-features --tests` | Pass | Runtime and adapter graph |
| `cargo nextest run -p fret-runtime -p fret-executor -p fret-query -p fret-mutation --all-features --no-fail-fast` | Pass: 412 tests across 21 binaries | Runtime, executor, Query, and Mutation lifecycle suites |
| `cargo nextest run --release -p fret-runtime -p fret-executor -p fret-query -p fret-mutation --all-features --no-fail-fast` | Pass: 411 tests across 21 binaries | Release-mode lifecycle and panic/race behavior |
| `cargo nextest run -p fret-query -p fret-mutation --no-fail-fast` | Pass: 35 tests across 2 binaries | Legacy adapter cancellation and synchronous-reentry regressions |
| `cargo test -p fret-runtime --doc` | Pass: 5 doctests; one unrelated host-trait doctest ignored | `crates/fret-runtime/src/extension/registrar.rs` |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass | Full workspace |
| `cargo clippy --release -p fret-runtime -p fret-executor -p fret-query -p fret-mutation --all-targets --all-features -- -D warnings` | Pass | Release-mode core and adapters |
| `python3 tools/test_check_vnext_async_lifecycle.py -v` | Pass: 30 tests | `tools/test_check_vnext_async_lifecycle.py` |
| `python3 tools/check_vnext_async_lifecycle.py` | Pass: managed drivers, trusted traits, detach/discard, legacy callers, and Dispatcher budgets coherent | `tools/vnext_async_lifecycle/`, `tools/vnext/async_lifecycle_policy.toml` |
| `python3 -m unittest tools.test_vnext_ci_wiring -v` | Pass: 15 tests | `.github/workflows/consistency-checks.yml`, `tools/pre_release.py` |
| `python3 -m unittest tools.test_check_surface_policy -v` | Pass: 126 tests | `tools/check_surface_policy.py` |
| `python3 tools/test_legacy_surface_policy.py -v` | Pass: 27 tests | `tools/vnext/legacy_surface_allowance.toml` |
| `python3 tools/check_adr_supersession.py` | Pass: replacement, amendment, active-domain, and alignment graph coherent | ADRs 0335, 0336, and 0339 |
| `python3 tools/check_adr_numbers.py` | Pass | ADR index |
| `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass: 19 skills checked | `.agents/skills/` |
| `python3 tools/check_workstream_catalog.py` | Pass: 544 dedicated directories and 47 standalone notes | `docs/workstreams/README.md` |
| `python3 tools/check_layering.py` | Pass: 102 package roles and declared dependency edges checked | `docs/dependency-policy.md` |
| `python3 tools/check_vnext_topology.py` | Pass: 102 classified packages; 22 app-only packages have explicit CI profiles | `tools/vnext/package_disposition.toml` |
| `python3 tools/check_surface_policy.py --compare-ref 357e06e29eed6ad78967e2c0973145e0e807ab7f` | Pass: no old-surface allowance growth; Query's Model allowance shrank | `tools/vnext/legacy_surface_allowance.toml` |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 357e06e29e --verify-compiled-inventory` | Pass: immutable mechanism baseline and compiled inventory preserved | `tools/vnext/mechanism_baseline.toml` |
| `cargo tree -p fret-runtime -e normal --depth 1` | Pass: no application, backend, renderer, host, Subsecond, Query, Mutation, or ecosystem dependency | `crates/fret-runtime/Cargo.toml` |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Reviewed: no U6 file enters the workspace top 30; legacy Query/Mutation and the mixed executor remain U21 deletion/migration surfaces | U6 production modules |
| `cargo fmt --all -- --check` | Pass | Workspace |
| `git diff --check` | Pass | Working tree |

### Scenario closure

1. Queued work cancels without user invocation, running cooperative work observes cancellation and
   destroys old-epoch values before acknowledgement, and a non-cooperative deadline returns a
   bounded restart outcome naming the owner and Task while no patch-engine call exists in U6.
2. Task terminal publication is independent of the reentrant wake hint. Poll, future-drop,
   output-drop, waker clone/wake/drop, notifier, and panic-payload failures either acknowledge only
   after destruction or retain a poisoned census blocker. Completed non-`Clone` output moves by
   value into Application-owned state through one validated dispatch.
3. Subscription close rejects callback entry, waits for an active callback lease and asynchronous
   unregister driver, acknowledges unregister destruction before quiescence, and rejects later
   wakes. Factory, poll, unregister, notifier, and drop failures preserve the first restart reason
   without forging zero.
4. TaskGroup and Extension teardown close descendants first, cancel all Task and Subscription
   records, continue sibling cleanup after user destructor panic, and either issue one
   `QuiescenceProof` or a sticky bounded restart. Failed activation cleanup cannot replace the
   primary typed error or panic payload.
5. Origin-bearing platform completion and Task ingress reject closed, foreign, stale, and reused
   identities before callback dispatch. An uncancellable OS operation may finish, but its payload
   cannot reach a new-epoch handler through a reused token.
6. Opaque managed drivers are created only by Task/Subscription tickets. Tokio retains accepted
   drivers in a `JoinSet` until complete exit; wasm shares a linearized admission fence across
   managed and legacy lanes and honestly returns `DrainUnsupported`. `Dispatcher` and managed
   `FutureSpawner` are unsafe process-lifetime trust boundaries whose exact method sets are frozen.
7. Query and Mutation reserve runtime/model tokens before exposing work to a synchronous spawner,
   attach a late handle only while the token remains current, and retire it otherwise. Reentrant
   completion cannot strand Query in Loading or leave a phantom Mutation active entry, and Query
   no longer performs an O(Q*R) retired-task scan from every hook render.

### Contract and migration boundary

- `QuiescenceProof` proves the named owner subtree's registered work has acknowledged destruction.
  It is not U10's `LiveCodeSafePoint`, single-use teardown capability, `OldEpochZeroProof`, manifest
  authorization, or permission to call a patch engine.
- `Dispatcher` and managed `FutureSpawner` remain extensible only through an explicit unsafe
  process-lifetime implementation contract. U13 owns the final native host adapter and its outer
  join/wake mechanics; U10 must still combine U6 work quiescence with every other carrier category.
- Wasm closes admission but cannot prove an in-process driver drain. `DrainUnsupported` remains an
  honest restart/full-reload outcome until U19's deterministic web host contract.
- Query and Mutation still use the explicitly named `LegacyFutureSpawner`/`BackgroundTask` lane.
  ADR 0339 freezes their Resource-native target; U21 owns replacement and deletion rather than
  presenting this U6 bridge as the final application-state API.
- The current launch-layer platform-completion transport remains a legacy host path until U13. U6
  supplies the origin-checked runtime envelope and stale-result tests, not a claim that the old host
  is already the final native boundary.
- Removed toast/Sonner forwarding surfaces were unowned fire-and-forget compatibility policy, not
  GPU UI mechanisms. The policy layer can be rebuilt later on owner-bound Task/Subscription APIs;
  no forwarding compatibility implementation remains as a vNext deliverable.

### U6 review closeout

The full independent review found and closed unsafe-boundary forgery, wasm post-close admission,
borrowed-only Task completion, secondary activation-cleanup panic replacement, Query render-path
retired-task scans, Query and Mutation synchronous completion races, receiver-name and ignored-result
checker bypasses, cfg-gated or publicly constructible managed-driver spoofing, a generic `.detach()`
false positive, and managed-versus-legacy documentation mismatches. The final local audit also made
trusted trait method sets exact, removed test-only old-surface growth instead of widening its ledger,
and made release clippy reject no debug-only imports. No actionable review finding remains.

The remaining risks are bounded and assigned: TaskControl atomics have extensive ordered and real
threaded race coverage but no Loom model; wasm admission is unit-tested while full browser reload
belongs to U19; Query/Mutation and the mixed raw-future adapter remain U21 migration surfaces. Their
large legacy files were not split merely to make this unit's line counts smaller because U21 deletes
or replaces those ownership paths. A durable module split should follow U7/U8's concrete UI boundary
or U21's final Resource-native API, not preserve the bridge as a polished second architecture.

### U6 closeout

- All seven U6 scenarios and applicable debug, release, doctest, clippy, async-source, ADR, skill,
  catalog, layering, topology, old-surface, mechanism, formatting, and dependency gates have
  observed passing results.
- M1 is complete: the portable runtime now owns generational identity, scoped Resources,
  transactional Extensions, and acknowledged Task/Subscription quiescence without importing an
  application container, backend, renderer, host, Subsecond, or legacy Query/Mutation package.
- U7 may now remove legacy application-container generic propagation and merge the portable UI/runtime
  integration boundary while preserving the frozen mechanism behavior.

## U7 evidence (complete 2026-07-17)

### Concrete UI/runtime boundary gates

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run --workspace --no-fail-fast` | Pass three times: 11,963/11,963 tests; 4 tests skipped by declared nextest policy; latest run 230.789 seconds with 6 slow tests | Full workspace behavior and consumer graph |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass three times; latest compile finished in 25.69 seconds and includes the post-review target-cfg cleanup | Full workspace |
| `cargo fmt --all -- --check` | Pass | Workspace |
| `git diff --check` and `git diff --cached --check` | Pass | Unstaged and staged working tree |
| `python3 tools/check_consumption_profiles.py` | Pass: default portable and facade profiles | `tools/check_consumption_profiles.py` |
| `python3 tools/check_consumption_profiles.py --ci-profile native` | Pass | Native application profile |
| `python3 tools/check_consumption_profiles.py --ci-profile web` | Pass: warning-free target compile | Real `wasm32-unknown-unknown` application profile |
| `python3 tools/check_consumption_profiles.py --ci-profile mobile` | Pass | Mobile host-common application profile |
| `cargo nextest run -p fretboard --lib -E 'test(default_onboarding_templates_generate_projects_that_compile) | test(key_scaffold_variants_generate_projects_that_compile)'` | Pass: 2/2 scaffold compile matrices; ten generated applications checked | `crates/fretboard/src/scaffold/mod.rs`, `crates/fretboard/src/scaffold/templates.rs` |
| `cargo nextest run -p fret-examples --test custom_effect_overlay_text_surface` | Pass: 15/15 source-policy tests | `apps/fret-examples/tests/custom_effect_overlay_text_surface.rs` |
| `cargo nextest run -p fret-platform-native` | Pass: 6/6 tests | Unsupported-target clipboard cfg cleanup preserves native behavior |
| `cargo nextest run -p fret-ui-gallery --test ui_authoring_surface_import_policies gallery_curated_shadcn_surfaces_stay_explicit` | Pass: 1/1 curated facade surface test | `apps/fret-ui-gallery/tests/ui_authoring_surface_import_policies.rs` |
| `python3 -m unittest tools.test_check_consumption_profiles -v` | Pass: 11 tests | `tools/test_check_consumption_profiles.py` |
| `python3 -m unittest tools.test_check_vnext_ui_boundary -v` | Pass: 49 tests | `tools/test_check_vnext_ui_boundary.py` |
| `python3 -m unittest tools.test_vnext_ui_boundary_downstream -v` | Pass: 1 test; the real downstream package compiles and both retired Host imports fail with `E0432` | `tools/fixtures/vnext-ui-boundary/`, `tools/test_vnext_ui_boundary_downstream.py` |
| `python3 tools/test_vnext_topology_references.py` | Pass: 12 tests | Full-paragraph current-document references fail closed |
| `python3 -m unittest tools.test_legacy_surface_policy -v` | Pass: 72 tests | v3 scanner/checkpoint contract, full-history sticky activation, conservative shallow-history handling, compare-ledger replay plus transition-ledger monotonicity, Rust masking boundaries, exact-root materialization, lineage rejection, and bounded directional rewrites |
| `python3 -m unittest tools.test_check_surface_policy -v` | Pass: 131 tests | `tools/test_check_surface_policy.py` |
| `python3 -m unittest tools.test_check_layering -v` | Pass: 25 tests | `tools/test_check_layering.py` |
| `python3 -m unittest tools.test_vnext_ci_wiring -v` | Pass: 15 tests | `.github/workflows/consistency-checks.yml`, `tools/pre_release.py` |
| `python3 tools/check_vnext_ui_boundary.py` | Pass: concrete UI/runtime source and dependency boundary | `tools/vnext/ui_boundary.py` |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 357e06e29e --verify-compiled-inventory` | Pass: 998 protected mechanism tests; compiled digest `ee9b12e3535bd9000bf63955bae6e15d241b08ff3d0977db152f55aa45b1e15f` | `tools/vnext/mechanism_baseline.toml` |
| `python3 tools/check_layering.py` | Pass: 101 workspace package roles and declared dependency edges checked | `docs/dependency-policy.md` |
| `python3 tools/check_vnext_topology.py` | Pass: package dispositions and CI profiles coherent | `tools/vnext/package_disposition.toml` |
| `python3 tools/check_adr_supersession.py` | Pass: replacement, amendment, active-domain, and alignment graph coherent | ADR graph and `docs/adr/IMPLEMENTATION_ALIGNMENT.md` |
| `python3 tools/check_vnext_async_lifecycle.py` | Pass: U6 owner/quiescence contract preserved through UI migration | `tools/vnext_async_lifecycle/` |
| `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass | `.agents/skills/` |
| `python3 tools/check_workstream_catalog.py` | Pass | `docs/workstreams/README.md` |

The old-surface comparison against
`357e06e29eed6ad78967e2c0973145e0e807ab7f` reaches the expected U7 transition state. The CLI
comparison continues to prove ordinary v2 monotonicity, while active v3 always replays the pinned
`611b19dac79a00bed677a7220e29140a1aa89387` transition base. Schema or digest failure now reports an
explicit skipped scan; a valid pending contract performs the real transition scan before appending
`legacy-surface-active-checkpoint-required`. With scanner contract digest
`12ed0d821631ba809e6a7b1c7753aeb884a4cb1b28e909d9dac306ca81bacf8f`, every undeclared
growth/underflow is closed and checkpoint-required is the only remaining pre-checkpoint diagnostic.
The checkpoint is deliberately generated after the immutable implementation commit and lands in a
separate commit; it is not used to hide implementation changes inside a rewritten baseline.

After the implementation commit exists, the exact closeout sequence is:

```bash
tools/vnext/generate_legacy_surface_checkpoint.py --checkpoint-commit <U7_SHA>
python3 tools/check_surface_policy.py --compare-ref 357e06e29eed6ad78967e2c0973145e0e807ab7f
```

The release-closure check remains an intentional red gate until the later migration, deletion, and
coherent release units. It reports exactly 11 internal edges outside the 51-crate release scope.
Seven are the carried U2 edges: `fret` to `fret-docking`, `fret-imui`, `fret-mutation`,
`fret-ui-editor`, and `fret-workspace`, plus the `fret-ui` and `fret-ui-shadcn` dev dependencies on
`fret-mechanism-harness`. Four are honest U7 transition edges created by making legacy containers
unpublishable rather than pretending they are vNext release products: `fret` to `fret-framework`
and `fret-app`, `fret-ui-kit` to `fret-app`, and `fret-bootstrap` to `fret-app`. U15/U21/U23/U17
own their removal; U7 must not make `fret-app` or `fret-framework` publishable to turn this gate
green early.

### Red/green and migration closure

- The concrete-boundary source gate first exposed the four wasm-only custom-effect reset callbacks
  that still requested `host.models_mut()`. The green implementation introduces the sealed
  `CustomEffectV2WebVariantReset` capability and `reset_controls_from_action`; action callbacks can
  update only typed `Model<T>` values through `ActionCx::update_model`, while setup/internal paths
  may use `ModelStore`. The source-policy suite now rejects raw host-store access in all four demos.
- The first full consumer run exposed stale source-contract assertions, generated scaffold
  templates still naming `App`, gallery construction that had lost the old default-service install,
  and a workbench quick-action path that had regressed from `LocalState` and omitted notification.
  The green migration updates the contracts, installs defaults at the explicit gallery bootstrap,
  compiles all ten scaffold cases with direct `fret-runtime` ownership, and restores redraw plus
  `notify()` after the capability-scoped local-state update.
- The surface-policy fixtures initially encoded host-generic `UiTree`, `ElementContext`, docking,
  and plot-driver shapes. They now exercise the concrete `Application` boundary and explicit narrow
  exceptions. The scanner continues to inspect production template strings while masking Rust
  comments, literals including raw C strings, and pure `#[cfg(test)]` items. Comma-terminated fields,
  variants, match arms, and parameters cannot hide a following production callsite. Exact policy
  fixtures and test harnesses are
  classified outside production callsite accounting. This lane's own `EVIDENCE_AND_GATES.md` and
  `TODO.md` are a separate, digest-bound self-reference exclusion because they describe retired
  vocabulary; current ADRs, architecture docs, user guides, and other active workstream docs remain
  scanned.
- The original pending-v3 check short-circuited the active scan when the caller compared against the
  earlier immutable v2 binding commit. The corrected gate makes activation sticky once the active
  contract exists in the working tree or has ever appeared in the full `HEAD` ancestry, so linear or
  merged committed deletion fails closed instead of restoring v2-only behavior. A shallow history
  that cannot disprove activation is conservatively treated as active, while an unmerged side ref
  does not activate the current lineage. The gate validates even when the caller predates the v2
  ledger and separates caller comparison from the pinned transition base. The comparison v2 ledger
  is replayed exactly against its commit; the transition v2 ledger remains a structurally validated
  monotonic cap because authorized v3 destinations cannot be encoded as frozen v2 fingerprints.
  The v3 compare-to-transition scan then validates directional rewrites, and the v3 checkpoint
  freezes their exact destination fingerprints. Source and destination budgets stay distinct,
  rewrite credit is computed per source cell, and unrelated lineage or undeclared cell growth is
  rejected. A redundant `PlatformCapabilities` installation in the textarea lifecycle test was
  removed after its focused behavior test passed, leaving no U7 transition growth to bless into the
  checkpoint.

### Scenario closure

1. `UiTree` and `ElementContext<'_>` instantiate with `fret_runtime::Application` and no host type
   parameter. Portable dependency profiles contain no winit, wgpu, web SDK, recipes, diagnostics,
   or Subsecond dependency.
2. Event, command, effect, timer, drag, observation, focus, layout, semantics, transform,
   paint-cache, and view-cache tests retain their existing expected outcomes across the 11,963-test
   workspace run.
3. Accessibility action routing is owned by `fret-ui` and preserves focus, value, invoke, scroll,
   selection, query, and stale-node fail-closed behavior. No forwarding accessibility owner remains.
4. The source/type checker rejects `UiHost`, host-generic UI types, replacement catch-all service
   traits, raw `Application`/`ModelStore` access from `ActionCx`, and production dependencies on the
   removed bridge. The runtime `UiHost` module and public bundle are physically deleted; no facade
   forwards them as an advanced escape hatch.
5. `fret-ui-app` has zero reverse dependencies, is absent from workspace metadata and the source
   tree, and its accessibility behavior has moved to the canonical owner rather than an adapter.
6. All in-tree consumers, non-default app profiles, generated scaffolds, and current teaching
   surfaces compile on the concrete boundary without restoring the old public `App`/host surface.

### Contract boundary and residual risk

- ADR 0338 remains `Not implemented`. Deleting the former integrated UI bridge package and
  integrating `fret-ui` directly with `Application` proves only the integrated UI boundary;
  U12-U13/U19 and the release units still
  own backend-neutral render ports, native/web target lifetimes, composition, and final topology.
- ADR 0341 remains `Not implemented`. Concrete action contexts and typed model capabilities are
  substrate, not proof of `ViewCx::listener`, complete current-head membership, code-free retained
  bindings, semantic request commit, or typed-payload deletion.
- ADR 0344 remains `Not implemented`. `UiTree::publish_window_runtime_snapshots` is deliberately
  preserved as a local runtime-service snapshot commit after tree mutation; it is not mounted View
  placement identity, a detached complete candidate, an atomic runtime Window publication head,
  publication-scoped handler/dependency membership, or deferred publication retirement.
- `ActionCx` intentionally exposes neither `Application` nor raw `ModelStore`. More capability
  methods should be added only for repeated, policy-neutral operations; a new host facade would
  recreate the generic propagation U7 removes.
- `AppUi`, `RenderContextAccess`, and direct `ElementContext` integration remain an explicit
  pre-U8 transition and can still recover concrete `Application` authority. U7 does not claim the
  final ordinary-authoring capability matrix; U8 must remove raw application recovery from taught
  `ViewCx`/`ComponentCx` paths while retaining concrete authority only at tree/frame integration
  entry points.
- Accessibility convergence currently performs one full-snapshot capability/binding pass before
  publication and rebuilds the publication node index. Review established the additional
  `O(snapshot_nodes)` work but no user-visible regression; an a11y-active large-tree before/after
  gate and separate binding/publication timing remain required when U9 changes retained
  publication mechanics.
- Physical bridge deletion is a stronger U7 outcome than the plan's temporary-isolation fallback
  because the reverse-dependency ledger reached zero. It does not authorize early deletion of any
  other U20/U23 package.
- U8, U9, U25, and U10 remain the unfinished M2 units. No U7 evidence is used to claim their
  authoring, retention, manifest, safe-point, or patch-coordinator contracts.

### U7 closeout

U7 closes one concrete portable integration boundary across the whole workspace. The migration
removes host-generic multiplication and one obsolete package without replacing either with a broad
catch-all trait or exposing raw runtime authority from `ActionCx`. Full workspace behavior, target
consumption, scaffold, topology, layering, source-policy, mechanism, formatting, and lint gates
pass. The only post-commit administrative step is the separately reviewable legacy-surface
checkpoint v3 described above; U8 must begin from that immutable checkpoint rather than from an
unbound working tree.

## U8 evidence (partial checkpoint 2026-07-18)

U8 remains open. This checkpoint establishes the production authoring spine and the first atomic
Window publication owner plus its first owner-bound listener path without claiming complete event
ingress, epoch rebuild, complete retained products, or final consumer/facade contracts assigned to
the rest of U8 and U9.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-runtime --test view_publication` | Pass: 38/38 | `crates/fret-runtime/tests/view_publication.rs` |
| `cargo nextest run -p fret-runtime 'window_publication::tests'` | Pass: 26/26 | Crate-internal placement owner, stable-key/full-descriptor source reuse/replacement/removal, distinct-placement identity, duplicate-key rejection, managed-ingress fencing, all-source and partial-failure reservation, activation/reaper error and panic normalization, exact source registry/census reaping, Application-shutdown receiver fencing, real Subscription, poisoned-owner cancellation, shutdown ordering, opaque restart diagnostics, draft/retired-head panic isolation, and uninstalled-activator owner reaping tests in `crates/fret-runtime/src/window_publication/tests/` |
| `cargo nextest run -p fret-runtime --no-fail-fast` | Pass: 461/461 across 19 binaries | Complete portable runtime regression suite, including owner/epoch, Resource, Task/Subscription, restart-gate, placement publication, handler publication, and managed Window source contracts |
| `cargo nextest run -p fret-executor --features tokio --no-fail-fast` | Pass: 29/29 across three binaries | Managed executor reservation survives close, abandoned permits unblock drain, unreaped Tokio failure rejects admission, and existing concurrent submit/close, panic, and quiescence contracts remain green |
| `cargo nextest run -p fret-runtime --test window_handler_publication` | Pass: 10/10 | `crates/fret-runtime/tests/window_handler_publication.rs` |
| `cargo nextest run -p fret-ui --test view_listener_publication` | Pass: 1/1 | `crates/fret-ui/tests/view_listener_publication.rs` |
| `cargo nextest run -p fret-ui --test view_tearout` | Pass: 1/1 | `crates/fret-ui/tests/view_tearout.rs` |
| `cargo nextest run -p fret-ui` | Pass: 1,277/1,277 across eleven binaries | `crates/fret-ui/src/`, `crates/fret-ui/tests/` |
| `python3 tools/test_vnext_authoring.py` | Pass: 7/7 production-backed downstream cases | `tools/fixtures/vnext-authoring/` |
| `python3 tools/test_vnext_facade_authoring.py` | Pass: facade-only downstream composition | `tools/fixtures/vnext-facade-authoring/` |
| `python3 tools/test_vnext_ci_wiring.py` | Pass: 15/15 | `.github/workflows/consistency-checks.yml`, `tools/pre_release.py` |
| `cargo nextest run --workspace --no-fail-fast --status-level fail --final-status-level slow` | Pass: 12,074/12,074 across 723 binaries; 4 tests skipped by declared nextest policy; 326.644 seconds with 6 slow tests after a 33m 51s all-target test build | Workspace |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass in 1m 21s | Workspace |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Reviewed: no new U8 production module reaches 800 lines; the runtime publication facade is 31 lines, source contract/declaration/registry modules are 314/300/764 lines, the publication store/retirement/subscription-index modules are 713/143/110 lines, and split support/lifecycle/source tests are 407/577/801 lines | `crates/fret-runtime/src/window_publication.rs`, `crates/fret-runtime/src/window_publication/{store,subscription_binding,tests}/` |
| `python3 -m unittest tools.test_legacy_surface_policy -v` | Pass: 77/77 | Active v3 checkpoint generation, immutable-baseline validation, monotonic allowance shrink, and exact replacement diagnostics |
| `python3 -m unittest tools.test_check_surface_policy -v` | Pass: 131/131 | Full surface-policy orchestration and v3 activation/transition coverage |
| `python3 tools/vnext/shrink_legacy_surface_checkpoint.py` | Pass: idempotent `unchanged` after shrinking 27 rows and 42 callsites (`38,111 -> 38,069`) | `tools/vnext/legacy_surface_v3_allowance.toml`; U7 checkpoint commit and every baseline field remain unchanged |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | Ordinary post-checkpoint comparison rejects allowance growth, replacement fingerprints, and baseline rebinding |
| `cargo fmt --all -- --check` | Pass | Workspace |
| `git diff --check` | Pass | Working tree |

### Scenario closure

| U8 scenario | Status | Evidence and remaining work |
| --- | --- | --- |
| 1. RenderOnce-only downstream direct children | Green | The production-backed fixture implements only `RenderOnce`, composes through `child`/`children`, and lowers through the real `fret-ui` blanket with no derive, adapter, ID, host generic, or raw context. |
| 2. Advanced IntoElement lane and overlap rejection | Green | The same fixture compiles a direct advanced element and rejects an intentional dual-lane implementation with E0119. The supported `ElementOutput` sink admits one root from an advanced element; only explicit Fragment lowering can open multi-root output. |
| 3. Explicit keyed Fragment roots | Green | Tuple/multiple-root output fails to compile; explicit Fragment publishes every keyed root. Duplicate keyed leaf and RenderOnce output fail before detached mount mutation and leave the old runtime head/UI product unchanged. |
| 4. ComponentCx capability matrix | Green | Compile-fail cases reject Entity reads, application mutation, persistent local state, Task/Subscription creation, Extension mutation, renderer/platform access, raw ElementContext access, deref, and mutable escape hatches. |
| 5. ViewCx listener and scoped UpdateCx | Green for the typed activation bridge | `ViewCx::listener` creates a move-only pending owner/epoch carrier; typed Pressable lowering installs it into an inactive segment, retains only a sealed binding advertisement, activates it through immutable current-publication membership, derives Window scope internally, and opens one checked `UpdateCx<V>`. Compile-fail cases reject broader Application/scope authority, borrow escape, Clone, and Send. Pointer, keyboard, accessibility, and specialized-context migration remains U9 work rather than a second raw callback path. |
| 6. Parent/two-child tear-out journey | Green for the authoring/publication contract | A real parent View stores and directly embeds two child Entities. The test updates one child, publishes the same tear-out Entity in a second Window, omits its source occurrence in the next source publication, re-resolves Window Resources, rejects both retired placements as stale, and proves parent/stationary/final tear-out weak release. The harness consumes exact placement invalidations with explicit whole-Window republishes; this does not claim a production selective-rerender scheduler. |
| 7. Direct/nested component Resource observation | Green for the current publication spine | Required and optional reads aggregate into the enclosing View attempt; View and nested RenderOnce code propagate failures with `?` through the same IntoElement pipeline; a missing required Resource rejects detached preparation while preserving the current publication. Slot/revision changes target exact current `(Window, placement, publication)` coordinates, stale coordinates are filtered, and a replacement publication plus final Entity release cannot revive either direct or nested Resource dependencies. Full epoch-rebuild behavior remains U10 scenario 7 work. |
| 8. Same-epoch Window move and placement Subscription | Green for the safe typed U8 contract | Entity identity, independent source/target placements, Window Resource rebinding, and the placement child-owner substrate are proven. Owners survive same-placement republication and close exactly on new candidate-owned placement abort/omission, source retirement, Window close, or ancestor Entity close without closing the target placement. A composed `ViewCx::subscribe` tear-out publishes one Entity in two Windows, routes each event through its fixed Window Resource scope, removes only the source placement, rejects old source ingress immediately, and keeps the target binding live through unregister acknowledgement. The sole declaration transaction also proves stable-key/full-descriptor reuse, distinct source identity across placements, replacement, removal, duplicate rejection, current-head managed ingress, mixed-lane all-source executor reservation with zero-activation partial failure, exclusive post-commit Application authority, activation/reaper panic fencing after cancellation reachability, exact affected-Window retirement, unregister/census reaping, and Window-Resource/shutdown ordering. Native focus registration executes end to end; the browser visibility journey is wasm-linked pending a supported WebDriver. Complete production source families and legacy event-path deletion remain U9/U13/U19 work; typed Entity destruction/recreation from explicit code-free state remains U10 scenario 7. |
| 9. Exact default facade | Partial | `fret` precisely re-exports the twelve vNext control-plane nouns and places AuthoringError/Fragment/ParentElement under `fret::authoring`; a facade-only crate names the error and composes Entity, RenderOnce, and Fragment. Legacy `AppUi`, `UiChild`, `IntoUiElement`, and consumer teaching remain until U15/U16/U21/U22 migration and deletion. |

### Publication and shutdown contracts

- `fret-runtime` owns generational placements, attempts, one Window head, exact Entity/Resource
  dependencies, inactive handler batches, immutable handler membership, shared render-pin batches,
  stale-coordinate filtering, one child lifetime owner per placement, tombstoned last-owner
  release, and panic-isolated abort/retirement. The child owner is reused by the same placement in
  later publications and enters the existing owner/quiescence engine on every physical placement
  removal path. A real U6 Subscription tracer remains Open across same-placement republication,
  closes its ingress gate at physical retirement, holds the placement owner in Closing, runs its
  unregister driver once, and releases the owner only after terminal acknowledgement. The tracer
  is crate-internal: downstream code cannot obtain a placement `CodeOrigin` and bypass the future
  declarative membership contract.
- The composed UI tear-out journey uses no move command: the target Window publishes the same
  Entity, then the source Window's next publication omits the old occurrence. A brief dual-placement
  interval is expected because each Window head is an independent visibility transaction.
- Prepare remains type-state serialized by the UI authority and mutable Application borrow. It
  rejects foreign authority, duplicate placement attempts, self-dependency, changed Entity or
  Resource revisions, changed scope resolution, and stale publications before head mutation.
  Beginning any publication also enrolls its Window under the validated authority, so an ordinary
  scope/workspace close cannot bypass placement retirement. The former manual `manage_window`
  capability is deleted; no caller can add a fresh managed Window after restart admission closes.
- `WindowUiRuntime` builds detached tree/frame/element-state/scroll products, inserts the UI
  product and code-free activation binding map before the single runtime publish, and retires both
  sides together. It lives under the explicit `fret_ui::publication` integration path rather than
  the ordinary authoring root.
- Window handler invocation accepts no caller-selected `ScopeId`; it resolves current publication
  membership, binding kind, runtime registry metadata, and Window scope before constructing the
  fixed-scope update context. Generic direct handler APIs reject publication-owned entries.
- Window source factories are frame-local carriers until prepare moves them into the code registry;
  a committed activation briefly reclassifies the carrier as active execution. The retained
  publication stores only source IDs, full code-free descriptors, and handler bindings. External
  receivers enqueue bounded `Arc<[u8]>` payloads, while payload interpretation occurs only after
  current-head membership and the exact runtime-issued managed Subscription capability both pass.
  Same identity/full descriptor reuses one source and swaps the callback; changed or removed
  sources are stale at the head swap and unregister asynchronously. Every new source obtains a
  permit for its exact Send or Local lane before the first activator runs, so executor admission
  failure cannot leave a partially exposed source. Stable placement/key source order is prepared
  once with the publication rather than recomputed on every drain.
- Single- and multi-Window shutdown use the same stable preflight and persisted structural close
  transaction. All placement roots are fenced before reaping; a pending unregister keeps the
  transaction retryable and blocks Window Resource teardown; sibling cleanup continues after a
  destructor panic; and final scope/platform unbinding occurs only after retirement reaches a
  terminal state. A placement already marked Poisoned still closes its asynchronous ingress and
  requests cancellation. Normal publication APIs remain rejected after restart fencing, while the
  authority can resume only the exact persisted platform-Window retirement. Public failures name
  the Window, not the internal placement owner. Any owner-bearing restart reason raised by
  placement-local work is normalized to `UiPlacementWorkFailed` before it reaches the public
  restart gate.
- This is not U9 completion. A narrow source gate proves only that the direct
  `WindowUiPublication` field declaration contains no callback spellings or component carriers. It
  does not recursively classify tree/frame/state field types. The exhaustive carrier census,
  replacement of every remaining retained callback with HandlerId metadata, cache membership
  products, interaction snapshot, and scan-free proof remain owned by U9.

### Debt deletion and retained evidence

- Deleted `docs/audits/fearless-refactor-user-facing-api.md` because it had no live prose
  backlinks, prescribed the superseded ElementContext/compatibility/macro doctrine, and is replaced
  by ADR 0334 plus this workstream.
- Deleted the stale API-ergonomics and generated repo-reference-link audit snapshots, the superseded
  shadcn combobox shell plan, and the unused Radix golden note. None had a live prose backlink or
  remaining unique contract. Deleted `tools/audit_repo_ref_doc_links.py` as well: it had no CI,
  release, test, or maintainer consumer, treated any GitHub URL in a document as proof for every
  referenced repository, and returned success for the default missing-link backlog. No canonical
  contract or enforced gate depended on it.
- Deleted the standalone `vnext-coherence` fixture after the production-backed authoring fixture
  subsumed every positive and negative language case. Its U1 result remains labeled historical in
  this ledger; no dead command remains in the current gate list.
- Retained the immutable U7 legacy-surface checkpoint (`checkpoint_commit =
  2b63c6d385c49912fdd16904f1d5d977b8f8d53e`) as the historical baseline. U8 uses the dedicated
  monotonic shrink tool to remove 42 obsolete allowance fingerprints without rewriting a baseline,
  growing an allowance, or rebinding that checkpoint. `generate_legacy_surface_checkpoint.py`
  remains a one-time U7 bootstrap, not an ordinary migration command.
- Retained superseded ADRs, closed workstreams, authority/prepare compile-fail cases, panic
  lifecycle tests, and `docs/fearless-refactoring.md` because they still provide decision history,
  type-level serialization proof, failure recovery evidence, or an explicit migration boundary.

### Residual architecture work

- Completed the publication module split before listener staging and split the expanded source
  failure matrix before it could recreate a god file: `window_publication.rs` is a 31-line facade;
  test support, lifecycle cases, and source reconciliation cases are separate, cohesive modules;
  only the source test module crosses the 800-line reporting threshold, at 801 lines. Private
  attempt, authority, contract, handler-binding, source contract/declaration/
  registry, transaction, store, and Application-integration modules own the implementation. The
  sealed/doc-hidden sibling-crate contract is an advanced integration seam, not a public
  compatibility promise.
- Closed render failure ergonomics before broad consumer migration: ordinary View/Component
  Resource reads propagate through a transparent `Result<T, AuthoringError>` output, so authors use
  `?` rather than unwrap while the existing publication remains authoritative on failure.
- Preserve the implemented Window Subscription transaction behind one safe typed `ViewCx`
  declaration API and narrow native/web source adapters. Do not leak the internal activator,
  `SendDriverPermit`, raw byte receiver, placement origin, or source ID into ordinary authoring; do
  not add a GPUI-style detach, render-time external registration, retained raw callback, or
  parallel live-handler path.
- Complete U8's production RenderOnce and R29 evidence.
  Final facade deletion remains a downstream migration acceptance dependency under
  U15/U16/U21/U22/U23, not another U8 mechanism. Structural epoch rebuild remains an explicit U10
  acceptance contract.

## Review tail

Full-diff simplification and independent correctness, reliability, API, testing, performance,
standards, maintainability, adversarial, agent-native, and learnings review ran before closeout.
The review found and fixed single-Window panic divergence, per-node lowering allocation, hidden
advanced implementation types, an over-broad ComponentCx Entity capability, a missing facade error
type, two test-only public inspection methods, untested Entity freshness branches, and stale host
wiring/code-free claims. Advanced zero/multiple-output rejection and nested duplicate-ID traversal
now have public-path regressions. The listener slice also replaced quadratic handler-to-attempt
validation with one indexed pass, made duplicate/kind advertisement sealing fail closed, and fixed
the final uninstalled listener carrier so it reaps a newly unblocked owner while isolating Entity
destructor panics. The placement-owner review additionally removed a raw `CodeOrigin` capability,
made overlapping close roots merge, changed publication cleanup to fence sibling roots before
reaping, made publication authority-managed by construction, made Poisoned owners cancel
asynchronous work, isolated candidate/retired-head reaper panics, and kept the exact pending
platform-Window retirement reachable after restart fencing. The final API pass then deleted manual
Window enrollment and normalized every placement-owner restart reason so neither direct nor nested
errors expose internal owner IDs. UI-managed Window shutdown now waits for placement
acknowledgement before Resource teardown.
The Window source review additionally closed Application-shutdown receiver reachability, removed
the generic Subscription layer's reverse dependency on Window publication identity, introduced an
unforgeable managed-ingress capability, made source registry/census reaping observable, normalized
activator panics, made every activation failure abandon remaining prepared sources, moved the
`FutureSpawner` reservation contract into the runtime port, rejected Tokio reservations after an
unreaped executor failure, replaced an unsafe test fake's false immediate drain with tracked
reservation/driver state, and split the expanded source test matrix into bounded modules.
The final correctness pass then retained the exclusive Application borrow through post-commit
completion, reserved every source driver before running any activator, committed source
cancellation reachability before arbitrary owner reaping, and replaced cross-Window source scans
with exact retained-publication lookup. The invalid repo-reference link audit was deleted instead
of preserving a passing script that proved no useful contract.
Actual UI-product field panic injection remains a test gap; U9 still owns recursive retention proof
rather than extending the U8 lexical guard.

## U8 typed Window source evidence (partial checkpoint 2026-07-19)

U8 remains open. This checkpoint advances scenario 8 from a runtime-internal transaction to safe
ordinary authoring, one UI publication path, exact Send/Local executor lanes, and two narrow
target-backed adapters. It does not claim complete production event ingress, a complete native/web host,
legacy event-path deletion, complete retained products, structural epoch rebuild, final facade
migration, or the R29 author scorecard.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `python3 tools/test_vnext_authoring.py` | Pass: 8/8 production-backed downstream policy cases | `tools/fixtures/vnext-authoring/`; safe `ViewCx::subscribe` is positive while `ComponentCx::subscribe` remains rejected |
| `python3 tools/test_vnext_facade_authoring.py` | Pass | The ordinary facade remains the twelve-noun surface; source-adapter protocol stays namespaced |
| `cargo nextest run -p fret-runtime --no-fail-fast` | Pass: 467/467 across 19 binaries | Runtime publication reconciliation, mixed Send/Local reservation, source lifecycle, shutdown, handler, Resource, and owner/epoch regressions |
| `cargo nextest run -p fret-runtime --lib -E 'test(/window_publication::tests/)' --no-fail-fast` | Pass: 31/31 | Reversed declaration order, middle-activation tail cleanup, unbound Window cleanup, and the complete focused publication lifecycle matrix |
| `cargo nextest run -p fret-ui --no-fail-fast --status-level fail` | Pass: 1,279/1,279 across 12 binaries | Complete UI regression suite, including `view_subscription_publication` |
| `cargo nextest run -p fret-ui --test view_subscription_publication --no-fail-fast` | Pass: 2/2 | Safe authoring journey plus exact committed-publication error after post-commit activation failure |
| `cargo nextest run -p fret-executor --features tokio --no-fail-fast` | Pass: 29/29 across three binaries | Managed reservation and quiescence regressions |
| `cargo nextest run -p fret-executor --features wasm --no-fail-fast` | Pass: 18/18 across three binaries | Wasm admission reservations, pre-close submission, abandonment, and single drain-claim state machine |
| `cargo check -p fret-executor --features wasm --target wasm32-unknown-unknown --all-targets` | Pass | Production `WasmSpawner`, including Local-driver reservation, compiles for its real target |
| `cargo clippy -p fret-executor --features wasm --target wasm32-unknown-unknown --all-targets -- -D warnings` | Pass | Production wasm executor lane is warning-free |
| `cargo nextest run -p fret-host-winit --no-fail-fast` | Pass: 5/5 across two binaries | Real `WindowEvent::Focused(true/false)` mapping, registration, delivery, exact unregister, and late-ingress fencing |
| `cargo check -p fret-host-web --target wasm32-unknown-unknown --all-targets` | Pass | Browser-local adapter plus all wasm test code type-checks |
| `cargo test -p fret-host-web --target wasm32-unknown-unknown --no-run` | Pass: wasm test executable linked | Real `document.visibilitychange` registration/removal and publication journey are buildable for the browser target |
| `cargo clippy -p fret-runtime -p fret-ui -p fret-executor -p fret-host-winit -p fret-host-web --all-targets -- -D warnings` | Pass | Changed native target surfaces |
| `cargo clippy -p fret-host-web --target wasm32-unknown-unknown --all-targets -- -D warnings` | Pass | Web adapter and browser tests |
| `python3 tools/check_layering.py` | Pass: 103 package roles | Host adapters do not leak target or ecosystem dependencies into portable layers |
| `python3 tools/check_vnext_topology.py` | Pass: 104 classified packages, 22 app-only profiles | Both target host tracer crates are present in the package ledger |
| `python3 tools/test_vnext_topology_references.py -v` | Pass: 12/12 | Versioned generated surface-allowance manifests are excluded from active product-reference scans |
| `python3 tools/test_check_vnext_topology.py -v` | Pass: 4/4 | Topology CLI behavior remains stable |
| `python3 tools/test_vnext_ci_wiring.py` | Pass: 15/15 | Existing U8 release/CI contract remains connected |
| `python3 tools/check_adr_supersession.py` | Pass | Frozen replacement/amendment edges remain coherent |
| `python3 tools/check_workstream_catalog.py` | Pass: 544 dedicated directories and 47 standalone notes | Workstream indexes remain coherent |
| `python3 -m unittest tools.test_legacy_surface_policy -v` | Pass: 78/78 | Active checkpoint replay uses checkpoint-era scan roots while clean packages added later remain covered by the current scan |
| `python3 -m unittest tools.test_check_surface_policy -v` | Pass: 131/131 | Full surface-policy orchestration remains fail-closed around the active checkpoint scanner |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | The two new host roots enter migrated and zero without rebinding the immutable U7 transition/checkpoint |

The browser wasm test binary was linked but not executed: this machine has Safari only, while the
configured `wasm-bindgen-test` browser runner requires an available supported WebDriver/browser.
This is recorded as an environment gap, not a passing runtime result.

### Scenario 8 advancement

- `ViewCx::subscribe(key, source, callback)` records desired placement-local state only. It returns
  no handle and exposes no receiver, permit, source ID, placement, scope, origin, publication ID, or
  Application authority.
- UI lowering collects typed declarations with the View attempt, prepares handlers and sources in
  one candidate, swaps one Window head, then explicitly completes post-commit activation. The
  public UI journey proves activation-after-commit, exact descriptor reuse with a new callback
  generation, current-membership delivery, runtime-derived Window Resource scope, exact
  committed-publication error reporting after activation failure, and shutdown.
- Driver kind is complete descriptor state. Mixed Send/Local batches reserve every executor slot
  before any activator can expose external ingress; partial reservation failure activates none.
  Adapters construct that lane into the descriptor once; no second trait constant can disagree with
  reconciliation identity. Stable publication source order is also prepared once rather than
  re-ranked and re-sorted on every drain. Reversed placement/attempt/declaration input proves that
  order, and a three-source middle failure proves the complete unstarted tail and unused permits are
  abandoned. An unbound Window aborts prepared sources before restart; a source-free publication
  completes without a platform binding.
- `fret-host-winit` owns a Send focus source over real winit events. `fret-host-web` owns a Local
  document-visibility source over a real DOM callback. Each installs a cancellation-reachable
  unregister driver before registration can publish ingress. The web cleanup retains exact hub
  identity and quarantines a still-registered fenced closure if DOM removal fails. The production
  wasm executor implements the same Local reservation lane used by that adapter.
- Complete pointer, keyboard, accessibility, IME, focus-policy, and Window lifecycle source
  families remain U8/U9/U13/U19 work. U9 also owns an empty-to-ready source index so idle Window
  drains visit only ready sources without a full current-source scan. Typed Entity reconstruction
  remains U10 scenario 7.

### Debt and evidence decision

- Removed five obsolete legacy-surface allowance callsites after replacing an ADR list of deleted
  API spellings with domain-level migration language; the immutable U7 checkpoint was not rebound.
- Fixed the topology scanner's self-reference bug so every versioned generated
  `legacy_surface_*_allowance.toml` manifest is excluded from active product-reference scanning.
- Fixed the surface gate's root time boundary: current packages use the current disposition, while
  historical transition/checkpoint replay derives roots from the checkpoint commit. New clean crates
  therefore cannot retroactively become requirements of the immutable U7 transition ledger.
- No additional authoritative ADR, closed workstream, authority/prepare compile-fail test, panic
  lifecycle test, or source failure-matrix test was deleted. Each still carries unique contract or
  recovery evidence.

### Review closure

- Formal correctness, API-contract, reliability, maintainability, performance, standards, and test
  review identified two release-blocking gaps: prepared sources could survive a failed
  platform-Window lookup, and `WindowUiRuntime` discarded the post-commit activation outcome. Both
  now have typed behavior and focused regressions.
- The same review tightened the unsafe adapter cancellation handshake, exact web hub identity
  lifetime, DOM removal-failure quarantine, internal descriptor API visibility, negative native/web
  payload evidence, stable-order evidence, batch-tail cleanup, and production wasm executor gates.
- Post-fix validation rejected the stale pre-fix findings against the current tree. Browser
  execution remains an explicit environment gap rather than a review waiver.

## U8 fallible render output evidence (partial checkpoint 2026-07-19)

U8 remains open. This slice closes the render-failure ergonomics prerequisite for broad consumer
migration without adding a second render trait, a panic-based control flow, a default Resource
value, or another taught control-plane noun.

### Outcome and wiring

- Infallible View and RenderOnce implementations still return an element directly.
- A fallible implementation may use `?` and return `Ok(element)` behind its existing
  `impl IntoElement` signature. The opaque concrete type is `Result<T, AuthoringError>`.
- The Result lowers through one hidden frame-local carrier. `Ok(T)` forwards into the existing
  lowering path; `Err` records the first candidate error, stops later child/batch consumption, and
  emits no partial root.
- Required Resource absence remains a structured error. Optional absence remains `Ok(None)`.
  Direct View and nested Component failures both reject detached preparation and leave the current
  Window publication authoritative.
- Failed candidates do not become live dependency interests. An initially missing required
  Resource can be provided and the same View can be published successfully by an explicit retry;
  automatic code-free retry remains a U9 scheduling decision.
- Candidate abort reclaims a View placement lowered by an earlier sibling. The transaction covers
  Fret-owned publication products, not arbitrary user render side effects or user panics.
- The downstream `fret-ui` fixture executes this path, while the facade-only fixture proves the
  author does not need to name a second return trait or import an advanced carrier.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --test component_resource_observation --test window_ui_publication --no-fail-fast` | Pass: 28/28 | Direct/nested `?` propagation, initial explicit retry and release, first-error batch/child-entry stop, partial-candidate placement reclamation, and current-head preservation |
| `python3 tools/test_vnext_authoring.py` | Pass: 8/8 | Real downstream View uses `? + Ok(...)`; direct RenderOnce and advanced lanes remain unchanged |
| `python3 tools/test_vnext_facade_authoring.py` | Pass | Facade-only Resource View compiles with the fallible output and only taught/namespaced imports |
| `cargo check -p fret-ui --all-targets` | Pass | The new carrier and every UI target compile |
| `cargo nextest run -p fret-ui --no-fail-fast --status-level fail` | Pass: 1286/1286 | Complete mechanism-crate regression suite after review-driven fail-stop hardening |
| `cargo clippy -p fret-ui -p fret --all-targets -- -D warnings` | Pass | Mechanism and default facade targets remain warning-free |
| `RUSTDOCFLAGS='-Dwarnings' cargo doc -p fret-ui --no-deps` and `cargo doc -p fret --no-deps` | Pass | Public and facade documentation links resolve under strict warnings |
| `python3 tools/check_layering.py` | Pass: 103 package roles | No crate-boundary regression |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | No forbidden public-surface growth against the bound U7 checkpoint |

The initial focused compile was red with E0277 because `Result<TextProps, AuthoringError>` did not
implement `IntoElement`. Review-driven red tests then showed finite batch iterators consumed their
tail after the first error; both unkeyed and keyed lowering now stop at the error boundary. Adding
the transparent carrier and fail-stop behavior made the same author-owned source compile and all
focused failure, cleanup, and retry tests pass. Final facade deletion, consumer migration, retained
product closure, automatic failed-candidate retry policy, and the R29 scorecard remain separate
U8/U9/U15/U16/U21/U22 work.

`ce-simplify-code` ran three independent reuse, quality, and efficiency passes with no findings.
The subsequent seven-lens correctness, standards, testing, maintainability, API-contract,
reliability, and adversarial review found no blocking defect. Its testing follow-up identified three
false-green risks in the new regressions; all three were fixed, the focused suite stayed green, and
the follow-up returned no remaining findings. A different-provider cross-model route was not
installed on this host, so the adversarial fallback ran locally and this limitation remains explicit
review coverage rather than an independence claim.

## U9 code-free retained-product evidence (partial checkpoint 2026-07-19)

U9 remains open. These slices remove one real cross-frame callback family, the generic
boundary-output family, and one Window-owned advanced-element allocation pool, then expand the
inventory-bound retained-owner ledger without claiming that the full retained owner graph is
classified.

### Outcome

- `TextInputFilterSpec` is an exhaustive five-boolean descriptor under the advanced element
  namespace. An exhaustive Rust destructure makes adding a field fail compilation until its
  code-free proof is updated.
- `TextInputProps` and retained `TextInput` store the descriptor by value. The former
  `TextInputInsertFilter`, `InputTextCustomFilter`, and `InputTextOptions::custom_filter` surfaces
  are deleted with no compatibility alias.
- The mechanism owns one implementation of the transform. IMUI retains only the named
  `InputTextFilters` component policy and lowers it into the descriptor.
- The filter runs after single-line clipboard normalization and on primary selection, IME commit,
  accessibility value mutation, and platform UTF-16 replacement. A rejected IME commit clears
  composition and restores the saved selection without consuming the replacement range, while
  duplicate suppression remains keyed to the original platform text. The platform marked-text
  path also retires an active composition when the final commit is rejected.
- Generic boundary `Any`/`TypeId` output storage and the Canvas/ManagedSurface generic
  `set_output`/`output` forwarding APIs are deleted. VirtualList uses the concrete
  `VirtualListPrepaintWindowOutput` slot and its real production key/reset/removal lifecycle is
  covered; docking, minimap, and ManagedSurface use direct or specialized state rather than a
  retained type map.
- Canvas accepts only the sealed indexed `BoundarySceneFragmentProduct`. Code-editor prepaint
  lowers its transient `RowSceneReplayPlan` into stable fragment IDs, paint performs ID lookup, and
  every retained `SceneChunk` owns its exact `SceneChunkResourceClosure`. Every replay consumes a
  must-use completeness report before emitting retained ops; released resources trigger precise
  row eviction, direct-paint fallback, and fresh prepaint scheduling. The previous aggregated Canvas
  hosted-resource DTO and public `CanvasSceneCapture` scratch carrier were deleted.
- The boundary-local scene product is deliberately not a complete Window frame manifest. Its
  entries expose no boundary-to-`SceneChunkManifest` projection and cannot authorize chunk-native
  frame execution. Ordinary UI therefore remains explicitly on FlatCompat until U12/U18 establish
  a complete Window-level render product.
- Element child vectors are now built as frame-local values. The Window-owned
  `Vec<Vec<AnyElement>>` pool, take/restore methods, retained-memory diagnostics, frame counters,
  bundle-analysis projections, and two implementation-only tests are deleted. The old symbols are
  resurrection-gated. Historical captures still explain the allocation cost, but any replacement
  optimization must be an epoch-bounded frame carrier with a safe-point proof.
- `tools/check_code_retention_zones.py` binds ten exact owners to field-inventory digests, fully
  analyzes eight selected fields, recursively validates exact cross-file sealed definitions, detects
  custom `Drop` glue anywhere in each selected type's owning crate, and scans production Rust for
  removed symbols. Qualified local types cannot evade analysis by borrowing an auto-trait or stable
  container terminal name. Unanalyzed sibling fields are still checked for direct and known-local
  recursive code carriers and require an explicit owner coverage debt. Normal mode reports six
  exact field debts plus six coverage debts; `--require-zero-debt` rejects all twelve by design.
- Maintainers can print a replacement inventory digest with
  `python3 tools/check_code_retention_zones.py --print-owner-inventory PATH:ITEM`. A digest update is
  valid only after each changed field has an exact zone/debt, is listed as a nested non-zone field
  in `fully_analyzed_fields`, or the remaining incomplete coverage is kept explicit.
- The protected mechanism baseline remains at a 995-test minimum. Six tests for the deleted generic
  or partial-frame contracts were removed; sealed construction, boundary key/removal, real
  VirtualList production lifecycle, and Canvas resource-loss recovery now protect the valid
  outcomes. The baseline change-control record binds this contract replacement to ADR 0342 rather
  than weakening the minimum.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 60/60 | Parser, owner inventory, explicit/grouped/chained aliases, glob and inline-root shadow resistance, exact cross-file sealed paths, aliased owning-crate `Drop` glue, carrier-family, exact-ledger, removed-symbol, path/symlink, policy, and CLI regressions |
| `python3 tools/check_code_retention_zones.py` | Pass: 10 owners, 8 exact retained fields, 6 field debts, 6 coverage debts, and 17 removed identifiers absent from 6,841 production Rust files | Exact U9 owner/field ledger, nested-owner aliases, deleted-surface gate, and advanced-element pool resurrection guard |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 12 violations (6 `temporary-debt-remains` + 6 `retained-owner-coverage-debt-remains`) | U9 closeout cannot pass while any code-bearing field or incomplete owner classification remains |
| `cargo check -p fret-ui -p fret-bootstrap -p fret-diag --all-targets --all-features` | Pass | Frame-local child collection plus the complete producer/bootstrap/parser diagnostic deletion compiles |
| `cargo nextest run -p fret-ui -p fret-bootstrap -p fret-diag -E 'test(/element|children|bundle_stats|perf_key|memory_summary/)'` | Pass: 179/179 across 16 binaries | Child-tree behavior, element state, identity, diagnostics registry, bundle stats, and memory-summary paths remain coherent after retiring the pool contract |
| `cargo nextest run -p fret-ui --all-features --no-fail-fast` | Pass: 1,301/1,301 | Full UI mechanism and publication regression suite after deleting the pool and its implementation-only test |
| `cargo nextest run -p fret-bootstrap --all-features --no-fail-fast` | Pass: 220/220 | Full bootstrap diagnostic serialization and integration suite after removing the retired fields |
| `cargo nextest run -p fret-diag --all-features --no-fail-fast` | Pass: 907/907 | Full diagnostic parser, report, registry, evidence-index, and memory-summary suite after deleting the retired metric family |
| `cargo clippy -p fret-ui -p fret-bootstrap -p fret-diag --all-targets --all-features -- -D warnings` | Pass | All targets directly changed by the frame-local child-vector slice remain warning-free |
| `cargo check -p fret-ui -p fret-ui-kit -p fret-imui --all-targets` | Pass | Mechanism, policy adapter, and immediate-mode facade compile |
| `cargo clippy -p fret-ui -p fret-ui-kit -p fret-imui --all-targets -- -D warnings` | Pass | All directly affected targets remain warning-free |
| `cargo nextest run -p fret-ui -p fret-ui-kit -p fret-imui --all-features --no-fail-fast` | Pass: 2,300/2,300 across 46 binaries | Full affected mechanism, policy, and facade regression suite |
| `cargo nextest run -p fret-ui -E 'test(/^text::input::tests::text_input_filter_spec/) or test(/^text::input::tests::rejected_ime_commit/) or test(/^text::input::tests::rejected_platform_ime_commit/)' --no-fail-fast` | Pass: 10/10 | Explicit character policy, direct text, clipboard, primary selection, accessibility mutation, IME transform/dedupe/rejection with selection restoration, and marked platform replacement |
| `cargo nextest run -p fret-imui -E 'test(input_text_named_filters) \| test(input_text_numeric_filters)' --no-fail-fast` | Pass: 2/2 | Named and numeric IMUI policy behavior |
| `cargo nextest run -p fret-ui-kit --test imui_input_text_options_smoke --features imui --no-fail-fast` | Pass: 2/2 | Public IMUI defaults after custom callback deletion |
| Two `python3 tools/vnext/shrink_legacy_surface_checkpoint.py --write` passes followed by `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass: the same 5 allowance rows lose 17 callsites in total (`38,064 -> 38,054 -> 38,047`), then remain idempotent | U7 baseline and scanner contract remain immutable; both U9 slices only shrink the legacy allowance |
| `cargo nextest run -p fret-code-editor --all-features -E 'test(row_scene_replay_plan_lowers_to_indexed_code_free_product) or test(prepaint_row_scene_product_owns_resources_per_indexed_fragment) or test(prepaint_row_scene_replay_plan_moves_row_text_work_out_of_paint) or test(prepaint_row_scene_replay_plan_skips_only_inline_preedit_rows) or test(planned_replay_rows_with_selection_still_paint_overlay)' --no-fail-fast` | Pass: 5/5 | Transient plan lowering, indexed product ownership, exact per-fragment resource closure, stable-ID paint replay, overlay, and inline-preedit behavior |
| `cargo nextest run -p fret-ui -E 'test(scene_fragment_product_rejects_invalid_build_inputs) or test(sealed_boundary_products_reset_when_prepaint_key_changes) or test(sealed_boundary_products_are_destroyed_with_removed_boundary) or test(canvas_prepaint_publishes_code_free_fragment_without_claiming_frame_coverage)' --no-fail-fast` | Pass: 4/4 | Strict product construction, key-change reset, boundary-removal destruction, and explicit non-authoritative local coverage |
| `cargo nextest run -p fret-ui -E 'test(virtual_list_prepaint_product_follows_production_key_and_node_lifecycle) or test(scene_chunk_resource_touch_reports_required_and_found_completeness)' --no-fail-fast` | Pass: 2/2 | Real interaction-cache/key lifecycle, slot-local clearing, node removal, and fail-closed Canvas resource accounting |
| `cargo nextest run -p fret-code-editor --all-features -E 'test(released_canvas_resources_reject_row_scene_replay_and_rebuild_once)' --no-fail-fast` | Pass: 1/1 | Real Canvas teardown, stale resource rejection, direct fallback, fresh prepaint, and stable replay recovery |
| Earlier independent full `cargo nextest run --all-features --no-fail-fast` passes for `fret-ui`, `fret-code-editor`, `fret-docking`, and `fret-node` | Pass: 1,995/1,995 (`1,302 + 151 + 171 + 371`) | Previous sealed-boundary-product checkpoint; separate package enumeration avoided a local multi-package macOS dyld stall. The current frame-local-vector slice has its own 1,301-test `fret-ui` result above. |
| `cargo check -p fret-code-editor --all-targets --no-default-features` | Pass | The unified cache-store request compiles without syntax-only fields or dead conditional helpers |
| `cargo clippy -p fret-ui -p fret-code-editor -p fret-docking -p fret-node -p fret-bootstrap --all-targets --all-features -- -D warnings` | Pass | All directly affected mechanism, consumer, and bootstrap targets remain warning-free |
| `python3 tools/check_vnext_mechanism_baseline.py` and `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 95b7dff231` | Pass: 997 tracked tests, 995 minimum, contract digest `97d090438df584ec1dbb960c3b5e651ca4857e046cd730e6da79b7b0c9566aea` | Six obsolete generic/partial-frame tests are replaced by five valid sealed-product and lifecycle gates under ADR 0342 change control |

The custom-filter behavior test was deleted because the public behavior itself was deliberately
removed. Named-filter and mechanism regressions were retained and broadened across every ingress.
The custom-filter workstream design and current roadmap/tracker entries are marked superseded
rather than left as current architecture guidance. The legacy 79k-line
`tools/gate_imui_workstream_source.py` remains globally red from pre-existing source-marker drift;
this slice removes only its requirements for the two deleted filter implementation files and does
not use that monolithic snapshot as U9 evidence. It should be deleted with the old generation in
U23 after focused structural gates own its still-valid contracts. Complete retained-owner coverage,
the remaining five field-debt removals, all six coverage-debt removals, callback-to-HandlerId migration
outside this slice, a complete Window-frame product, frame-carrier census, scan elimination,
ready-source indexing, and interaction snapshots remain U9 work.

## U8 exact handler-site association evidence (partial checkpoint 2026-07-19)

U8 and ADR 0341 remain open. This slice removes positional callback association from the vNext
listener/publication mechanism so complete event-family migration can build on an exact primitive.

### Outcome

- `ViewRenderAttempt::listener` allocates one opaque compact site coordinate from a checked monotonic
  counter shared by every render attempt in the detached Window candidate. Its capacity matches the
  publication's handler slots without inflating retained bindings. The coordinate is code-free,
  `#[doc(hidden)]` cross-crate integration metadata and is not a taught authoring noun or stable
  identity across publications; pending handlers validate their render attempt separately.
- Direct handlers and Window Subscription callbacks retain their sites through inactive registry
  installation. The runtime canonicalizes installation by site, while preparation rejects duplicate
  sites and constructs direct and Subscription bindings by exact lookup rather than split counts or
  positional `zip`. `PreparedWindowHandlerBinding` carries the association only until UI sealing;
  sealing strips it from the retained `WindowHandlerBinding` before publication.
- UI lowering advertises each listener site with its element and handler kind. Sealing rejects
  duplicate, missing, extra, or wrong-kind bindings and installs the exact binding even when the
  runtime binding vector is reordered. Focused negative cases cover count mismatch, duplicate site,
  missing site, wrong kind, and duplicate element binding.
- This foundation does not claim that legacy activation/pointer/keyboard/accessibility hook stores
  are migrated. Those callback-bearing retained families remain explicit U8/U9 work.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo check -j 1 -p fret-runtime -p fret-ui --all-targets` | Pass | Runtime/UI production and test targets agree on the sealed cross-crate site coordinate; serial build avoids host memory contention |
| `cargo nextest run -p fret-runtime --test window_handler_publication same_kind_handlers_keep_exact_publication_local_sites_when_install_order_changes --no-fail-fast` | Pass: 1/1 | Reversed input of two same-kind handlers preserves both exact callbacks without exposing site allocation order |
| `cargo nextest run -p fret-runtime reversed_equal_subscription_keys_on_distinct_placements_keep_exact_callbacks --no-fail-fast` | Pass: 1/1 | Reversed declarations and canonical installation deliberately diverge; equal keys on separate placements retain their exact callbacks instead of positional pairing |
| `cargo nextest run -p fret-ui --lib handler_sealing_ --no-fail-fast` | Pass: 2/2 | Reordered runtime bindings seal to the matching UI element; incomplete, duplicate, and wrong-kind associations fail closed |
| `CARGO_BUILD_JOBS=1 cargo nextest run -p fret-runtime --no-fail-fast --status-level fail` | Pass: 468/468 | Complete runtime registry, publication, source, teardown, and ownership suite after compacting the site coordinate |
| `CARGO_BUILD_JOBS=1 cargo nextest run -p fret-ui --no-fail-fast --status-level fail` | Pass: 1,295/1,295 | Complete UI mechanism/publication suite, including positive and negative exact advertisement sealing |
| `cargo clippy -j 1 -p fret-runtime -p fret-ui --all-targets -- -D warnings` | Pass | The preparation-only token leaves retained `WindowHandlerBinding` size unchanged and needs no lint allowance; serial build avoids host memory contention |
| `python3 tools/check_layering.py` and `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass: 103 package roles; surface policy green | The cross-crate integration token does not change crate ownership or the taught public surface |

The first exact implementation embedded the complete `RenderAttemptId` in every retained binding.
Clippy then failed 58 `Result` sites because `WindowPublicationError` reached 128 bytes through its
`StaleHandlerBinding` variant. The final design allocates one compact publication-local token from
the detached candidate, keeps it only in preparation associations, and strips it before retained
publication, while the pending handler retains and validates `RenderAttemptId` separately. This
removes the size regression without weakening exact association or suppressing the lint.

## U9 element-state lag retirement evidence (partial checkpoint 2026-07-19)

U9 and ADR 0342 remain open. This slice deletes one known cross-frame code carrier rather than
claiming that the remaining typed element-state maps are acceptable vNext ownership.

### Outcome

- `WindowElementState` has only current-candidate `next_state` and immediately previous
  `rendered_state` maps. Normal access or explicit view-cache membership moves a value into the
  current frame; absence for one complete frame drops it at the following frame boundary.
- The lag ring, lag lookup/removal branches, two lag diagnostics, bootstrap projection, evidence
  index keys, and memory-summary fields are deleted. Historical JSON remains readable because the
  V1 structures accept unknown fields and both retired fields were optional/defaulted for old
  readers.
- The node/debug-identity reclamation setting is renamed to `node_gc_lag_frames`; it no longer
  implies authority over arbitrary state. The one tooltip test that inflated state lag is corrected
  to rely on the real consecutive frames it already renders.
- The stale declarative-only migration plan is deleted because it taught three rejected target
  surfaces: the frozen aggregate kit, a direct legacy render entrypoint, and retained behavior
  objects. Prose references now point at ADRs 0334/0342 or are removed; both legacy ledgers retain
  the deleted path as a zero-allowance tombstone so monotonic history remains checkable.
- Two tests that endorsed the rejected lag behavior are replaced by target contracts for
  no-resurrection and deterministic destruction. Existing view-cache coverage proves explicit
  reuse still preserves state.
- The retained-zone gate now reports 7 analyzed fields, 5 field debts, 6 coverage debts, and 22
  removed identifiers. The mechanism baseline retains 997 tests and its 995-test minimum under the
  ADR 0342 transition to digest
  `72e35475393353d016ae3cdc3448be1f897f55c53e2c00d567c5cd0b3cc91d0b`.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui element_runtime_default_preserves_the_node_gc_grace_period element_state_does_not_resurrect_after_one_unrendered_frame unrendered_element_state_drops_at_the_next_frame_boundary view_cache_skips_child_render_when_clean_and_preserves_element_state --no-fail-fast` | Pass: 4/4 | No implicit resurrection, deterministic next-boundary drop, explicit cache reuse, and identical `Default`/`new` node-GC policy |
| `cargo nextest run -p fret-ui --all-features --lib --no-fail-fast --status-level fail` | Pass: 1,263/1,263 | Complete all-feature UI unit suite after separating node GC from state lifetime |
| `cargo nextest run -p fret-ui-shadcn --lib tooltip_provider_skips_delay_after_recent_close tabs_without_force_mount_allows_inactive_panel_nodes_to_be_swept tabs_force_mount_keeps_inactive_panel_nodes_alive --no-fail-fast` | Pass: 3/3 | Tooltip state survives its real consecutive frames; force-mounted and detached tab nodes still follow node-only GC policy |
| `cargo test -p fret-bootstrap --all-features --lib -- --test-threads=1` | Pass: 218/218 | New diagnostic snapshots omit the retired lag fields without breaking bootstrap serialization and predicates |
| `cargo test -p fret-diag --all-features --lib -- --test-threads=1` | Pass: 907/907 | Evidence indexing, memory summaries, bundle readers, and CLI contracts remain coherent after retiring the two metrics |
| `cargo clippy -p fret-ui -p fret-bootstrap -p fret-diag --all-targets --all-features -- -D warnings` and `cargo clippy -p fret-ui-shadcn --lib --all-features -- -D warnings` | Pass | Production/test targets and the affected recipe library introduce no warning allowance |
| `python3 tools/check_code_retention_zones.py` | Pass: 10 owners, 7 exact fields, 5 field debts, 6 coverage debts, and 22 removed identifiers absent from 6,841 production Rust files | Exact ledger and deleted-surface resurrection gate |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 11 violations | U9 remains honestly open for 5 field debts and 6 owner-coverage debts |
| `python3 tools/check_vnext_mechanism_baseline.py` and `python3 tools/check_vnext_mechanism_baseline.py --compare-ref HEAD` | Pass | The protected 997-test behavior inventory changes only through the recorded ADR 0342 digest transition |
| `python3 tools/check_layering.py`, `python3 tools/check_vnext_topology.py`, and `python3 tools/check_surface_policy.py --compare-ref HEAD` | Pass: 103 package roles; 104 classified packages; surface policy green | Crate ownership is unchanged, app-only CI profiles remain explicit, and deleting the stale guide shrinks rather than rewrites the legacy baseline |

Two residual risks remain explicit U9 debt rather than hidden compatibility work. Dropping the old
`rendered_state` map can still unwind through a user-defined panicking destructor after frame
preparation starts; the typed carrier is scheduled for deletion, so this checkpoint does not add a
second temporary retention mechanism around it. Historical JSON remains readable through Serde's
unknown-field and default-field behavior, but the two retired lag metrics are intentionally no
longer queryable through the current memory-summary CLI.

## U9 typed layout-query and retained-row product evidence (partial checkpoint 2026-07-20)

U9 and ADRs 0336/0342 remain partially aligned. This slice removes one complete kernel-state
family from the generic element-state carrier and establishes the typed replacement pattern without
claiming that the remaining `Any` state or subtree scans are acceptable.

### Outcome

- `LayoutQueryRegionMarker` and the separate revision/changed maps are deleted. The private
  `LayoutQueryRegionStore` retains only sealed `LayoutQueryRegionRecord` values behind private
  `LayoutQueryRegionId` keys; no public authoring noun is added.
- Rendered/candidate buffers retain a record only through consecutive authoring or explicit cache
  membership. A record absent for one complete frame is destroyed, and a later region with the same
  element key starts at revision one instead of reviving the old revision.
- `ViewCacheBuildBoundaryFrame` records exact code-free region IDs for every active nested cache
  root. The accepted `AnyElement` tree or authoritative mounted frame is the only source of
  membership; a region constructed and filtered out before mount is absent from the product. Cache
  hits replay IDs directly, filter missing records, propagate inner hits into all active ancestor
  builds, preserve independently reusable nested products when an outer cache skips authoring, and
  do not recover regions through `TypeId`, downcast, or marker-state lookup. The first replay moves
  the recorded ID vector from rendered to candidate state; later inheritance for the same root in
  that frame is a no-op rather than a second clone or propagation. The current mounted-subtree walk
  is still an explicit U9 scan debt.
- View-cache typed-state membership now carries element-identity versus owner-scoped-slot
  provenance plus authoring parent edges. Exact raw state survives only when its element is in the
  accepted tree; synthetic slot state follows only an accepted owner. Cache-hit replay preserves
  those access kinds when it enters a retained-row scope. The `TypeId` keys and rendered/candidate
  `Any` state remain two of the six exact field debts.
- Retained virtual-list reconciliation now replaces both element and layout-query membership from
  the authoritative post-reconcile `WindowFrame` subtree. Newly attached or keep-alive rows are
  registered in the current typed lifecycle, removed rows leave the cache product, and diagnostics
  omit them after one complete absent frame. This corrective subtree walk is not the final
  scan-free architecture: ADR 0343 still requires deleting post-prepaint mini reconciliation in
  favor of placement-owned code-free window products.
- Production diagnostics read the typed store. Size changes above the existing tolerance advance
  revision once per frame; origin-only movement and small jitter retain the previous behavior.
- Explicit action-route fallback roots now use a private sealed rendered/candidate ID store instead
  of a boolean on `ViewCacheBuildBoundaryFrame`. Reused parent caches touch every accepted mounted
  descendant, so a non-cache container remains a fallback root through three consecutive hits while
  the authoring closure runs once. Cache-key replay remains restricted to actual cache boundaries.
- Retained rows now publish through `RetainedSubtreeBoundaryStore`, whose stack is independent from
  `ViewCacheBuildBoundaryStore`. Candidate identity-parent edges and exact-element/owner-slot state
  accesses are filtered through the final accepted element closure. Accepted elements seed the
  closure even when a public raw root has no authored parent edge; a non-empty accepted set also
  seeds its retention boundary. Replay validates reusable elements before touching state or
  identity, so constructed-and-discarded branches cannot remain live while accepted scope-only slots
  still survive, and a replay with no valid element touches no boundary or slot state. Normal authoring
  observations stay on the active nearest `ViewCache`; post-layout observations stay on the mounted
  list host instead of mutating an already-finalized cache fingerprint. The synthetic retention
  boundary owns none. Detached-period dependency freshness remains an ADR 0343/U9 gap.
- The retention ledger now proves twelve exact fields and twenty-five absent deleted identifiers
  while keeping six exact field debts and six coverage debts visible. U9 is not complete until all
  twelve remaining debts and the broader scan fallbacks are removed.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo check -p fret-ui --all-features --tests` | Pass | Typed stores, accepted-only provenance, authoring owner capture, cache replay, mount inheritance, diagnostics, and tests compile together |
| `cargo nextest run -p fret-ui --all-features --lib -E 'test(/layout_query/) or test(/nested_view_cache_replays_exact_layout_query_region_membership/) or test(/layout_query_region_lifecycle_is_typed/) or test(/retained_virtual_list_host_updates_window_without_rerendering_view_cache_root/)' --no-fail-fast` | Pass: 7/7 | Typed lifetime/no-resurrection, outer rebuild with inner reuse, discarded-region exclusion, one-build production cache reuse, retained-list membership replacement and diagnostics cleanup, frame-lag invalidation, and jitter/origin behavior |
| `cargo nextest run -p fret-ui --all-features non_view_cache_action_route_fallback_root_survives_parent_cache_hits --no-fail-fast` | Pass: 1/1 | An accepted ordinary container keeps explicit fallback membership through three parent-cache hits while its authoring closure runs once |
| `cargo nextest run -p fret-ui --all-features --lib -E 'test(retained_virtual_list_host_updates_window_without_rerendering_view_cache_root) or test(view_cache_product_rejects_discarded_state_and_preserves_provenance_on_retained_replay) or test(retained_subtree_product_rejects_state_from_discarded_authoring_branches) or test(retained_subtree_product_releases_state_when_no_element_replays) or test(retained_virtual_list_keep_alive_reuses_detached_items_when_scrolling_back)' --no-fail-fast` | Pass: 5/5 | Accepted raw roots and owner-scoped slots survive direct and nested ViewCache-to-retained replay; discarded raw state never enters either product and drops after two explicit no-access release frames; empty replay touches no state |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 60/60 | Parser, sealed-type, exact-field, owner-digest, removed-symbol, and CLI policy regressions |
| `python3 tools/check_code_retention_zones.py` | Pass: 12 owners, 12 exact fields, 6 field debts, 6 coverage debts, and 25 removed identifiers absent from 6,841 production Rust files | Typed stores, retained-row provenance, and cache membership are exact retained zones; all twelve remaining debts stay explicit |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 12 violations | Six typed field debts and six incomplete-owner coverage debts still block U9 closeout |
| `python3 tools/check_vnext_mechanism_baseline.py` and `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 563d6ece00e03fe69201e544cfe82af763a82299` | Pass: 1,000 protected tests, 995 minimum, digest `ae0430c77cb6edeabaef5a5159b9924bc393f132c0b4963772f96054dbe18594` | Three production cache regressions remain additive; the retained-list oracle gains exact element/slot provenance, no-access release, and product-exclusion assertions without removing a prior test name or assertion |
| `python3 tools/check_vnext_mechanism_baseline.py --verify-compiled-inventory` | Pass | Every host-applicable tracked test is present in the compiled nextest inventory |
| `cargo nextest run -p fret-ui --all-features --lib --no-fail-fast --status-level fail` | Pass: 1,271/1,271 | Complete all-feature UI unit suite after the typed-region, action-route, ViewCache provenance, retained-row, and empty-replay regressions were added |
| `cargo nextest run -p fret-ui --all-features --no-fail-fast --status-level fail` | Pass: 1,312/1,312 across 12 binaries | Complete UI package mechanism, integration, publication, and feature regression suite |
| `cargo clippy -p fret-ui --all-targets --all-features -- -D warnings` | Pass | Production, unit, integration, example, and feature targets add no warning allowance |
| `python3 tools/check_layering.py`, `python3 tools/check_vnext_topology.py`, and `python3 tools/check_surface_policy.py --compare-ref 563d6ece00e03fe69201e544cfe82af763a82299` | Pass: 103 package roles; 104 classified packages; surface policy green | The private typed registry changes no crate or taught public boundary |
| `cargo fmt --all -- --check` | Pass | Workspace Rust formatting is stable |

No additional historical document is deleted in this slice. ADRs 0336/0342, the vNext plan, and
the active workstream are still live evidence owners; closed or superseded workstreams remain
traceability records until their valid contracts have focused replacement gates.

## U8 owned-work authoring design audit (2026-07-20)

A candidate that exposed a retained handle plus a raw Task/Subscription setup ticket through
`UpdateCx` was rejected before commit. It registered an owner but left execution/source setup to the
caller, had no bounded typed delivery back into that Entity, and was covered only by a compile-only
fixture that dropped both tickets. That fixture and the incomplete API were deleted.

The replacement sendable Task slice now binds one dispatcher/spawner pair at the composition root,
reserves execution and completion capacity before registration, registers the future and typed
completion carrier as one owner transaction, submits through the reservation, and drains an
app-wide bounded origin-tagged completion queue back through `UpdateCx`. The queue has 4,096
admission permits, dispatches at most 1,024 notifications per fixed point, fairly interleaves Busy
deferrals with new arrivals, and has no overflow bit or registry scan. `CompletionPending` remains
unfinished until callback delivery or stale-owner discard. The later local `!Send` Task, native/web
runner fixed-point integration, and imperative Subscription slice must add their own target/source
gates; the Subscription path still needs a safe source descriptor, reservation, initially fenced
receiver, bounded code-free event inbox, current-owner/origin validation, typed decode, Entity
update delivery, and unregister acknowledgement. Internal tickets and permits are not ordinary
authoring vocabulary.

U8 remains open for the local/runner Task pieces, imperative Subscription, the R29 scorecard schema,
and the U8-ready stateful-child comparison. Complete source families, code-free Window products,
and final consumer/facade/current-doc deletion stay assigned to U9/U13/U19/U15/U16/U21/U22/U23.

### U8 sendable Entity Task checkpoint (2026-07-21)

The portable Task contract is now evidenced by:

- `crates/fret-runtime/src/application.rs`, `src/application/entity_task.rs`, and
  `src/execution.rs`: construction-bound execution ports, no late-install/getter surface,
  reservation-first admission, focused Entity-task orchestration, and internal composition-root
  wiring;
- `crates/fret-runtime/src/task.rs` and `src/task/entity_completion.rs`: typed owner record,
  `CompletionPending`, admission-reserved completion permits, fixed batch/fairness policy, Busy
  deferral, stale/abandoned discard, terminal cancellation/quarantine permit release, and
  accounting-failure restart;
- `crates/fret-runtime/src/entity.rs`: exact Ready/Busy/Gone admission without consuming the
  Entity value;
- `crates/fret-runtime/tests/entity_task_authoring.rs` and the application unit tests: immediate
  and retained executors, non-Clone output, output-drop thread, cancellation, owner close,
  cancellation/owner-close acknowledgement of pending output, shutdown discard of undelivered
  `CompletionPending` output, exact 4,096/4,097 admission and permit reuse, chained completion,
  burst delivery, exact-Entity Busy retry coalescing, same-batch fairness, full-batch arrival wakeup,
  Extension-close reopening, callback panic, and rejected admission;
- `crates/fret-ui/src/window_subscription.rs` and the native/web adapters: activation transports the
  exact Application dispatcher into driver construction and any adapter-scheduled ingress wakeup;
  source hubs no longer retain a separately configurable dispatcher;
- `tools/fixtures/vnext-authoring/` and `tools/test_vnext_authoring.py`: positive authoring plus
  compile-fail proof that ordinary code cannot late-install execution ports.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-runtime --test entity_task_authoring --no-fail-fast` | Pass: 14/14 | Typed completion, public pending-state semantics, cancellation, owner close, shutdown discard, exact capacity/reuse, burst bound, rejection, panic, chaining, and output destruction |
| `cargo nextest run -p fret-runtime --lib -E 'test(/entity_completion/)' --no-fail-fast` | Pass: 7/7 | Lazy mailbox allocation, admission capacity, retained-terminal permit release, 4,096 reserved notifications, strict batch drain, exact-Entity deferred retry, final-probe wake classification, deferred/new fairness, and disconnected-receiver terminal state |
| `cargo nextest run -p fret-runtime --lib -E 'test(/entity_task_completion_tests/)' --no-fail-fast` | Pass: 4/4 | Busy output/carrier retention, same-batch progress, a newly arrived completion after a full Busy batch, and Extension-close reopen wakeup |
| `cargo nextest run -p fret-host-winit --test focus_source --no-fail-fast` | Pass: 2/2 | Native source activation consumes the Application dispatcher while preserving delivery and registration fencing |
| `cargo check -p fret-host-web --target wasm32-unknown-unknown --all-targets` | Pass | Browser source activation consumes the Application dispatcher across the compiled wasm path |
| `python3 tools/test_vnext_authoring.py` | Pass: 8/8 | Production authoring plus no-late-execution-install compile failure |
| `python3 tools/test_check_vnext_async_lifecycle.py` | Pass: 105/105 | Parser and policy mutation coverage for opaque drivers, managed spawners, exact file/declaration/full-signature-bound composition and driver-owner allowlists, runtime-owner execution-capability impl rejection including aliases in every block scope, projections, nonnominal targets, const blocks, and literal or parameterized local macros, exact file/unconditional-top-level-definition-fingerprint/no-shadow-import/unqualified-top-level-invocation-multiset binding for internal macro exceptions, crate-root-anchored all-item-block inline/out-of-line production-vs-test reachability with distinct source-file/default-module path anchors, direct and conditional inline-module rebasing, predicate-safe nested `cfg_attr` parsing, raw-string parsing, escaped/unresolved-path fail-closed behavior, and no path-name or type-graph false positives, trait/free-function/value execution-port and managed-driver leaks, transitive alias/import/wrapper and associated-type leaks, permit/drain authority, retention-boundary name collisions, extern functions, reservations, rejection ownership, and method/UFCS/method-item caller budgets |
| `python3 tools/check_vnext_async_lifecycle.py` | Pass | Runtime owner roots, managed driver surfaces, name-independent execution-port surface rejection through the runtime named-type graph, detach policy, and exact method/UFCS direct-dispatcher budgets |
| `cargo check -p fret-runtime --all-targets` and `cargo check -p fret-ui --tests` | Pass | Runtime/UI production and test targets agree on construction-time execution ownership |
| `cargo nextest run -p fret-runtime -p fret-ui -p fret-host-winit --all-features --no-fail-fast` | Pass: 1,814/1,814 | Full shared Task/Subscription, Extension, Window publication, shutdown, retained UI, and native-source regression surface |
| `cargo clippy -p fret-runtime -p fret-ui -p fret-host-winit --all-targets --all-features -- -D warnings` | Pass | Native runtime, UI, host, tests, and feature combinations are warning-free |
| `cargo clippy -p fret-host-web --target wasm32-unknown-unknown --all-targets --all-features -- -D warnings` | Pass | Browser host and its runtime/UI dependency path are warning-free on wasm |
| `python3 tools/check_layering.py` and `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass: 104 package roles; surface policy pass | Execution integration stays within the existing package roles and no responsibility drift is introduced |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Reviewed | New production owners remain below 800 lines (`application/entity_task.rs`: 219; `task/entity_completion.rs`: 649) and do not enter the workspace top 30 |

This checkpoint does not claim runner integration, local `!Send` Task authoring, imperative
Subscription authoring, or final U8/R29 closure.

## U8 production RenderOnce evidence (partial checkpoint 2026-07-20)

U8 remains open for remaining owned-work lanes, runner integration, and R29. This slice closes the
nominal-only component gap in the final package topology rather than adding another implementation
to the legacy aggregate.

### Outcome and ownership

- `fret-ui-primitives` now exists as the disposition-classified final owner for
  design-system-neutral UI composition. It depends on `fret-core` and `fret-ui`, not
  `fret-ui-kit`, a recipe crate, a target host, or a renderer.
- `AspectRatio<T>` and `VisuallyHidden<T>` retain typed `IntoElement` children and implement only
  `RenderOnce`. They lower into code-free `ContainerProps`/`SemanticsProps`/`OpacityProps` and typed
  `ElementNode` values; neither component stores `AnyElement`, an author callback, an ID, or a raw
  `ElementContext`.
- The integration test publishes both values directly as `Fragment` children through
  `WindowUiRuntime`. The authoring call site has no derive, conversion macro, host generic,
  caller-supplied identity, or context argument.
- The `diagnostics` feature projects the current publication into owned code-free node records with
  O(1) lookup by node. The primitive integration test inspects the real published hierarchy through
  that namespaced projection; it does not add a root-level authoring noun or expose retained state.
- The old `fret-ui-kit` versions remain frozen migration inputs. They are not re-exported or
  forwarded by the new owner; U14/U16 migrate consumers and U23 deletes the aggregate.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui-primitives --test render_once_publication` before the trait implementations | Expected red included E0277: both component values lacked `IntoElement` through `RenderOnce` | The publication test detected the nominal-only production gap |
| `cargo nextest run -p fret-ui-primitives --test render_once_publication` | Pass: 1/1 | Both production components lower as direct typed children in one real Window publication |
| `cargo nextest run -p fret-ui-primitives --no-fail-fast` | Pass: 4/4 | Ratio normalization, exact layout props, zero-paint visual hiding, and production publication are locked together |
| `cargo check -p fret-ui-primitives --all-targets` | Pass | Production and integration targets compile together |
| `cargo clippy -p fret-ui-primitives --all-targets -- -D warnings` | Pass | The new final-owner surface needs no warning allowance |
| `python3 tools/check_layering.py` | Pass: 104 package roles | The primitives owner has only allowed portable/UI dependencies |
| `python3 tools/check_vnext_topology.py` | Pass: 105 classified packages | Target presence and current package disposition agree on the new final owner |

The remaining independently closable U8 work is local Task authoring, native/web runner polling,
imperative Subscription authoring, plus the executable R29 scorecard schema and its U8-ready
stateful-child Fret/GPUI comparison. Broader primitive/recipe
migration remains owned by U14/U16 rather than being hidden inside this checkpoint.

## U8 owned Task and Entity Subscription evidence (partial checkpoint 2026-07-22)

This dated checkpoint supersedes the earlier current-status statements about Local Task and
imperative Subscription being absent; it does not rewrite those historical checkpoints or mark U8
complete.

### Outcome and ownership

- `UpdateCx::task_local` uses the same owner record, completion admission, typed result carrier,
  fixed-point queue, Busy deferral, cancellation, and terminal acknowledgement as the Send lane,
  while its future, output, and callback remain on the Application thread.
- `UpdateCx::subscribe` installs one Entity-owned typed source through a shared sealed Source
  descriptor, activation, receiver, and receipt protocol. Entity and Window sources share exact
  Send/Local driver reservation, submit-before-exposure fencing, and unregister acknowledgement;
  ordinary authors cannot obtain raw tickets, ingress, permits, dispatcher handles, source IDs, or
  Application registration/invocation authority.
- Entity delivery reserves one of 4,096 source slots before publishing ownership. Each source is
  bounded to 1,024 messages; the aggregate queue is bounded to 4,096 messages and 8 MiB, individual
  payloads are limited to 1 MiB, and each runtime boundary handles at most 1,024 ready entries.
  Exact Entity/owner/origin/Subscription/route validation precedes typed decoding and callback
  entry. Busy sources defer without scanning the registry, and fair ready rotation prevents one hot
  source from starving a cold sibling.
- Generic Subscription lifecycle tests now live beside the crate-private ticket/ingress mechanism.
  The former public-looking integration test file was deleted; the lifecycle contract and all
  panic/quiescence assertions remain covered by the internal module.
- The async-lifecycle policy now rejects raw Subscription capability types and raw Application
  registration/invocation outside their exact internal owners, including direct declarations,
  ordinary and renamed public imports, private aliases, and transitive wrapper attempts. Production
  authoring fixtures prove both positive owned-work lanes and independently reject downstream
  access to `SubscriptionIngress` and `SubscriptionTicket`. The retired web visibility adapter's
  direct-dispatcher wake budget is zero, so that bypass cannot silently return.
- Window publication reaping accepts an exact removed managed Subscription in either `Active` or
  `Cancelling` source state. This closes the owner-driven placement teardown gap: final Entity
  release closes and removes its source before a new Window head exists, while an exact sibling
  source remains open, delivers its callback, and retains its census entry. An impossible stale
  reverse-index mismatch now closes ingress and requests restart instead of restoring an orphan
  mapping. A clean Entity source activation failure reaps only its exact Subscription; it cannot
  synchronously drop unrelated quiescent Task or Subscription carriers.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-runtime --test entity_task_authoring --test entity_subscription_authoring --no-fail-fast` | Pass: 28/28 | Send/Local Task, Send/Local Source, bounded/fair delivery, owner close, cancellation, activation/decode/callback failure, exact activation-failure reap, stale fencing, and main-thread destruction |
| `cargo nextest run -p fret-runtime --lib -E 'test(/subscription::lifecycle_tests/)' --no-fail-fast` | Pass: 18/18 | Internal ticket/ingress lifecycle, unregister acknowledgement, Extension close, deadlines, and panic isolation remain covered after the obsolete integration-test surface was removed |
| `cargo nextest run -p fret-runtime 'window_publication::tests' --no-fail-fast` | Pass: 35/35 | Publication membership, source reservation/activation/retirement, exact owner-driven active-source reap, sibling preservation, Window close, and panic cleanup |
| `cargo nextest run -p fret-runtime --no-fail-fast` | Pass: 514/514 | Complete runtime mechanism and integration suite |
| `cargo nextest run -p fret-ui -p fret-host-winit --no-fail-fast --status-level fail` | Pass: 1,313/1,313 | UI publication, retained mechanism, source adapter, and native-host regression surface |
| `python3 tools/test_vnext_authoring.py` | Pass: 8/8 | Positive View/Task/Subscription authoring plus independent raw ingress/ticket, capability, and execution-port compile failures |
| `python3 tools/test_check_vnext_async_lifecycle.py` | Pass: 113/113 | Parser and mutation coverage includes direct, imported, aliased, and transitive raw Subscription rejection plus zero-growth web wake policy |
| `python3 tools/check_vnext_async_lifecycle.py` | Pass | Production Task/Subscription ownership, execution-port, driver, permit, detach, and raw-capability boundaries |
| `cargo nextest run -p fret-executor --features tokio --no-fail-fast` | Pass: 29/29 | Managed Send/Local reservation, quiescence, rejection, and driver cleanup |
| `cargo check -p fret-host-web -p fret-executor --target wasm32-unknown-unknown --all-targets --features fret-executor/wasm` | Pass | Browser Local source and wasm executor compile together, including target-gated tests |
| `cargo clippy -p fret-runtime -p fret-ui -p fret-host-winit -p fret-executor --features fret-executor/tokio --all-targets -- -D warnings` | Pass | Affected native production and test targets are warning-free |
| `cargo clippy -p fret-host-web -p fret-executor --target wasm32-unknown-unknown --all-targets --features fret-executor/wasm -- -D warnings` | Pass | Browser source and wasm execution path are warning-free |
| `python3 tools/check_layering.py` and `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass: 104 package roles; surface policy pass | Shared Source ownership stays within the accepted package roles and does not widen the taught public surface |
| `cargo fmt --all -- --check`, `git diff --check`, `jq empty docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json`, `python3 tools/check_workstream_catalog.py`, and `python3 tools/check_adr_supersession.py` | Pass | Formatting, patch hygiene, machine-readable workstream state, catalog indexes, and ADR replacement edges are coherent |

### Review closeout

The independent simplification and full correctness/testing/adversarial review found and closed a
Window-source orphan reverse index, duplicate activation capability retention, a transitive raw
Subscription surface-checker bypass, a stale web direct-wake allowance, unrelated global async
reaping during clean activation failure, and ambiguous Entity-versus-Window callback diagnostics.
The post-fix review reports no remaining P0, P1, or P2 finding. Direct Entity-source Busy recovery
and admission-exhaustion integration probes remain useful additions to the unfinished U8 authoring
corpus; the existing queue, capacity, and owner-lifecycle suites cover their underlying mechanisms.

U8 remains open. Native and web runners do not yet drive the bounded async fixed point, and the
complete source/event families, browser execution, code-free retained products, facade/consumer
migration, and old-surface deletion remain under U9/U13/U15/U16/U19/U21/U22/U23 rather than being
hidden in this checkpoint. The former pre-freeze gaps are now closed by the checkpoint below; its
scorecard is intentionally only the U8 corpus, not a claim of full first-hour or target-host parity.

### U8 interface freeze and author-scorecard evidence (partial checkpoint 2026-07-22)

- `Task` is a non-generic lifecycle handle. Completion output remains in the runtime callback path,
  so an Entity can retain heterogeneous work in one `Vec<Task>` without an ordinary join API.
- `SourceCodec` owns type-level kind, schema, and decode. Its `(kind, schema)` pair names one
  globally canonical decoder for every reconcilable source, while the framework constructs the
  authoritative descriptor from that identity plus instance lane/configuration.
  `fret::sources::byte_channel` supplies a portable, bounded, thread-safe ordinary-author Entity
  Source; authors do not implement `unsafe Source` to receive external bytes.
- Source failure state records activation, decode, driver, unregister, or accounting failure with
  bounded adapter-supplied text. A concrete terminal unregister failure replaces an earlier decode
  failure, while a generic dropped-driver fallback only fills an empty record. Diagnostics retain
  target and descriptor summaries without raw canonical configuration or payload bytes, remain
  queryable while live, and enter a bounded recent runtime ring when a source retires.
- `Application::poll_async_work` exposes `AsyncWorkPoll`: at most 1,024 combined Task/source
  callbacks and eight fixed-point iterations per boundary, bounded progress for both lanes, and one
  host-owned coalesced follow-up only when it returns `Yielded`. It does not emit a hidden tail wake.
- UI-managed shutdown stably preflights every selected Window before any enters Closing. Once commit
  begins, all selected scopes are fenced before structural cleanup; Resource or UI-product drop
  panics request the sticky `UiWindowShutdownPanicked` reason while remaining approved cleanup
  continues and the original restart reason stays authoritative.
- `tools/check_vnext_author_scorecard.py` parses paired Rust sources with a standalone `syn` tool,
  verifies the Fret corpus has exactly one direct `fret` dependency with default features disabled,
  and validates the GPUI checkout at `97110fd5a119eb5fad49524dc04d7c042193e8ab` plus source hashes.
  Its U8 case set, metric set, role classifications, expected values, limits, normal-import policy,
  and no-allowance rule are frozen in the checker, so editing only the TOML cannot delete or soften
  the corpus. The CI and pre-release path first materialize that pinned checkout through
  `tools/fetch_repo_refs.py --zed-only`. The raw GPUI evidence manifest is itself hash-pinned, and
  the frozen U8 scorer has no ceremony-allowance branch: every positive compared metric delta
  fails directly. The cases reject wrappers, derives, conversions, advanced imports, aliases,
  unsafe impls, and unsafe blocks on the Fret side.

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-runtime --test entity_task_authoring --test entity_subscription_authoring --test view_publication --test stale_completion --test task_lifecycle --no-fail-fast` | Pass: 101/101 | Non-generic Task, safe byte source, canonical Source codec identity, latest failure diagnostics, bounded/fair async boundary, source lifecycle, and composed tear-out |
| `cargo nextest run -p fret-ui --test render_once_into_element --test view_subscription_publication --test view_task_publication --test view_tearout --no-fail-fast --status-level fail` | Pass: 8/8 | Publication lowering, Window source/task behavior, and tear-out stay compatible with the frozen authoring path |
| `cargo nextest run -p fret-host-winit --test focus_source --no-fail-fast --status-level fail` | Pass: 2/2 | Native focus wake reaches the exact Window tracer without requiring another async boundary |
| `python3 tools/test_vnext_author_scorecard.py` | Pass: 10/10 | Scorecard baseline, frozen corpus/policy, explicit zero-allowance rejection, raw-manifest integrity, direct delta rejection, unsafe-block, parser-mutation, and pinned-reference-drift gates |
| `python3 tools/check_vnext_author_scorecard.py --json` | Pass | Fret-only corpus compiles and reports no unexplained per-metric delta against pinned GPUI evidence |
| `python3 tools/test_vnext_ci_wiring.py` | Pass: 15/15 | Scorecard test and enforcement are wired into consistency CI and pre-release checks |
| `python3 tools/test_check_vnext_async_lifecycle.py` and `python3 tools/check_vnext_async_lifecycle.py` | Pass: 124/124 and pass | The protected managed-driver macro remains checksum-bound; both native/web event-loop-turn edges, the exact yielded wake, both durable target fallbacks, and the sole runner poll owner are frozen by mutation tests |
| `python3 tools/test_check_execution_surface.py` and `python3 tools/check_execution_surface.py` | Pass: 3/3 and pass | Production ecosystem/app code cannot bypass owned execution with raw thread, sleep, or channel mechanisms; framework test harnesses are not misclassified as authoring code |
| `python3 tools/test_legacy_surface_policy.py` and `python3 tools/check_surface_policy.py --compare-ref 2d35b5e84ca5b4a000ac45d8379b7f615797f42a` | Pass: 82/82 and pass | A PR base preceding v3 activation replays only the first committed binding after proving both its ledger and source tree retain the complete checkpoint baseline; unreadable, malformed, or pre-shrunk bindings remain rejected |

One target-host trust risk remains explicit: the native yielded-work path now survives a best-effort
proxy wake because `repoll_pending` keeps `ControlFlow::Poll` active, but an independent
process-lifetime `Dispatcher::wake` can still unwind while its host is idle. Source submission then
records an accounting failure without guaranteeing another boundary that observes it. U13/U19 must
either make producer wakes no-unwind by contract and implementation or publish a supervisor-visible
failure signal that does not depend on the failed wake.

### U8 native/web runner async-boundary evidence (partial checkpoint 2026-07-22)

- `crates/fret-launch/src/runner/common/async_work.rs` owns the only direct runtime poll and
  `needs_repoll` decision in the current runner tree. `AsyncWorkTurn` admits one bounded poll until
  the next event-loop turn opened by `ApplicationHandler::new_events`.
- Native and web effect drains call the shared coordinator after dispatcher work and map `Yielded`
  to one `EventLoopProxy::wake_up`; the wake is a notification, not the budget boundary. A repeated
  effect drain in the same event-loop turn observes no second runtime budget. Native also retains
  `repoll_pending` and selects `ControlFlow::Poll` until a later turn consumes it, so a best-effort
  Windows proxy wake cannot strand the yielded runtime work. Web retains the same pending state,
  queues a redraw from `about_to_wait`, and selects `ControlFlow::Poll`; this is required because
  Winit Web may consume the local proxy wake inside the current event batch without opening a new
  `new_events` boundary.
- The real-runtime regression creates 1,025 immediately completed Entity Tasks. The first turn
  delivers exactly the 1,024-callback budget and schedules one follow-up, a same-turn second poll is
  rejected, and the next turn delivers the final callback without another wake.
- The async lifecycle source gate binds the common poll/repoll owner to the exact native/web runner
  field, requires both unconditional `new_events` begin edges, both consume edges, each yielded wake,
  and both pending-repoll control-flow joins including the Web redraw. Missing, duplicated,
  conditionally compiled, wrong-receiver, deferred-closure, reversed-guard, dead-helper, UFCS, and
  function-item alias mutations fail `runner-async-repoll`.

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-launch` | Pass: 112/112 | Shared coordinator regression plus the complete native runner unit surface |
| `cargo check -p fret-launch --all-targets` | Pass | Native production and test targets compile with the bounded async coordinator |
| `cargo check -p fret-launch --target wasm32-unknown-unknown` | Pass | The web production runner compiles with the same event-loop-turn coordinator |
| `cargo clippy -p fret-launch --all-targets -- -D warnings` | Pass | Changed native production and test targets are warning-free |
| `python3 tools/test_check_vnext_async_lifecycle.py` and `python3 tools/check_vnext_async_lifecycle.py` | Pass: 124/124 and pass | Event-loop begin, exact receiver, unconditional consume/wake, native/Web fallback, deferred closure, reversed guard, UFCS, and function-item mutations fail closed |

The wasm `--all-targets -D warnings` lane still encounters pre-existing warnings in legacy web
platform and runner files outside this slice; wasm compilation succeeds. This checkpoint closes the
current production `fret-launch` poll-consumption gap, not the U13/U19 final-host composition, browser
execution, registration-fencing, or join-test work. U8 also remains open for complete source/event
families and expansion of the scorecard to final author journeys.

## U9 Window Subscription ready-index evidence (partial checkpoint 2026-07-22)

U9 remains open. This slice closes only the Window Subscription full-source drain scan from scenario
6; it does not claim the remaining retention debts, cache/subtree membership indexes, interaction
snapshot, frame-carrier census, or complete Window-frame product.

### Outcome and ownership

- `WindowSourceInbox` records its exact `(Window scope, source ID)` and inserts that source into one
  runtime-owned ready index only when its bounded queue changes from empty to non-empty. The index is
  per Window and uses a set, so repeated payloads and concurrent producers cannot duplicate a ready
  source.
- Each prepared publication stores an exact `WindowSubscriptionSourceId -> prepared rank` map.
  Drain takes only the ready set for the requested Window, filters stale identities through the
  current head, and sorts that subset by the already prepared placement/key rank. No current-source
  vector is cloned or scanned.
- Source replacement, retirement, activation failure, Window close, and Application shutdown close
  the inbox and remove its ready identity. If drain fails before processing its complete batch, the
  unprocessed ready tail is restored rather than losing its edge notification.
- Wake failure records accounting failure and re-enrolls the exact source while its inbox remains
  open. A barrier-controlled regression consumes the original ready ID and payload before the wake
  panics, then proves the next drain observes the failure, retires the source, and requests restart.
- Delivery orchestration lives in `subscription_binding/delivery.rs`; the registry remains focused
  on source identity, activation, retirement, diagnostics, and ready-index ownership.
- Test-only visit accounting measures registry source-record inspection, not output callbacks. The
  original implementation produced structural red evidence: idle drain visited 3 records instead of
  0, and one ready source with two payloads visited all 3 records instead of 1.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-runtime -E 'test(ready_index)'` | Pass: 7/7 | Zero-record idle drain, one-record sparse drain, concurrent deduplication, stable order, cross-Window isolation, exact error-tail restoration, and late wake-panic recovery |
| `cargo nextest run -p fret-runtime -E 'test(/^window_publication::tests::subscriptions::/)'` | Pass: 32/32 | Complete Window source activation, reuse, replacement, failure, retirement, shutdown, and delivery surface |
| `cargo nextest run -p fret-runtime -E 'test(window_publication)'` | Pass: 44/44 | Subscription changes preserve the full publication and Window lifecycle contract |
| `cargo nextest run -p fret-runtime -E 'test(/changed_window_subscription_is_stale_at_head_swap_before_unregister/)'` | Pass: 1/1 | A queued retiring source is removed from the ready index before the replacement head drains |
| `cargo nextest run -p fret-runtime --no-fail-fast --status-level fail` | Pass: 529/529 | Complete runtime regression surface after ready-index reliability and module-boundary review fixes |
| `cargo clippy -p fret-runtime --all-targets -- -D warnings` | Pass | Runtime production and test targets remain warning-free |
| `python3 tools/check_code_retention_zones.py` | Pass: 15 exact fields, 7 field debts, 14 owners, 7 coverage debts, 26 removed identifiers absent from 6,865 production Rust files | The later gesture-ledger tracer makes the real Node debt measurable without hiding the ready-index scan removal |

## U9 Window pointer-gesture ledger evidence (partial checkpoint 2026-07-22)

U9 remains open. This checkpoint proves a Window-scoped gesture ledger and removes one public
generic state carrier; it does not delete retained `Widget`, the rendered/candidate `Any` maps,
legacy closure hooks, or the remaining scan fallbacks.

### Outcome and ownership

- `UiTree::pointer_gestures` owns a private, Window-scoped `PointerGestureLedger`. It stores active
  snapshots by exact `(PointerId, MouseButton)` and participating `NodeId`; each entry contains four
  code-free hit classifications, so neither user data nor callbacks can enter the type.
- Down records classification even when no down hook exists. Matching Up takes one owner, real Up
  clears the exact pointer/button key, and real Cancel clears every button for only that pointer.
  Interleaved pointer/button entries resolve independently.
- Top-level terminal cleanup runs even when capture stops propagation or a hook panics. A terminal
  panic also clears capture for that pointer before unwind resumes; normal PointerUp retains its
  explicit component-owned capture lifetime. Synthetic capture-switch Cancel is intentionally not
  terminal because the physical gesture continues.
- Compatible PointerRegion nodes preserve outstanding entries across repeated `ViewCache` hits.
  Rebinding to another Window clears the ledger, while child detachment, root replacement, visible
  or hit-testable layer deactivation, and a newly active blocking overlay prune owners outside the
  active input forest. The widget extraction guard restores the widget before a hook panic resumes.
- The former public `PointerRegionState` and every production reference are deleted. PointerRegion
  dispatch reaches the sealed ledger through a crate-private `EventCx` capability.
- Material indication keeps visual pointer origin in recipe-owned `IndicationRuntime` and installs
  one explicit PointerRegion observer. The explicit SearchBar path remains explicit and never falls
  back to hidden kernel state.
- Shadcn's ContextMenu evaluates immediate opening before it writes an anchor or arms touch long
  press. An accepted immediate right-click publishes the exact Window coordinate before the shared
  open policy; a rejected open restores or removes that anchor and arms neither timer nor capture.
  Both production and regression-harness paths use the same helper.
- The cache-hit regression was written first and failed after the second consecutive cache-hit
  boundary: pointer-down pressable classification observed `Some(false)` instead of `Some(true)`.
  It passes only after the Window ledger became the gesture owner.
- The pointer/button hardening was also proof-first: the compile failed with missing exact-key and
  owner operations before the ledger existed. The ContextMenu regression likewise failed until the
  downstream anchor write moved ahead of the shared open transition.
- Registering `Node` in the retention ledger increases visible debt from twelve to fourteen:
  `Node::widget` and incomplete Node coverage were already present in production. Making those
  findings exact is evidence against hiding retained behavior, not an implementation regression.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --lib -E 'test(pointer_down_snapshot_survives_consecutive_view_cache_hits) \| test(pointer_down_snapshot_resets_across_retained_kind_transition) \| test(terminal_pointer_events_clear_snapshots_skipped_by_capture_stop) \| test(terminal_pointer_events_clear_snapshots_before_handler_panic) \| test(terminal_cleanup_is_exact_by_button_and_pointer) \| test(terminal_dispatch_is_exact_across_pointer_ids_and_buttons) \| test(rebinding_a_tree_to_a_new_window_clears_pointer_gesture_owners) \| test(detached_or_inactive_input_owners_cannot_reuse_pointer_gestures) \| test(removing_an_owner_preserves_other_owners_of_the_same_gesture) \| test(removing_a_node_prunes_its_pointer_gesture_owner) \| test(element_rebind_prunes_its_pointer_gesture_owner) \| test(widget_restores_before_panic_resumes) \| test(pointer_up_payload_exposes_pressable_hit_target_from_pointer_down)' --no-fail-fast` | Pass: 13/13 | Exact terminal cleanup, capture-stop and panic cleanup, exact multi-stream ownership, cache/kind/rebind and active-topology pruning, node removal, and panic restoration are locked |
| `cargo nextest run -p fret-ui -E 'test(pointer_region)' --no-fail-fast` | Pass: 25/25 | PointerRegion capture, bubbling, hit classification, cache reuse, and lifecycle behavior remain coherent |
| `cargo nextest run -p fret-ui-shadcn --lib -E 'test(context_menu_ignores_right_mouse_up_directly_under_anchor_before_move) \| test(context_menu_left_pointer_down_does_not_open_or_write_an_anchor) \| test(context_menu_rolls_back_anchor_when_immediate_open_is_rejected)' --no-fail-fast` | Pass: 3/3 | Normal left clicks leave ContextMenu state untouched; immediate right-click commits anchor before open, and rejected opening rolls it back without timers or capture |
| `cargo nextest run -p fret-ui-material3 -E 'test(switch_ripple_origin_tracks_pointer_down_position) | test(switch_keyboard_ripple_origin_ignores_stale_pointer_down) | test(radio_ripple_origin_tracks_pointer_down_position) | test(search_bar_press_ripple_expands_on_fixed_frames)' --no-fail-fast` | Pass: 4/4 | Recipe-owned pointer history preserves pointer and keyboard ripple-origin behavior, including the explicit SearchBar path |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 60/60 | Parser, owner, sealed-type, removed-symbol, and zero-debt policy regressions remain intact |
| `python3 tools/check_code_retention_zones.py` | Pass: 15 exact fields, 7 field debts, 14 owners, 7 coverage debts, 26 removed identifiers absent from 6,865 production Rust files | The sealed Window ledger is recursively code-free and the generic public state identifier cannot return |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 14 violations | Seven exact field debts and seven incomplete-owner coverage debts still block U9 closeout |
| `python3 tools/check_vnext_mechanism_baseline.py --print-contract-digest` | Pass: 1,012 protected tests, 995 minimum, digest `c17766061165c00af60bdf6bef01100a8b7ac4f0cd27d0787c4bf78cb7cc214c` | Twelve ledger lifecycle tests are additive, and the strengthened panic oracle proves capture cleanup without removing a prior assertion fingerprint |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 563d6ece00e03fe69201e544cfe82af763a82299 --verify-compiled-inventory` | Pass | The historical comparison accepts no behavior relaxation and every tracked host-applicable test is present in a compiled binary |

## U9 VirtualList retained product closure evidence (partial checkpoint 2026-07-23)

U9 remains open. This slice closes only the owner-coverage debt for the concrete
`VirtualListPrepaintWindowOutput`; it does not claim a complete Window frame product, static Node
dispatch, or closure of the remaining exact and owner-coverage debt.

### Outcome and ownership

- Every production field of `VirtualListPrepaintWindowOutput` is now an exact retained zone. The
  product contains only a stable element identity, sealed virtual-list policy/range values, sealed
  core axis and pixel DTOs, and primitive counters.
- The retention graph recursively seals `Axis`, `Px`, `VirtualListMeasureMode`, and `VirtualRange`.
  The prepaint output names `fret_core::Px` directly, and the existing Node text-measure cache
  imports the same core type directly, so a wildcard import cannot bypass exact sealed-type
  resolution.
- The production prepaint lifecycle remains unchanged: the product is published by the real
  virtual-list prepaint traversal and cleared on its authoritative key or node lifecycle. This is a
  type-closure tightening, not a compatibility API or behavior change.
- `SceneChunk`, `TextInputProps`, `TextInput`, `ViewCacheBuildBoundaryFrame`, `WindowElementState`,
  and `Node` remain the six explicit owner-coverage debts. Seven exact code-bearing fields remain
  visible; zero-debt mode therefore still fails by design.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --lib -E 'test(virtual_list_prepaint_product_follows_production_key_and_node_lifecycle) or test(text_wrapped_measure_cache)' --no-fail-fast` | Pass: 4/4 | The production prepaint product still follows key/node lifecycle, and the Node text-measure cache remains correct after explicit core type binding |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 60/60 | Parser, owner, sealed-type, removed-symbol, and zero-debt policy regressions remain intact |
| `python3 tools/check_code_retention_zones.py` | Pass: 28 exact fields, 7 field debts, 14 owners, 6 coverage debts, 26 removed identifiers absent from 6,865 production Rust files | The full VirtualList product is recursively sealed and every field is tracked |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 13 violations | Seven exact debts and six incomplete-owner coverage debts still block U9 closeout |
| `cargo fmt --check` | Pass | The narrow Rust type-qualification changes remain formatted |

## U9 SceneChunk retained graph closure evidence (partial checkpoint 2026-07-23)

U9 remains open. This slice closes the `SceneChunk` owner-coverage debt without claiming static
Node dispatch, a complete Window frame product, or closure of the remaining exact and owner
coverage debt.

### Outcome and ownership

- All four production fields of `SceneChunk` (`ops`, `text_blob_ids`, `closure`, and
  `fingerprint`) are recursively classified. The graph reaches only renderer DTOs, scalar
  geometry, stable resource IDs, and standard containers; it rejects code, callbacks, type-erased
  state, and user drop glue.
- The retention checker now distinguishes direct array-length const expressions from types, resolves
  only local relative reexports whose modules are explicitly declared at top level and unique glob
  imports, binds `crate::` paths to one source crate, and rejects ambiguous imports or an external
  crate path rewritten as a local module. These rules make the complete scene graph inspectable
  without a broad allowlist.
- `TextInputProps`, `TextInput`, `ViewCacheBuildBoundaryFrame`, `WindowElementState`, and `Node`
  are the five remaining explicit owner-coverage debts. Seven exact code-bearing fields remain
  visible; zero-debt mode therefore fails by design with twelve findings.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `PYTHONPATH=tools python3 -m unittest tools.test_check_code_retention_zones -v` | Pass: 70/70 | Direct array-length, declared-local-relative, unique-glob, external-use, and foreign-`crate::` reexport resolution remain fail-closed while existing carrier, Drop, and alias regressions stay protected |
| `python3 tools/check_code_retention_zones.py` | Pass: 28 exact fields, 7 field debts, 14 owners, 5 coverage debts, 26 removed identifiers absent from 6,865 production Rust files | `SceneChunk` is fully sealed and every remaining debt is explicit |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 12 violations | Seven exact code-bearing fields and five incomplete-owner graphs still block U9 closeout |
| `cargo nextest run -p fret-core --lib -E 'test(scene_chunk_)' --no-fail-fast` | Pass: 6/6 | Replay, closure metadata, resource references, scope rejection, and manifest behavior remain unchanged |

## U9 NodeKernel carrier dispatch evidence (partial checkpoint 2026-07-23)

U9 remains open. This slice removes the production `Node::widget: Box<dyn Widget>` retention debt
without claiming the final static `ElementRecord` dispatch required by ADR 0342.

### Outcome and ownership

- `Node` retains a sealed `NodeKernel::Element` carrier whose only production variant owns a
  concrete boxed declarative `ElementHostWidget`. The `Box<dyn Widget>` probe is isolated behind
  `#[cfg(test)]`, so it cannot enter the shipping retained graph.
- The final first-party `compat-retained-widgets` feature and `FixedSplit` helper are deleted. The
  linked-cursor example and the layout fallback probe now use declarative `Flex` composition.
- `UiTree::with_node_kernel_mut` preserves the prior take/call/restore-or-deferred-cleanup panic
  boundary. Every production lifecycle path now accesses the sealed carrier rather than a dynamic
  `Node::widget` field.
- The retention ledger removes the exact Node trait-object debt. It now reports 27 exact fields,
  6 exact debts, 14 owners, and 5 owner-coverage debts; strict mode fails on the remaining 11
  debts. `Node` coverage, the retained `Widget` lifecycle, `ElementHostWidget` decomposition, and
  final `ElementRecord` matching remain explicit U9 work.
- The mechanism baseline remains at 1,012 protected tests. Its ADR-controlled transition renames
  the internal panic-restoration access API from `with_widget_mut` to `with_node_kernel_mut` and
  replaces the retained split probe with the same no-widget-fallback assertion on the declarative
  path.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --lib element_node_uses_the_sealed_element_kernel --no-fail-fast` | Pass: 1/1 | Production element construction selects `NodeKernel::Element` while element binding remains deferred to normal mount ownership |
| `cargo nextest run -p fret-ui --lib widget_restores_before_panic_resumes --no-fail-fast` | Pass: 1/1 | Carrier extraction restores after an injected panic before unwind resumes |
| `cargo nextest run -p fret-ui --lib declarative_flex_registers_viewport_roots_without_widget_fallback_solves --no-fail-fast` | Pass: 1/1 | Declarative split layout remains in the engine path without widget fallback solves |
| `cargo nextest run -p fret-ui --lib --no-fail-fast` | Pass: 1,276/1,276 | Sealed carrier dispatch, panic restoration, and the existing UI mechanism suite remain compatible |
| `cargo nextest run -p fret-examples --test basic_plot_demos_surface --no-fail-fast` | Pass: 28/28 | The linked-cursor example exposes declarative plot and Flex composition only |
| `python3 tools/test_check_surface_policy.py` | Pass | The positive linked-cursor fixture proves one vertical Flex root; the rejected fixture locks `FixedSplit` as forbidden |
| `python3 tools/check_surface_policy.py --compare-ref 20091a7297` | Expected inherited failure: 3 ContextMenu legacy-ledger drifts | The affected ContextMenu files are unchanged from the comparison point; the linked-cursor declarative boundary passes without widening an allowlist |
| `cargo clippy -p fret-ui --lib -- -D warnings` | Pass | The sealed kernel and deletion-first public surface add no lint warnings |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 70/70 | Exact-field, owner-coverage, removed-symbol, and strict-mode policy regressions remain protected |
| `python3 tools/check_code_retention_zones.py` | Pass: 27 exact fields, 6 field debts, 14 owners, 5 coverage debts, 26 removed identifiers absent from 6,864 production Rust files | The production Node trait-object field is no longer a debt entry |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 11 violations | Six exact code-bearing fields and five incomplete-owner graphs still block U9 closeout |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 20091a7297 --print-contract-digest` | Pass: digest `41b4eec5fa740f5979174d2c9556f82c72e320b384071bb8abdf6ee5c11f9db0` | ADR 0342 binds the API rename and declarative compatibility-exit probe transition |

## U9 TextInput non-owning model evidence (partial checkpoint 2026-07-23)

U9 remains open. This slice removes strong model ownership from the retained single-line text-input
path and expands the retention ledger to name the equivalent multiline and panel-fraction debt. It
does not claim Model migration for those controls or for legacy ecosystem components.

### Outcome and ownership

- `TextInputProps::new` and `BoundTextInput::new` borrow `Model<String>` and retain only its stable
  `ModelId`. Application or View state remains the strong owner; final owner release makes the
  binding stale instead of allowing retained UI to extend lifetime.
- `BoundTextInput` records uninitialized, live, temporarily unavailable, and stale binding states
  explicitly. `AlreadyLeased` is a recoverable admission failure: it cancels registered blink and
  autoscroll timers, disables ingress without declaring the model dead, and rehydrates on the next
  successful observed read. Rebinding the same retained host resets the old editor state before any
  event can write A's buffer into B. Release of B's final owner clears text, selection, IME,
  asynchronous clipboard tokens, and selection timers, then rejects keyboard, command,
  platform-text, and accessibility mutations.
- Public single-line text recipes in `fret-ui-kit`, shadcn, Material 3, and UI AI borrow the
  application/View-owned model at entry. Frame-local recipe clones remain implementation details;
  the mounted product cannot become the model owner. `IntoTextValueModel` remains only for the
  explicitly indebted multiline path.
- The runtime's ID-based read, clone, revision, and update operations are doc-hidden cross-crate
  integration APIs. They validate the stored type, never increment the strong count, and fail
  closed after release.
- All twenty-five `TextInputProps` fields are recursively classified. Exact `smol_str::SmolStr`
  trust requires the expected Cargo package and accepted registry version. Local modules, extern
  aliases, dependency aliases, and path/git/registry substitutions cannot inherit it.
- `TextAreaProps` and `ResizablePanelGroupProps` are field-inventory-bound retained owners. Their
  pure style values are sealed DTOs; the later focused checkpoints remove their strong `Model`
  fields rather than hiding them under the broader Node coverage debt.
- The current ledger records 76 exact fields, 6 field debts, 16 owners, and 4 owner-coverage debts.
  Strict mode rejects exactly 10 findings. U9 remains open for the four partial owner graphs,
  remaining typed state, scans, interaction snapshots, and complete Window products.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-runtime --lib id_access_is_typed_non_owning_and_fails_closed_after_release --no-fail-fast` | Pass: 1/1 | Typed ID access works while live, rejects type mismatch, and returns NotFound after final release |
| `cargo nextest run -p fret-ui --lib model_binding_does_not_extend_model_lifetime --no-fail-fast` | Pass: 1/1 | The retained text-input binding does not increment model ownership |
| `cargo nextest run -p fret-ui text_input_same_node_rebind_and_owner_release_fail_closed` | Pass: 1/1 | Same-node A-to-B rebind cannot leak the old editor buffer; final owner release disables all tested edit and submit paths |
| `cargo nextest run -p fret-ui --lib text_input --no-fail-fast` | Pass: 84/84 | Text editing, IME, selection, same-node rebind, stale-owner rejection, and declarative input behavior remain intact |
| `cargo nextest run -p fret-ui --lib leased_model --no-fail-fast` | Pass: 3/3 | A nested model lease keeps single-line, multiline, and panel bindings recoverable; text timer cancellation prevents stale timer targets from surviving the transient failure |
| `cargo check -p fret-ui --tests` | Pass | Core test consumers compile against the borrowing constructor and hidden ID integration path |
| `cargo check -p fret-ui-shadcn -p fret-ui-material3 -p fret-ui-ai -p fret-ui-editor -p fret-genui-shadcn --all-targets` | Pass | Default ecosystem consumers compile against borrowed single-line recipe APIs; app/gallery migration remains assigned to U22 |
| `cargo nextest run -p fret-ui-shadcn -p fret-ui-material3 -E 'test(public_thin_constructors_or_wrappers_prefer_typed_conversion_outputs_when_no_raw_seam_is_required) \| test(material3_search_view_offers_uncontrolled_copyable_path_while_keeping_controlled_new) \| test(material3_autocomplete_offers_uncontrolled_copyable_query_path_while_keeping_controlled_new) \| test(material3_exposed_dropdown_offers_uncontrolled_copyable_selected_and_query_paths) \| test(material3_text_field_offers_uncontrolled_copyable_value_path_while_keeping_controlled_new) \| test(material3_search_bar_borrows_its_author_owned_text_model)' --no-fail-fast` | Pass: 6/6 | shadcn and Material 3 source contracts require borrowed single-line model entries and reject by-value regressions |
| `PYTHONPATH=tools python3 -m unittest tools.test_check_code_retention_zones -v` | Pass: 76/76 | External-value trust is bound to Cargo provenance and rejects top-level and nested local modules plus extern/dependency aliases |
| `python3 tools/check_code_retention_zones.py` | Pass: 76 exact fields, 8 field debts, 16 owners, 4 coverage debts, 26 removed identifiers absent from 6,865 production Rust files | Single-line text binding is closed; multiline and panel-fraction bindings are exact debts |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 12 violations | Eight exact fields and four incomplete owner graphs still block U9 closeout |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref d98dfe00be --verify-compiled-inventory --print-contract-digest` | Pass: 1,013 protected tests, 995 minimum, digest `694a7a77c74e0b46b03987a6ece93ad17cd500f54a72613e6ee1625ce5d8d285` | The same-node rebind/final-owner-release regression is compiled and oracle-bound as a strictly additive mechanism proof |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Expected fail: 32 legacy-checkpoint violations | Three ContextMenu ledger drifts predate this slice; the remaining 29 arise because the frozen U7 scanner sees the still-legacy `Model` spelling in the now-correct borrowed single-line signatures. Do not expand the allowance: U21 must remove public Model doctrine and U22 must migrate consumers to the final controlled-text contract. |

## U9 TextArea non-owning model evidence (partial checkpoint 2026-07-23)

U9 remains open. This follow-up removes the named multiline strong-model debt rather than retaining
a compatibility bridge. It does not claim migration of every application and gallery call site;
those consumers stay assigned to U22 and must establish durable model ownership before switching to
the borrowed API.

### Outcome and ownership

- `TextAreaProps::new` and `BoundTextArea::new` borrow `Model<String>` and retain only `ModelId`.
  The host resolves the typed ID at layout, paint, command, platform-text, event, and accessibility
  ingress; a missing or wrong-typed model moves the binding to stale state and fails closed, while
  `AlreadyLeased` pauses ingress and cancels registered timers until a subsequent observed read
  restores the live binding.
- Same-node rebinding clears text, selection, preedit/IME state, asynchronous clipboard tokens,
  pointer-selection/autoscroll state, scroll geometry, and caret state before model B can receive
  ingress. Final owner release applies the same reset, clears live window timer targets, emits
  cancellation for active caret/autoscroll timers, and disables focusability and mutation. Focused
  platform text queries recheck the declarative model ID before the next layout pass.
- shadcn `Textarea<'a>` and the UI-kit, Material 3, editor, and GenUI lowering paths accept
  borrowed models. The shadcn builder carries that explicit borrow through lowering, while the
  mounted core product retains only the stable ID. The obsolete shadcn `IntoTextValueModel` bridge
  and the matching `fret` local-state adapters are deleted.
- The exact retention ledger now records 76 fields, 6 exact debts, 16 owners, and 4 coverage debts.
  `ResizablePanelGroupProps` is covered by the subsequent panel binding checkpoint; strict mode
  rejects exactly 10 findings.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --lib text_area --no-fail-fast` | Pass: 26/26 | Text editing, IME, selection, layout, semantics, same-node rebind, final-owner release, immediate stale platform-query rejection, and timer cancellation remain intact |
| `cargo nextest run -p fret-ui --lib model_binding released_binding --no-fail-fast` | Pass: 4/4 | Both text controls retain no strong model handle; stale multiline binding fails closed and cleanly recovers on rebind |
| `cargo nextest run -p fret-ui-shadcn --lib textarea --no-fail-fast` | Pass: 13/13 | Multiline recipe semantics, resize, focus motion, and lowered-element lifetime remain intact |
| `cargo nextest run -p fret-ui-shadcn --lib public_thin_constructors_or_wrappers_prefer_typed_conversion_outputs_when_no_raw_seam_is_required --no-fail-fast` | Pass: 1/1 | The public shadcn API requires borrowed textarea models and rejects the old by-value bridge |
| `cargo check -p fret-genui-shadcn -p fret-ui-kit -p fret-ui-material3 -p fret-ui-editor` | Pass | First-party multiline recipe/lowering paths compile against borrowed core props |
| `cargo check -p fret` | Pass | The root app kit no longer references the deleted multiline conversion trait |
| `cargo clippy -p fret-ui -p fret-ui-shadcn -p fret-ui-kit -p fret-ui-material3 -p fret-ui-editor -p fret-genui-shadcn -p fret --all-targets -- -D warnings` | Pass | Core, first-party recipe, root-app, and test call sites compile cleanly against the tightened borrowed API |
| `python3 tools/check_code_retention_zones.py` | Historical checkpoint: 76 exact fields, 7 field debts, 16 owners, 4 coverage debts, 26 removed identifiers absent from 6,864 production Rust files | TextArea is no longer a temporary retained-owner debt; the later panel checkpoint reduces the field-debt count again |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Historical checkpoint: expected fail with exactly 11 violations | The later panel checkpoint removes the resizable-panel field debt; typed-state fields and four incomplete owner graphs remain |

## U9 ResizablePanelGroup non-owning model evidence (partial checkpoint 2026-07-23)

U9 remains open. This slice removes the last retained strong-model prop field. It does not claim
that the remaining typed-state products, incomplete owner graphs, or Window-frame product are
closed.

### Outcome and ownership

- `ResizablePanelGroupProps::new` and `BoundResizablePanelGroup::new` borrow
  `Model<Vec<f32>>` and retain only `ModelId`. The retained host accesses the typed ID only while
  the author-owned model remains live.
- `BoundResizablePanelGroup` uses a sticky stale latch rather than retaining an unused model
  revision. `AlreadyLeased` is transient and never sets that latch; a missing or wrong-typed model
  does. A same-node A-to-B rebind or final owner release clears the old cached geometry, hover
  state, and drag state. If a drag owned pointer capture, the next matching terminal or movement
  event releases that exact capture before it can apply the old grab offset to B. Paint and
  semantics validate liveness without cloning fractions; layout and interaction read current data.
- shadcn `ResizablePanelGroup<'a>` and `resizable_panel_group(...)` explicitly borrow the fractions
  model. The workspace split-pane lowering and gallery snippets do the same; the mounted runtime
  product remains non-owning.
- `IntoFloatVecModel` remains available only for components that intentionally preserve their own
  value bridge. The resizable recipe no longer uses it as a hidden strong-model compatibility path.
- The exact retention ledger records 76 fields, 6 exact debts, 16 owners, and 4 coverage debts.
  Strict mode rejects exactly 10 findings, none of which is a retained model binding.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --lib resizable_panel_group --no-fail-fast` | Pass: 12/12 | Drag, keyboard resize, viewport roots, lifetime, same-node rebind, stale-owner capture release, disabled semantics, and transient lease recovery remain coherent |
| `cargo nextest run -p fret-ui-shadcn --lib resizable --no-fail-fast` | Pass: 7/7 | Borrowed recipe construction preserves default chrome, splitter semantics, grip behavior, vertical orientation, and lowered-element lifetime |
| `cargo nextest run -p fret-ui-shadcn --test resizable_panel_group_layout --no-fail-fast` | Pass: 1/1 | Borrowed shadcn recipe preserves caller height during frame lowering |
| `cargo nextest run -p fret-ui-shadcn --lib public_thin_constructors_or_wrappers_prefer_typed_conversion_outputs_when_no_raw_seam_is_required --no-fail-fast` | Pass: 1/1 | The public recipe surface requires borrowed fractions models and rejects the former by-value conversion bridge |
| `cargo check -p fret-ui -p fret-ui-shadcn -p fret-workspace --all-targets` | Pass | Core host, recipe facade, and workspace split panes compile against borrowed constructors |
| `python3 tools/check_code_retention_zones.py` | Pass: 76 exact fields, 6 field debts, 16 owners, 4 coverage debts, 26 removed identifiers absent from 6,864 production Rust files | Panel fractions are no longer a temporary retained-owner debt |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 10 violations | The remaining typed-state fields and four incomplete owner graphs keep U9 open |

## U9 component and overlay ID-retention evidence (partial checkpoint 2026-07-25; reviewed 2026-07-26)

U9 remains open. This checkpoint supersedes the current-state interpretation of the three
2026-07-23 model-binding sections above; those sections remain as chronological evidence of the
earlier borrowed-constructor slice. It does not make `ModelId` the final user-facing state doctrine:
U21 removes legacy `Model` APIs and U22 migrates consumers to the final controlled-state surface.

### Outcome and ownership

- Core `TextInputProps`, `TextAreaProps`, `ResizablePanelGroupProps`, and their retained bindings
  accept and retain only `ModelId`. Application, View, or `LocalState` owns the strong model.
- Migrated shadcn and Material component structs retain IDs. ID-backed shadcn `Textarea` and
  `ResizablePanelGroup` constructors accept `ModelId` exactly, so passing the last strong handle by
  value is a compile-time error rather than an immediately stale component. The remaining
  `IntoTextValueModel`/`IntoFloatVecModel` entry points belong only to components that intentionally
  retain their own strong model during the U21/U22 migration.
- The raw identity seam remains migration-only. The review exposed its erased-type cost when unconstrained
  resizable literals compiled as `Vec<f64>` while retained bindings expected `Vec<f32>`. Current
  U9 callsites annotate the temporary model type; U21/U22 must replace public raw-ID controls with
  typed Entity-derived inputs and prove wrong state types fail during compilation.
- Resizable terminal pointer events release an active drag before reading the fractions model.
  Pointer-up or cancellation therefore cannot strand capture when the model is temporarily leased;
  post-lease interaction remains live.
- `OverlayRequest`, typed Window overlay requests, cached declarations, active open-state records,
  toast-layer specs, and retained toast action/timer paths keep only IDs. A released modal owner
  hides the layer on the next frame; a released toast store makes retained work no-op. Neither cache
  prolongs model lifetime.
- The exact retention ledger currently records 76 fields, 6 exact debts, 16 owners, and 4 coverage
  debts across 6,865 production Rust files. The ten remaining findings keep U9 open.
- The legacy v3 checkpoint was reduced monotonically by 29 rows and 110 callsites, from 38,039 to
  37,929. No allowance or fingerprint was added or replaced.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --all-features --no-fail-fast --status-level fail` | Pass: 1,341/1,341 | The complete retained UI mechanism suite covers leased pointer-up/cancel cleanup, post-cancel movement, rebind, final owner release, and borrowed placement reuse |
| `cargo nextest run -p fret-ui-gallery --test resizable_docs_surface --no-fail-fast --status-level fail` | Pass: 2/2 | Copyable resizable examples teach an explicit temporary `Vec<f32>` model and the ID-only migration call shape |
| `cargo nextest run -p fret-ui-material3 --lib -E 'test(material3_search_view_offers_uncontrolled_copyable_path_while_keeping_controlled_new) or test(material3_autocomplete_offers_uncontrolled_copyable_query_path_while_keeping_controlled_new) or test(material3_exposed_dropdown_offers_uncontrolled_copyable_selected_and_query_paths) or test(material3_text_field_offers_uncontrolled_copyable_value_path_while_keeping_controlled_new) or test(material3_search_bar_retains_only_its_author_owned_text_model_id)' --no-fail-fast` | Pass: 5/5 | Migrated Material text-bearing structs expose ID-backed controlled seams and retain no strong text model |
| `cargo nextest run -p fret-ui-shadcn --lib public_thin_constructors_or_wrappers_prefer_typed_conversion_outputs_when_no_raw_seam_is_required --no-fail-fast` | Pass: 1/1 | Current shadcn constructor source contracts match the ID-retention migration surface |
| `cargo nextest run -p fret-ui-kit --no-fail-fast` | Pass: 612/612 | Overlay behavior plus modal/toast cache lifetime regressions remain green |
| `cargo nextest run -p fret-ui-material3 --no-fail-fast` | Pass: 484/484 | Material component behavior, accessibility, motion, and source contracts remain green |
| `cargo nextest run -p fret-ui-shadcn --no-fail-fast` | Pass: 1,940/1,940; 1 skipped | shadcn recipes, snapshots, interaction behavior, and constructor contracts remain green |
| `python3 tools/check_code_retention_zones.py` | Pass: 76 exact fields, 6 field debts, 16 owners, 4 coverage debts, 26 removed identifiers absent from 6,865 production Rust files | The component binding slice adds no retained strong-model debt |
| `python3 tools/vnext/shrink_legacy_surface_checkpoint.py --write` | Pass: 29 rows and 110 callsites removed; 38,039 to 37,929 | The legacy checkpoint shrank without accepting replacement fingerprints |
| `cargo check --workspace --all-targets` | Pass | Every workspace target compiles against the ID-only component and overlay products |
| `cargo check -p fret-host-web --target wasm32-unknown-unknown --all-targets` | Pass | The new web host and its centralized workspace dependencies compile on the actual wasm target |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass | The full workspace has no lint debt introduced by the migration |
| `cargo nextest run -p fret-executor --features tokio --no-fail-fast` | Pass: 29/29 | Explicit async poll consumption remains correct on the Tokio-enabled executor path |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 563d6ece00e03fe69201e544cfe82af763a82299 --verify-compiled-inventory --print-contract-digest` | Pass: 1,015 protected UI tests, 995 minimum, digest `f1dacb5700c5ae72f1ca0213e8a9434362f636d4a3d2d8830d5d22f5452e07b6` | The accepted compatibility-test replacement remains ADR-bound across the branch; the three owner-release regressions are compiled additive proofs, and the resizable regression covers leased pointer-up, leased pointer-cancel, and post-cancel movement |
| `python3 tools/test_vnext_authoring.py` | Pass: 8/8 downstream compile cases | The current runtime/UI authoring contract remains usable without a legacy prelude |
| `python3 tools/test_vnext_facade_authoring.py` | Pass | A downstream fixture depending only on `fret` can reach the current vNext facade names |
| `python3 tools/check_vnext_author_scorecard.py` | Pass: 3 paired authoring cases | The pinned Fret/GPUI authoring comparison remains internally coherent |
| `python3 tools/check_layering.py` | Pass: 104 package roles | ID access and component migration preserve declared package boundaries |
| `python3 tools/check_workstream_catalog.py` | Pass: 544 dedicated workstream directories and 47 standalone documents | Workstream indexes remain coherent after deleting superseded plans |
| `python3 tools/check_adr_supersession.py` | Pass | Replacement, amendment, and vNext domain-owner metadata remain coherent |
| `python3 tools/vnext/shrink_legacy_surface_checkpoint.py` | Pass: unchanged | The committed 37,929-callsite checkpoint exactly matches the current tree |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | The branch introduces no unbound legacy-surface fingerprint or allowance expansion |
| `git diff --check` | Pass | The checkpoint has no whitespace errors |

## U9 code-free legacy-global observation evidence (partial checkpoint 2026-07-26)

This slice removes `TypeId` from both cross-frame global-observation maps without replacing it
with a hash or exposing a new authoring concept. `LegacyTypedState` assigns a process-unique,
monotonic, non-reused `LegacyGlobalId`; only that code-free identity reaches UI retained products. The type
identity, diagnostics metadata, and typed value remain in the runtime-owned compatibility arena.
The legacy changed-`TypeId` list is lowered once at invalidation ingress. U21/U23 must replace this
bridge with exact Resource dependencies and delete both the identity and the arena.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-runtime -p fret-ui --lib -E 'test(legacy_global_identity_is_stable_distinct_and_resolves_owner_metadata) or test(global_change_invalidates_observers) or test(replacement_application_does_not_alias_retained_global_observations) or test(empty_global_observation_record_removes_previous_node_entry) or test(global_observation_record_reports_mask_changes_without_edge_churn) or test(global_observation_record_reports_subscriber_migration_as_edge_churn) or test(nested_view_cache_replays_exact_layout_query_region_membership)' --no-fail-fast` | Pass: 7/7 | Runtime identity is stable and distinct, replacement Applications cannot alias retained global observations, diagnostics reverse lookup remains available, and exact global invalidation/cache observation behavior survives the retained-key change |
| `cargo check -p fret-runtime -p fret-ui -p fret-bootstrap --all-targets` | Pass | Runtime owner arena, retained UI indexes, Canvas lowering, and diagnostics consumers compile against the ID-only contract |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 76/76 | The retained-zone checker accepts the sealed ID type and rejects policy drift |
| `python3 tools/check_code_retention_zones.py` | Pass: 76 exact fields, 4 field debts, 16 owners, 4 coverage debts, 26 removed identifiers absent from 6,866 production Rust files | Both global-observation maps are exact code-free zones; eight findings keep U9 open |
| `cargo nextest run -p fret-runtime --lib --no-fail-fast --status-level fail` | Pass: 270/270 | The runtime owner arena and legacy global lifecycle remain fully green |
| `cargo nextest run -p fret-ui --all-features --no-fail-fast --status-level fail` | Pass: 1,342/1,342 | The full UI suite preserves retained observations, invalidation, cache replay, Canvas, diagnostics behavior, and replacement-Application isolation |
| `cargo nextest run -p fret-bootstrap --no-fail-fast --status-level fail` | Pass: 11/11 | Bootstrap diagnostics continue to resolve retained global IDs through the hidden runtime bridge |
| `cargo clippy -p fret-runtime -p fret-ui -p fret-bootstrap --all-targets -- -D warnings` | Pass | The affected runtime, UI, and diagnostics crates remain warning-free |
| `python3 tools/generate_vnext_mechanism_oracles.py --write` | Pass | The controlled oracle section refreshes the two migrated source fingerprints and adds the reviewed replacement-Application regression |
| `python3 tools/check_vnext_mechanism_baseline.py --verify-compiled-inventory --print-contract-digest` | Pass: 1,016 protected tests, 995 minimum, digest `ff4ba7c56c5363bee2837085dfc092d73d1da8a353639aafa1dbf67cac94f58d` | Every host-applicable protected test is compiled; the migration adds one cross-Application isolation proof without lowering the baseline floor |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 563d6ece00e03fe69201e544cfe82af763a82299 --verify-compiled-inventory --print-contract-digest` | Pass: 1,016 protected tests, 995 minimum, digest `ff4ba7c56c5363bee2837085dfc092d73d1da8a353639aafa1dbf67cac94f58d` | The branch baseline preserves every prior protected test and assertion family while adding the reviewed cross-Application isolation regression |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | The new ID module preserves every frozen legacy callsite fingerprint and adds no allowance |

## U9 retained TextInput graph evidence (partial checkpoint 2026-07-26)

This slice closes the retained-owner coverage debt for the concrete `TextInput` editor state. It
does not claim that the remaining generic element-local typed state, Node lifecycle, scans, or
complete Window product are acceptable.

### Outcome and ownership

- All fifty production fields of `TextInput` are exact retained zones. Their recursive graph reaches
  only sealed kernel DTOs, stable IDs/tokens, scalar values, strings, and recursively checked
  standard containers; it contains no callback, future, vtable, typed `Any`, or user drop glue.
- The checker recognizes `RefCell` and public standard collection defining-module spellings as
  recursively checked containers only when path resolution proves the standard-library export. A
  local `std` declaration and a qualified non-standard path fail closed instead of impersonating
  the container.
- Trusted container names are derived from the exact export registry, so adding a container cannot
  update one allowlist while silently omitting its qualified paths. Exact zones and debts
  automatically classify their matching retained-owner field; only nested fields without a zone
  remain in `fully_analyzed_fields`. Owner analysis is cached for the exact-zone pass, so every such
  field is recursively traversed once.
- Direct imports inside the IME module make `Deduper`, `ImeEvent`, and `TickId` ownership explicit to
  both Rust and the source-contract graph; runtime behavior is unchanged.
- The ledger now records 125 exact fields, four field debts, sixteen owners, and three owner-coverage
  debts. Strict mode rejects exactly seven findings, so U9 remains open.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 83/83 | Recursive `RefCell` and public collection-path acceptance, callback rejection, local-standard-library impersonation, zone/debt single-source owner classification, and one-pass recursive analysis remain protected alongside the existing policy suite |
| `python3 tools/check_code_retention_zones.py` | Pass: 125 exact fields, 4 field debts, 16 owners, 3 coverage debts, 26 removed identifiers absent from 6,866 production Rust files | Every retained `TextInput` field is bound to the exact owner inventory and recursively closed |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 7 violations | Four element-local typed-state fields and three incomplete owner graphs still block U9 closeout |
| `cargo nextest run -p fret-ui --lib -E 'test(text_input) or test(ime_)' --no-fail-fast` | Pass: 121/121 | IME, clipboard, semantics, platform text queries, model rebind, and final-owner release remain unchanged after making the IME type graph explicit |
| `cargo check -p fret-ui --all-targets` | Pass | Production and test targets compile against the fully classified retained editor-state graph |

## U9 SelectableText sealed-state evidence (partial checkpoint 2026-07-26)

This slice moves one complete kernel family out of the generic element-state carrier without
creating another public state doctrine. `SelectableTextState` is crate-private and owned by a
dedicated two-generation store; view-cache and retained-row products carry only exact sealed
membership. Cache reuse inherits membership metadata, validates the mounted live topology, and only
then promotes state. Missing topology clears membership, current-frame root authority rejects stale
rebind ownership, and retained membership cannot create a partial product that shadows complete
replay. Membership uses set semantics. Paint-cache replay and nested cache hits publish the same
exact membership. The generic maps, hook carriers, mounted subtree scans, and incomplete retained
owners remain U9 debt.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui -E 'test(selectable_text_) or test(cache_inheritance_cannot_shadow_complete_retained_product_replay) or test(forgetting_view_cache_topology_clears_selectable_membership)'` | Pass: 36/36 | Selection behavior plus rejected/missing topology, forgotten membership, absent-root rebind, paint-cache/nested propagation, no-resurrection, and complete retained-product replay remain green |
| `cargo nextest run -p fret-ui --all-features -E 'test(selectable_text) or test(selection_indices) or test(view_cache) or test(paint_cache_replay_touches_selectable_text_span_state_for_replayed_subtrees)' --no-fail-fast` | Pass: 138/138 | Selection, keyboard, pointer, copy, paint, semantics, cache, retained replay, exact release, and no-resurrection behavior remain green |
| `cargo nextest run -p fret-ui-shadcn --lib -E 'test(alert_dialog) or test(hover_card)' --no-fail-fast` | Pass: 58/58 | External component tests assert retained span activation and hover-card open/close outcomes without exposing the private state carrier |
| `python3 tools/test_vnext_authoring.py` | Pass: 8/8 | A `fret-ui`-only downstream crate can use the supported authoring surface but cannot import `SelectableTextState` or generic element-state access, and the removed `with_state` aliases remain absent |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 100/100 | The definition-bound migration gate covers generic and convenience calls, turbofish, initializer and closure types, import/type/accessor aliases, module re-exports, ordinary and UFCS `TypeId`, macro-metavariable use paths, same-named foreign types, test masking, and policy failures |
| `python3 tools/check_code_retention_zones.py` | Pass: 128 exact fields, 4 field debts, 16 owners, 3 coverage debts, 1 migrated element state, 26 removed identifiers across 6,867 production Rust files | The sealed state graph is exact, no temporary debt was added, and production cannot route `SelectableTextState` through legacy generic access, type aliases, or `TypeId` |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: 7/7 declared debts | U9 remains open on four retained fields and three incomplete retained owners; the checkpoint does not hide them |
| `RUSTDOCFLAGS='-D rustdoc::broken_intra_doc_links' cargo doc -p fret-ui --no-deps` | Pass | Removing the legacy state aliases leaves no broken public Rustdoc links |
| `cargo check -p fret-ui -p fret-ui-shadcn --all-targets --all-features` | Pass | Core and affected ecosystem production/test targets compile together |
| `cargo clippy -p fret-ui --lib --all-features -- -D warnings` | Pass | The affected core library remains warning-free under strict Clippy |

## U9 VirtualList sealed-state evidence (partial checkpoint 2026-07-26)

This slice moves the second complete element-state family out of generic `Any`/`TypeId`
retention. `VirtualListState` is crate-private and owned by the same two-generation kernel
protocol used for selectable text. Authoring, layout, prepaint, paint, cache replay, and retained
reconciliation use one specialized accessor and publish exact
`KernelStateMembership::VirtualList` values. A source gate rejects generic access, aliases,
re-exports, and ordinary or UFCS `TypeId` dispatch.

The previous `virtualizer::Virtualizer` retained estimate and key callback trait objects in its
options. `fret-ui` now owns a code-free `IndexedMeasurements` product containing stable keys,
measured sizes, padding/gap, and a Fenwick prefix-sum index, and no longer directly depends on
`virtualizer`. The product is the only retained key-cache owner, derives count from indexed sizes,
does not mirror count in the outer state, and transactionally rebuilds configuration, keys, and
Known heights into one final index. Entering Measured from Fixed or Known clears non-layout size
provenance; Measured-to-Measured keyed reorders preserve actual layout measurements. Public
authoring remains `VirtualListOptions`, `VirtualListProps`, and
`ScrollHandle`; a downstream compile-fail fixture locks the state type behind the kernel boundary.
The generic maps, retained-row callbacks, hook carriers, scans, and incomplete retained owners
remain explicit U9 debt.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `python3 tools/check_code_retention_zones.py` before migration | Expected fail: 35 legacy-access violations | Every authoring, event, layout, paint, prepaint, mount, and test path still using generic VirtualList state was identified before replacement |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 100/100 | Definition-bound migration, sealed-type recursion, aliases, re-exports, and `TypeId` bypasses remain covered |
| `python3 tools/check_code_retention_zones.py` | Pass: 129 exact fields, 4 field debts, 16 owners, 3 coverage debts, 2 migrated element states, and 26 removed identifiers across 6,869 production Rust files | The second state family is code-free and no new retained-code debt was admitted |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: 7/7 declared debts | Four retained fields and three incomplete owners remain visible; this partial checkpoint does not claim U9 completion |
| `cargo nextest run -p fret-ui --all-features --lib -E 'test(/virtual_list/) or test(/indexed_measurements/) or test(/scroll_invalidation/) or test(/scroll_to_item/)' --no-fail-fast` | Pass: 72/72 | Keyed reorder, single-owner key/count caching, Known key-cache modes, measurement provenance transitions, range math, scroll invalidation, layout/prepaint, cache replay, retained windowing, semantics, and one-frame expiry remain green |
| `python3 tools/test_vnext_authoring.py` | Pass: 8/8 | Supported downstream authoring still compiles and executes; neither `SelectableTextState` nor the former public `element::VirtualListState` path is importable |
| `RUSTDOCFLAGS='-D rustdoc::broken_intra_doc_links' cargo doc -p fret-ui --no-deps` | Pass | The measured-mode provenance contract and removed state surface leave no broken public Rustdoc links |
| `cargo check -p fret-ui --all-targets` | Pass | Core production and test targets compile after removing the direct dependency |
| `cargo clippy -p fret-ui --lib --all-features -- -D warnings` | Pass | The affected core library remains warning-free under strict Clippy |
| `cargo tree -p fret-ui -e normal --depth 1` | Pass: no `virtualizer` edge | The callback-bearing third-party carrier is absent from the core crate dependency graph |
| `python3 tools/check_vnext_mechanism_baseline.py` and `--compare-ref 563d6ece00e03fe69201e544cfe82af763a82299` | Pass | Protected mechanism coverage and historical behavior oracles remain intact |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | Public state shrinks without adding a replacement legacy surface; one frozen UI-kit documentation callsite is removed monotonically |
| `python3 tools/check_layering.py` | Pass: 104 package roles | The new code-free measurement engine remains inside the existing `fret-ui` mechanism boundary |

## U9 code-free state identity and cache-boundary membership evidence (partial checkpoint 2026-07-27)

U9 remains open. This checkpoint removes the remaining retained `TypeId` identity from the concrete
element-state key and closes two review-found cache/aging regressions without restoring a generic
subtree scan. `ElementStateKey` is a sealed `(GlobalElementId, LegacyGlobalId)` value issued by the
runtime-owned legacy kind registry; type metadata and typed values remain in the temporary runtime
compatibility arena. `ViewCacheBuildBoundaryStore` indexes current-frame `ElementStateAccess` values
by exact element or owner identity and adopts only entries whose concrete `AnyElement` membership is
accepted by the boundary. This covers children constructed before a synthesized overlay's keep-alive
scope begins. Every miss-fast state helper prepares the Window frame before returning a missing
unregistered kind, preserving the two-frame aging contract.

The CE review found and validated both P1 regressions: skipped frame preparation on an unregistered
kind and loss of prebuilt overlay child action hooks after cache hits. Both were fixed with red/green
tests. The review found no API-contract, maintainability, or performance correctness defect; residual
gaps are a large-subtree benchmark and a separate-crate integration fixture for the hidden runtime
bridge. Strict retention mode still fails on exactly four declared debts, so this is not U9 closeout.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --lib unregistered_state_query_still_advances_two_frame_state_aging` | Pass: 1/1 | A never-registered probe no longer delays expiry of unrelated element state |
| `cargo nextest run -p fret-ui --lib prebuilt_view_cache_membership_adopts_exact_state_accesses` | Pass: 1/1 | Exact current-frame membership adopts only accepted prebuilt accesses and drops discarded membership after the declared frame boundary |
| `cargo nextest run -p fret-ui-kit --lib owned_cached_modal_request_stays_visible_during_view_cache_reuse` | Pass: 1/1 | A synthesized cached modal keeps a prebuilt child action hook alive across skipped frames and dispatches it successfully |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 100/100 | Retained-zone policy and migrated-state source gates remain green |
| `python3 tools/check_code_retention_zones.py` | Pass: 129 exact fields, 2 field debts, 16 owners, 2 coverage debts, 2 migrated element states, and 26 removed identifiers across 6,870 production Rust files | The concrete identity/index slice adds no retained code carrier or legacy access |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 4 violations | `WindowElementState.next_state`, `WindowElementState.rendered_state`, and incomplete `WindowElementState`/`Node` owner coverage remain explicit U9 debt |
| `python3 tools/check_layering.py` | Pass: 104 package roles | The runtime-issued kind bridge and cache membership index stay within declared crate boundaries |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | The slice only shrinks the frozen legacy surface |
| `python3 tools/generate_vnext_mechanism_oracles.py --write` | Pass: exactly three existing oracle entries refreshed | The generated baseline captures the strengthened layout-query and retained VirtualList assertions without changing the protected test inventory or minimum |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 563d6ece00e03fe69201e544cfe82af763a82299 --print-contract-digest` | Pass: 1,016 protected tests, 995 minimum, digest `e6990ccf8ccb7a79caf3a1a1f8a6f54dc4f0515d9bbd5e8c670e8fb44e4d71b6` | ADR 0342 binds the branch-level transition and preserves every protected test name and assertion family |

## U9 ScrollState sealed-state evidence (partial checkpoint 2026-07-27)

U9 remains open. This checkpoint moves `ScrollState` out of the legacy `Any`/`TypeId` maps and
into the existing private two-frame kernel-state protocol. All production scroll-state consumers
use one typed accessor; exact `KernelStateMembership::Scroll` values carry only stable element
identity through accepted view-cache and retained-subtree products. The retention checker seals the
complete `ScrollState` graph, including intrinsic measurement cache values and code-free
`ScrollHandle` storage, and rejects any return to a generic state accessor or `TypeId` dispatch.
An exact inventory digest covers every resolved production reference and its local token context,
closing inferred factory and macro-wrapper paths that do not spell the type inside the legacy call.

The focused lifecycle regressions prove both sides of the contract: state disappears after one
fully unaccessed generation and cannot resurrect, while accepted cache and retained-subtree
membership preserve only the authoritative state without writing either generic map. Existing scroll behavior remains unchanged across
the complete scroll-named suite and the full `fret-ui` library suite. Strict retention mode still
fails on exactly the same four declared debts, so this evidence does not claim U9 completion.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --lib -E 'test(scroll_state_drops_after_one_unaccessed_frame_and_does_not_resurrect) or test(scroll_state_view_cache_membership_replays_without_generic_state_access) or test(scroll_state_retained_membership_preserves_only_accepted_state)'` | Pass: 3/3 | Eviction, non-resurrection, generic-map exclusion, cache replay, and retained membership filtering are executable contracts |
| `cargo nextest run -p fret-ui --lib -E 'test(/scroll/)'` | Pass: 173/173 | Existing scrolling, extent-probe, input, layout, paint, cache, and retained behavior remains green |
| `cargo nextest run -p fret-ui --lib --no-fail-fast` | Pass: 1,311/1,311 | The concrete store does not regress other `fret-ui` library mechanisms |
| `cargo clippy -p fret-ui --all-targets -- -D warnings` | Pass | The affected crate and tests remain warning-free under strict Clippy |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 105/105 | The migrated-state policy rejects direct probes, inferred factory routes, macro wrappers, stale reference inventories, and recursively unsealed graphs |
| `python3 tools/check_code_retention_zones.py` | Pass: 130 exact fields, 2 field debts, 16 owners, 2 coverage debts, 3 migrated element states, and 26 removed identifiers across 6,870 production Rust files | `ScrollState` is the third source-gated concrete family and adds no undeclared retained-code debt |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 4 violations | Only both generic maps and incomplete `WindowElementState`/`Node` owner coverage remain |
| `python3 tools/check_layering.py` | Pass: 104 package roles | The specialized state path remains inside the `fret-ui` mechanism boundary |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | Making `ScrollState` crate-private shrinks rather than expands the frozen public surface |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 563d6ece00e03fe69201e544cfe82af763a82299 --print-contract-digest` | Pass: 1,016 protected tests, 995 minimum, digest `e6990ccf8ccb7a79caf3a1a1f8a6f54dc4f0515d9bbd5e8c670e8fb44e4d71b6` | The protected mechanism inventory and contract digest are unchanged |

## U9 ScrollbarState sealed-state evidence (partial checkpoint 2026-07-27)

U9 remains open. This checkpoint moves `ScrollbarState` out of the legacy `Any`/`TypeId` maps and
into a dedicated private two-frame kernel-state store. Pointer event and paint paths use one typed
accessor; exact `KernelStateMembership::Scrollbar` values carry only stable element identity
through accepted view-cache, paint-cache, and retained-subtree products. The hover and thumb-drag
values are ordinary-frame interaction continuity, not shared scroll offset or measurement state,
and are intentionally excluded from the R34 structural-epoch interaction snapshot.

Before implementation, the focused lifecycle tests failed to compile on eight missing accessor,
store, and membership symbols. After migration, they prove eviction, non-resurrection, accepted
cache replay, and retained-membership filtering without writing either generic map. Review then
exposed a missing paint-cache membership touch: repeated replay evicted an active thumb drag before
pointer-up cleanup. A focused regression failed on the absent `Scrollbar` membership, and the typed
replay path now renews and records that exact membership. Existing thumb drag behavior, including
baseline metrics during mid-drag content growth, remains unchanged. The source gate seals the state
graph and exact production-reference inventory. Strict mode still rejects exactly the same four
declared debts, so this evidence does not claim U9 completion.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `scrollbar_state_paint_cache_replay_preserves_drag_and_joins_current_cache_membership` before and after the replay fix | Red: missing `KernelStateMembership::Scrollbar`; green: 1/1 | Review-found paint-cache replay eviction is locked as an exact membership and active-drag continuity contract |
| `cargo nextest run -p fret-ui --lib scrollbar_state_ --no-fail-fast` | Pass: 4/4 | Eviction, non-resurrection, generic-map exclusion, view/paint-cache replay, and retained-membership filtering are executable contracts |
| `cargo nextest run -p fret-ui --lib -E 'test(/scroll/)' --no-fail-fast` | Pass: 177/177 | Existing scroll, scrollbar drag, layout, paint, cache, retained, and virtual-list behavior remains green |
| `cargo nextest run -p fret-ui --lib --no-fail-fast` | Pass: 1,315/1,315 | The fourth concrete store does not regress other `fret-ui` library mechanisms |
| `cargo clippy -p fret-ui --all-targets -- -D warnings` | Pass | The affected crate and tests remain warning-free under strict Clippy |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 105/105 | Migrated-state policy, sealed recursion, aliases, inferred factories, macro wrappers, and stale inventories remain covered |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 exact fields, 2 field debts, 16 owners, 2 coverage debts, 4 migrated element states, and 26 removed identifiers across 6,870 production Rust files | `ScrollbarState` is the fourth source-gated concrete family and adds no undeclared retained-code debt |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 4 violations | Only both generic maps and incomplete `WindowElementState`/`Node` owner coverage remain |
| `python3 tools/check_layering.py` | Pass: 104 package roles | The specialized state path remains inside the `fret-ui` mechanism boundary |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | Making `ScrollbarState` crate-private shrinks rather than expands the frozen public surface |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 563d6ece00e03fe69201e544cfe82af763a82299 --print-contract-digest` | Pass: digest `e6990ccf8ccb7a79caf3a1a1f8a6f54dc4f0515d9bbd5e8c670e8fb44e4d71b6` | The protected mechanism inventory and contract digest are unchanged |
| `python3 tools/check_workstream_catalog.py` and `python3 tools/check_adr_supersession.py` | Pass | Current workstream metadata and frozen ADR ownership graph remain coherent |
| `cargo fmt --all -- --check`, `jq empty docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json`, and `git diff --check` | Pass | Rust formatting, workstream JSON syntax, and patch whitespace are clean |

## U9 Pressable gesture ownership evidence (partial checkpoint 2026-07-27)

U9 remains open. This slice removes `PressablePressTracking`, a private down-to-up transaction that
was retained in the generic `Any` element-state maps. Pressable now records and consumes the same
Window-scoped `PointerGestureLedger` used for pointer classification. Its code-free snapshot adds
the owner-space down position needed for the default two-pixel activation tolerance, while exact
pointer, button, and mounted-node ownership continues to govern cache replay, topology pruning, and
terminal cleanup. Same-kind cache hits retain the transaction. A direct PointerRegion/Pressable
transition or element rebind cancels the old snapshot and capture; leaving Pressable additionally
clears its exact Window pressed target.

The new regression was deliberately run against the old implementation first. Two ordinary
render/layout frames between pointer down and pointer up erased the generic state, so the assertion
that pointer-up preserved the down-time Pressable classification failed. After migration, the same
journey preserves both the payload classification and default activation. The source-retention
manifest retains `PressablePressTracking` as a tombstone. A new semantic boundary also rejects a
renamed transaction carrier through direct or aliased generic element-state access, while preserving
the legitimate `PressableActionHooks` store. Strict retention still reports the same four declared
`WindowElementState`/`Node` debts, so this checkpoint does not claim U9 completion.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --lib pressable_pointer_up_snapshot_survives_multiple_rendered_frames --no-fail-fast` against the old generic-state implementation | Expected fail: 1/1 at the down-classification assertion after two rendered frames | The test distinguishes transient frame state from a real pointer transaction |
| Direct kind-transition regression against the boolean owner-presence implementation | Expected fail: old snapshot count remained `Some(1)` after the retained node changed kind | A boolean cannot distinguish PointerRegion ownership from Pressable ownership |
| Direct kind-transition regression after snapshot-only cleanup | Expected fail: leaving Pressable retained its global pressed target | The transaction proof covers snapshot, capture, and pressed state rather than only one carrier |
| `cargo nextest run -p fret-ui --lib -E 'test(pointer_down_snapshot_resets_across_direct_gesture_owner_kind_transition) \| test(pressable_pointer_up_snapshot_survives_multiple_rendered_frames)'` | Pass: 2/2 | Two rendered frames preserve a 1px activation and reject 3px movement; both direct kind-transition directions cancel the prior full transaction on one retained node |
| `cargo nextest run -p fret-ui --lib --no-fail-fast` | Pass: 1,317/1,317 | The ledger and owner-kind migration does not regress other `fret-ui` library mechanisms |
| `cargo clippy -p fret-ui --all-targets -- -D warnings` | Pass | Production and test targets remain warning-free |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 108/108 | Direct carrier rename, aliased accessor, and allowed-hook positive policy cases are covered |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 exact fields, 2 field debts, 16 owners, 2 coverage debts, 4 migrated element states, 1 generic element-state boundary, and 27 removed identifiers across 6,870 production Rust files | Pressable generic state can resolve only to `PressableActionHooks`; `PressablePressTracking` also cannot return |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 4 violations | The two declared field debts and two declared owner-coverage debts are unchanged |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 563d6ece00e03fe69201e544cfe82af763a82299 --print-contract-digest` | Pass: 1,018 protected tests, digest `37888ee6283a82d24eafe427ffebd8bfba390afa6cdaf015905802fd31907edf` | Two additive protected tests and sixteen generated assertion fingerprints are bound by ADR 0342 |

## U9 TouchPan gesture ownership evidence (partial checkpoint 2026-07-27)

U9 remains open. This slice removes `TouchPanScrollTracking`, a private Scroll/VirtualList gesture
transaction retained in the generic `Any` element-state maps. Both element kinds now own an explicit
Window pointer-gesture ledger entry containing only code-free coordinates and booleans. The ledger
preserves exact pointer, left-button, and mounted-node ownership across ordinary rendered frames;
same-kind remounts preserve an active transaction, while direct Scroll/VirtualList transitions,
terminal events, topology pruning, element rebind, and Window rebind cancel it.

The regression was first run against the old generic-state implementation. Two complete
render/layout frames between touch Down and Move erased the state, leaving the parent scroll offset
at zero. After migration, the same journey crosses both frames, passes the six-pixel threshold,
uses the previous move position for its delta, steals pointer capture from the Pressable, and clears
the Pressable state. A dedicated VirtualList journey also survives two intervening frames, advances
the offset and visible range, preserves capture through the following render, and clears both
capture and the ledger on Cancel. Existing axis-mismatch journeys remain green. The retention
manifest keeps the deleted identifier as a tombstone; a second semantic boundary rejects direct or
aliased generic element-state access anywhere in scroll dispatch; and an exact production-wide
accessor-reference inventory prevents moving that access into an unlisted sibling helper. Strict
retention still reports the same four
declared `WindowElementState`/`Node` debts, so this checkpoint does not claim U9 completion.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui touch_pan_scroll_steals_capture_from_pressable_and_clears_pressed_state` against the old generic-state implementation | Expected fail: 1/1 with scroll offset `0.0` after two rendered frames | The test distinguishes an active pointer transaction from two-frame element state |
| `cargo nextest run -p fret-ui touch_pan_` | Pass: 8/8 | Cross-frame Scroll and VirtualList behavior, axis mismatch, live target resolution, threshold/delta, capture cleanup, and direct owner-kind cancellation remain coherent |
| `cargo nextest run -p fret-ui --lib --no-fail-fast` | Pass: 1,320/1,320 | The typed transaction ledger does not regress other `fret-ui` library mechanisms |
| `cargo clippy -p fret-ui --all-targets -- -D warnings` | Pass | Production and test targets remain warning-free |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 116/116 | Fully forbidden boundaries reject direct, aliased, parenthesized, and function-item access; the global inventory rejects sibling-helper extraction; and forbidden boundaries add no null type key |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 exact fields, 2 field debts, 16 owners, 2 coverage debts, 4 migrated element states, 2 generic element-state boundaries with exact global access inventory, and 28 removed identifiers across 6,870 production Rust files | Scroll dispatch and unlisted helpers cannot retain generic element state; `TouchPanScrollTracking` cannot return |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 4 violations | The two declared field debts and two declared owner-coverage debts are unchanged |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref cf3f71f0df074b87471a611505245ea868af993d --print-contract-digest` | Pass: 1,021 protected tests, digest `4c9a4651a8b10cb4cbed7e8c0cf5be1bdd86577fa8e19b51426525e2635a6c25` | The two low-level gesture-ledger tests, cross-frame VirtualList journey, and generated assertion fingerprints are additive |

## U9 Window retained-owner closure evidence (partial checkpoint 2026-07-27)

U9 remains open. This slice closes the `WindowElementState` owner inventory without hiding its two
remaining typed-`Any` fields. Every one of its 76 fields is now assigned to either recursive
code-free analysis or an exact temporary debt. Borrowed references are forbidden throughout retained
type graphs, so the identity-diagnostic overwrite and duplicate-key records copy their source
filenames into `Arc<str>` at the retention boundary. Exact standard `Mutex` and `AtomicUsize`
spellings join the closed-value registry, while recursive generic analysis still rejects a callback
inside a trusted container. Standard `Cow` remains forbidden through exact, renamed, glob, and
qualified paths. The checker resolves imports per retained item and lexical scope, so a function or
sibling module cannot lend standard-library provenance to another type; valid inline-module imports
and aliased `Drop` implementations retain their own scope.

Follow-up validation then proved four more scope-resolution cases against the pre-fix checker:
an inner glob could not shadow an outer explicit import, a scoped glob could hide the true `Drop`
target, a block-local generic-state accessor alias escaped its boundary, and an unrelated block-local
`std` declaration polluted a retained owner. Final guard review also proved that a locally aliased or
cross-module re-exported `Drop` trait could hide destructor glue. The resolver now walks lexical
layers from inner to outer, gives declarations and explicit imports precedence within one layer,
resolves that layer's
globs before consulting an outer layer, and carries the same scope into retained-type, `Drop`,
migrated-state, and generic-state reference analysis; `Drop` is identified by resolved trait
identity rather than its local spelling. Inline modules expose their actual nominal
surface rather than degrading every local glob to terminal-name guessing.

The borrowed-reference regression was first run against the previous analyzer and failed because
`&'static str` produced no violation. After the rule and ownership conversion, the full policy suite
passes. Normal production policy reports complete `WindowElementState` coverage; strict mode now
fails on exactly the two declared fields and incomplete `Node` coverage. This is a debt reduction,
not U9 completion. Structured review then exposed two silent-pass holes and one missing ownership
regression: file-wide import aggregation, `Cow` borrowing, and the root-overwrite diagnostics path.
All three are closed; an independently validated nested-owner concern was rejected because nested
owners are separately analyzed and globally debt-accounted.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `python3 tools/test_check_code_retention_zones.py RetentionZoneAnalysisTests.test_retained_borrowed_reference_is_rejected` against the previous analyzer | Expected fail: 1/1 because no violation was reported | The test proves that a static borrow is still a cross-frame pointer and must not count as code-free data |
| Block-local `Mutex` provenance and standard `Cow` fixtures against the pre-review analyzer | Expected fail: both were silently accepted | The review reproductions prove the import-provenance and borrowing holes before their fixes |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 136/136 | Borrowed references and standard `Cow` paths fail; exact standard sync paths pass; nearest lexical imports and globs follow Rust shadowing order without crossing module/block boundaries; `Mutex<Box<dyn Fn()>>` still fails through recursive generic analysis; scoped target aliases, local/cross-module `Drop` trait aliases, unresolved-glob fail-closed behavior, and non-`src` Rust entrypoints remain covered |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 exact fields, 2 field debts, 16 owners, 1 coverage debt, 4 migrated element states, 2 generic boundaries, and 28 removed identifiers across 6,870 production Rust files | All 76 `WindowElementState` fields are classified; only `Node` retains owner-coverage debt |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 3 violations | Only `WindowElementState.rendered_state`, `WindowElementState.next_state`, and incomplete `Node` coverage remain |
| `cargo nextest run -p fret-ui --features diagnostics identity_diagnostics_record_` | Pass: 2/2 | Owned filename data preserves runtime overwrite and duplicate-key callsite diagnostics |
| `cargo nextest run -p fret-imui --features diagnostics identity_diagnostics_record_imui_` | Pass: 2/2 | The immediate-mode diagnostics consumer accepts the owned record contract |
| `cargo nextest run -p fret-ui --lib --features diagnostics diagnostics_snapshot_records_owned_source_for_non_strict_root_overwrite` | Pass: 1/1 | The real runtime snapshot owns the overwrite source after both snapshot and runtime are dropped |
| `cargo nextest run -p fret-ui --lib --features diagnostics --no-fail-fast` | Pass: 1,329/1,329 | The diagnostics ownership change and root-overwrite regression do not regress the full mechanism library |
| `cargo clippy -p fret-ui --all-targets --features diagnostics -- -D warnings` | Pass | The core diagnostics-enabled crate remains warning-free |
| `cargo clippy -p fret-imui --all-targets --features diagnostics -- -D warnings` | Pass | The downstream diagnostics consumer remains warning-free |
| `python3 tools/check_layering.py` | Pass: 104 package roles | The ownership conversion stays inside the existing mechanism and ecosystem boundaries |
| `python3 tools/check_surface_policy.py --compare-ref 7e5944bc8e165f21561de639adb0af574135404f` | Pass | The diagnostics-only ownership correction does not expand the frozen authoring surface |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 7e5944bc8e165f21561de639adb0af574135404f --print-contract-digest` | Pass: digest `4c9a4651a8b10cb4cbed7e8c0cf5be1bdd86577fa8e19b51426525e2635a6c25` | The protected mechanism inventory and digest are unchanged |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Pass: report generated; `crates/fret-ui/src/elements/runtime.rs` is 6,231 lines | The existing owner runtime remains an explicit U9 decomposition target rather than an untracked module-size regression |
| `python3 tools/check_workstream_catalog.py` and `python3 tools/check_adr_supersession.py` | Pass | Workstream metadata and frozen ADR ownership remain coherent |
| `cargo fmt --all -- --check`, `jq empty docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json`, and `git diff --check` | Pass | Rust formatting, workstream JSON syntax, and patch whitespace are clean |

## U9 Scroll auxiliary-state closure evidence (partial checkpoint 2026-07-28)

U9 remains open. This slice removes three code-free but generically retained scroll state kinds.
The measure probe cache, layout probe cache, last authoritative extent, and deferred-probe state now
belong to the private sealed `ScrollState` graph in `scroll/state.rs`. One
`KernelStateMembership::Scroll` renews that graph through accepted view-cache and retained-subtree
replay; per-frame probe entries still expire by exact `FrameId`. The old measure/layout/deferred
state and key identifiers are removed and tombstoned rather than preserved as aliases.

The lifecycle proof was run before the new state API existed and failed to compile on the missing
sealed key, deferral DTO, and cache methods. After migration, it proves that one accepted cache
membership preserves the last authoritative extent and deferral state, clears stale per-frame probe
entries, and leaves both generic maps empty. Direct cache regressions additionally freeze complete
layout-key identity, duplicate replacement, the eight-entry per-frame bound, and the rule that a
cache hit becomes the next frame's authoritative extent seed. The complete scroll-named behavior
suite remains green.
The exact policy count increases only because the six deleted names become tombstones and the new
private Rust module joins the scanned corpus; the two typed-`Any` field debts and `Node` coverage debt
remain unchanged.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui --lib scroll_probe_state_replays_through_one_sealed_scroll_membership` before implementation | Expected compile failure: 12 missing type/method errors | The test names the intended sealed owner API before production code exists |
| `cargo check -p fret-ui --lib` | Pass | The private `scroll/state.rs` boundary and crate-only re-exports type-check |
| `cargo nextest run -p fret-ui --lib -E 'test(cache_keys_encode_the_complete_layout_identity) \| test(probe_caches_replace_duplicates_and_evict_the_oldest_ninth_key) \| test(layout_cache_hit_becomes_the_next_frame_extent_seed) \| test(scroll_probe_state_replays_through_one_sealed_scroll_membership) \| test(authoritative_extent_commit_clears_deferred_probe_state)'` | Pass: 5/5 | Complete key identity, bounded replacement, next-frame extent seeding, cache replay, per-frame expiry, generic-map exclusion, and authoritative deferral cleanup are executable contracts |
| `cargo nextest run -p fret-ui --lib -E 'test(scroll_deferred_invalidation_uses_intrinsic_cache_seed_before_measure) \| test(scroll_authoritative_observation_same_extent_clears_deferred_invalidation_pending_state)'` | Pass: 2/2 | The production cache-key constructor preserves both frozen deferred-invalidation oracles |
| `cargo nextest run -p fret-ui --lib -E 'test(/scroll/)' --no-fail-fast` | Pass: 181/181 | Scroll measurement, layout, cache, wheel, drag, accessibility, and VirtualList behavior remains green |
| `cargo nextest run -p fret-ui --lib --no-fail-fast` | Pass: 1,324/1,324 | The complete `fret-ui` library behavior corpus remains green after the sealed-owner consolidation |
| `cargo clippy -p fret-ui --all-targets -- -D warnings` | Pass | Production and test targets remain warning-free |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 136/136 | The retention analyzer's parser, resolver, ownership, and bypass regressions remain green |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 fields, 2 field debts, 16 owners, 1 coverage debt, 4 migrated states, 2 generic boundaries, 34 removed identifiers, 6,871 Rust files | The auxiliary states are code-free members of the sealed Scroll graph and cannot return through legacy generic access |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 3 violations | Only `rendered_state`, `next_state`, and incomplete `Node` coverage remain |
| `python3 tools/check_layering.py` | Pass: 104 package roles | The private Scroll owner adds no cross-crate dependency edge |
| `python3 tools/check_surface_policy.py --compare-ref 2307534629` | Pass | The checkpoint does not expand the frozen public authoring surface |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 2307534629 --print-contract-digest` | Pass: digest `4c9a4651a8b10cb4cbed7e8c0cf5be1bdd86577fa8e19b51426525e2635a6c25` | The protected mechanism inventory and oracle contract remain unchanged |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Pass: report generated; `crates/fret-ui/src/elements/runtime.rs` is 6,308 lines | The remaining owner runtime is still an explicit U9 decomposition target |
| `python3 tools/check_workstream_catalog.py` and `python3 tools/check_adr_supersession.py` | Pass | Workstream metadata and frozen ADR ownership remain coherent |
| `cargo fmt --all -- --check`, `jq empty docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json`, and `git diff --check` | Pass | Rust formatting, workstream JSON syntax, and patch whitespace are clean |

## U9 Layer-interaction dispatch-receipt evidence (partial checkpoint 2026-07-28)

U9 remains open. This slice removes the retained `LayerInteractionLastRequest` mailbox instead of
renaming or relocating it. Preview dispatch now returns an exact-start, stack-local
`DefaultActionSet`; the mouse and delayed-touch outside-press callers consume
`DefaultAction::ClearFocusOnOutsidePress` before applying their caller-owned focus-clear default.
Ancestor observers cannot contribute to the receipt, Escape retains no unused result, and the
public observer context gains no general prevent-default capability. `DefaultAction` is
non-exhaustive so future mechanism-owned defaults do not force exhaustive downstream matches.

The strengthened mouse regression failed against the retained implementation because the old
handshake added another generic element-state entry. Review then added delayed-touch, exact-start,
and Escape retention oracles. The first Escape count assertion exposed two legitimate lazy
`KeyActionHooks` entries (`3 -> 5`), so the final test explicitly prepares those permitted hooks
before proving that Escape itself adds nothing. This distinguishes removal of the mailbox from
unrelated lazy authoring state instead of weakening the assertion.

The production generic-state access inventory changed only by deleting the six mailbox accesses;
no production access was added. Its audited digest is
`9fb664110b5d96deef8c4b9f68de23878a4186ee5a139e65894a8dd0a2bbd823`. The removed identifier is
tombstoned, raising that inventory to thirty-five. The frozen legacy allowance shrinks from 37,928
to 37,927 callsites and a second preview is unchanged. The two typed-`Any` fields and incomplete
`Node` owner remain the exact three strict-mode failures, so this checkpoint does not claim complete
retained-state closure.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| Strengthened mouse generic-state assertion against the retained mailbox implementation | Expected fail: the outside-press handshake added a generic element-state entry | The regression distinguishes a same-dispatch stack receipt from retained typed state |
| Escape generic-state assertion before permitted key-hook preparation | Expected fail: entry count `3 -> 5` | The final test prewarms the two legitimate `KeyActionHooks` entries and keeps the mailbox-removal oracle exact |
| `cargo nextest run -p fret-ui -E 'test(/layer_interaction/) \| test(outside_press_observer_is_delayed_for_touch_until_pointer_up) \| test(outside_press_observer_is_canceled_for_touch_drags)' --no-fail-fast` | Pass: 16/16 | Mouse and delayed-touch focus behavior, exact-start isolation, Escape retention, click-through, root recreation, and topology paths remain coherent |
| `cargo clippy -p fret-runtime -p fret-ui --lib --all-features -- -D warnings` | Pass | The runtime action contract and UI mechanism remain warning-free |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 136/136 | Parser, resolver, owner, tombstone, and bypass regressions remain green |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 fields, 2 field debts, 16 owners, 1 coverage debt, 4 migrated states, 2 generic boundaries, 35 removed identifiers, and 6,871 Rust files | The mailbox is absent and the audited generic-access inventory matches production |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 3 violations | Only `WindowElementState.next_state`, `WindowElementState.rendered_state`, and incomplete `Node` coverage remain |
| `python3 tools/test_generate_vnext_mechanism_oracles.py` | Pass: 9/9 | Generator preview/write equivalence and manifest integrity remain protected |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 8114c932cb49 --print-contract-digest` | Pass: 1,023 protected tests, digest `00c4f4d8a99df3cc298d60af30ff22e4dad276251073d2d6824185772af2daca` | The two new regressions are additive and every prior assertion remains protected |
| `python3 tools/check_layering.py` | Pass: 104 package roles | The receipt stays within existing runtime/UI ownership boundaries |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | The frozen public authoring surface does not expand |
| `python3 tools/vnext/shrink_legacy_surface_checkpoint.py` | Pass: unchanged after the 37,928 to 37,927 reduction | No allowance or fingerprint was expanded or replaced |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Pass: report generated; `crates/fret-ui/src/elements/runtime.rs` is 6,313 lines | The remaining owner runtime stays visible as a U9 decomposition target |
| `ce-simplify-code` | Pass after one applied quality fix | A layer-specific boolean was replaced by the reusable `DefaultActionSet` mechanism; reuse and efficiency reviewers found no additional issue |
| `ce-code-review` with seven Codex reviewers | Ready with fixes: four P2 findings applied; one transient P1 baseline report withdrawn after the official checker passed; no actionable finding remains | Delayed touch, exact-start isolation, Escape retention, public-boundary documentation, and non-exhaustive evolution are covered; Codex-only review follows repository policy |
| `python3 tools/check_workstream_catalog.py`, `python3 tools/check_adr_supersession.py`, and `jq empty docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json` | Pass | Workstream metadata, ADR ownership, and JSON syntax remain coherent |
| `cargo fmt --all -- --check` and `git diff --check` | Pass | Rust formatting and patch whitespace are clean |

## U9 production-behavior quarantine evidence (partial checkpoint 2026-07-29)

U9 remains open. This slice deletes production retained behavior polymorphism rather than renaming
it. `NodeKernel::Element` stores concrete `ElementKernelState`, and all shipping phase operations
are inherent methods on concrete kernel types. `TestNodeBehavior` and its trait-object branch are
compiled only under `cfg(test)`, preserving focused mechanism probes without allowing user code,
vtable, or trait-owned cleanup into the production Node graph. The checker recursively classifies
all 26 `Node` fields and the complete `ElementKernelState` data graph, reducing owner-coverage debt
from one to zero.

The zero-consumer `ResizableSplit` source, tests, and log setting are deleted. Runtime command
routing now uses `CommandScope::FocusedNode`, which states the existing focus-rooted bubbling
semantics and removes the final legitimate production use of the old core noun. The retention
tombstones therefore forbid exact production reintroduction of `Widget`, `ElementHostWidget`,
`ResizableSplit`, `resizable_split`, and `resizable_split_log`. Diagnostics emit
`"focused_node"` for the renamed scope and report `ElementKernelState` for the concrete retained
type.

At this checkpoint, `ElementKernelState` remained a universal retained dispatcher and
`dispatch_node_kernel!` still forwarded each phase to it. Static exhaustive
`ElementRecord` matching, the record/local/products split, code-free release batches, both
element-local typed-state maps, and the complete Window product remain explicit follow-up work.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo check -p fret-runtime -p fret-ui --all-targets` | Pass | The renamed command scope, concrete production phase methods, and test-only behavior adapters type-check together |
| `cargo nextest run -p fret-runtime -p fret-ui --no-fail-fast` | Pass: 1,907/1,907 | Runtime ownership plus every UI lifecycle, panic-restoration, input, layout, paint, text, cache, publication, and stack-safety test remains green |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 140/140 | Removed-symbol masking, owner recursion, lexical resolution, and policy-failure tests remain green |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 fields, 2 field debts, 16 owners, 0 coverage debts, 4 migrated states, 2 generic boundaries, 40 removed identifiers, and 6,869 Rust files | Production dynamic behavior and the former Node coverage debt are absent; only `WindowElementState.next_state` and `rendered_state` remain exact debts |
| `python3 tools/vnext/shrink_legacy_surface_checkpoint.py`, then `--write`, then preview again | Pass: 8 rows and 46 callsites removed; 37,927 to 37,881; final preview unchanged | The production behavior deletion and ID-only test probes shrink the frozen migration allowance without replacement or expansion |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | The broader U8/U9 branch continues to reduce the frozen public and legacy surface |
| `python3 tools/test_vnext_mechanism_rust_tests.py` | Pass: 6/6 | Source-offset and normalized full-body fingerprint coverage remains green |
| `python3 tools/test_generate_vnext_mechanism_oracles.py` | Pass: 9/9 | Generator preview/write equivalence and manifest integrity remain protected |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 7468e877ab --print-contract-digest` | Pass: 1,030 protected tests above the 995-test minimum; digest `2c73b6f39ce002bf78a0a00978e764dd1a65f330cc435aab6ded4c8d236f090d` | ADR 0342 binds exactly 229 renamed full-body fingerprints; no test, assertion fingerprint, fixture, or threshold is removed |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 7468e877ab --verify-compiled-inventory --print-contract-digest` | Pass: compiled inventory and digest `2c73b6f39ce002bf78a0a00978e764dd1a65f330cc435aab6ded4c8d236f090d` | Every protected mechanism test is present in its compiled test binary after the test-only behavior migration |
| `cargo check --workspace --all-targets` and `cargo clippy --workspace --all-targets -- -D warnings` | Pass | The production trait deletion, concrete dispatch, renamed command scope, every ecosystem consumer, and all targets type-check and are warning-free |
| `cargo nextest run -p fret-diag-protocol -p fret-diag -p fret-bootstrap --no-fail-fast`, then `cargo nextest run -p fret-diag-protocol -E 'binary(script_json_roundtrip)' --no-fail-fast` after updating the live scripts | Pass: 1,230/1,230 and 241/241 | Focused-node command diagnostics remain compatible with protocol, artifact, script, bootstrap, and every registered JSON roundtrip consumer |
| `cargo nextest run -p fret-ui --lib -E 'test(/text_input/) or test(/text_area/)' --no-fail-fast` | Pass: 107/107 | IME, accessibility, UTF-16, focus, resource cleanup, and text mutation behavior remain intact after the test-only adapter split |
| `python3 tools/test_vnext_authoring.py`, `python3 tools/test_vnext_author_scorecard.py`, and `python3 tools/check_vnext_author_scorecard.py` | Pass: 8/8 authoring fixtures, 10/10 scorecard tests, and 3 cold-author cases | The public `fret` entry point still compiles the frozen U8 corpus without unexplained ceremony over pinned GPUI evidence |
| `python3 tools/test_vnext_facade_authoring.py` | Pass | Facade-only downstream authoring remains valid |
| `python3 tools/test_check_execution_surface.py` and `python3 tools/check_execution_surface.py` | Pass: 3/3 | Execution-boundary contracts remain intact |
| `python3 tools/check_vnext_ui_boundary.py` and `python3 -m unittest tools.test_vnext_ui_boundary_downstream -v` | Pass | Concrete UI services remain current, while retired `UiActionHost` and `UiHost` imports fail as intended |
| `python3 tools/test_check_diag_scripts_registry.py` and `python3 tools/check_diag_scripts_registry.py` | Pass: 39/39 | Nine live `handled_by_scope` expectations now use the published `"focused_node"` value and the registry remains current |
| `python3 tools/check_layering.py`, `python3 tools/check_vnext_topology.py`, and `python3 tools/check_consumption_profiles.py` | Pass: 104 roles, 105 packages, all declared consumption profiles | The concrete node kernel and command-scope migration stay within declared package boundaries |
| `python3 tools/test_shadcn_component_harness_matrix.py` and `jq empty tools/parity-discovery/manifests/shadcn_parity_coverage_v2.json` | Pass: 2/2 | Current parity coverage no longer points at the deleted `ResizableSplit` source path |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Pass: `crates/fret-ui/src/elements/runtime.rs` is 6,348 lines | The remaining universal state owner is explicitly visible as the next U9 decomposition target |
| `cargo check --offline` for the three affected fixture manifests, then their locked authoring/UI-boundary gates | Pass | Each fixture lock removes only the deleted direct `fret-ui -> virtualizer` edge; offline locked reproducibility remains enforced |
| Focused diff review | Pass after one applied P1 fix | The review found and corrected stale live diagnostic expectations; active layout/parity guidance no longer names deleted `ResizableSplit` paths |
| `cargo fmt` | Pass | Rust sources are formatted after the production/test behavior split and command-scope migration |

## U9 exhaustive NodeKernel phase-routing evidence (partial checkpoint 2026-07-29)

U9 remains open. This follow-up removes the universal forwarding macro at the sealed node boundary.
Each of the 41 `NodeKernel` lifecycle methods now spells an exhaustive match over
`NodeKernel::Element` and the `cfg(test)`-only `NodeKernel::TestBehavior`; none uses a wildcard arm.
The compiler therefore exposes every phase that a future production variant must implement. The
retention policy separately tombstones `dispatch_node_kernel` and rejects `_ =>` in the kernel
owner, preventing a later macro or wildcard fallback from erasing that review point.

This does not yet implement ADR 0342's final static phase topology. Every production arm still
delegates to one `ElementKernelState`, whose inherent methods recover and match the current
`ElementInstance`. The next structural slice must make retained record, local state, and phase
products distinct owners and dispatch exhaustively by sealed `ElementRecord` kind.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `python3 tools/check_code_retention_zones.py` after adding the tombstone and before deleting the macro | Expected fail: exactly 42 violations | The red phase names one macro definition and all 41 forwarding calls; no unrelated retention finding is hidden |
| `cargo check -p fret-ui --all-targets` | Pass | Production single-variant and test dual-variant builds both satisfy every explicit match |
| `cargo clippy -p fret-ui --all-targets -- -D warnings` | Pass | Exhaustive production routing adds no lint or ownership workaround |
| `cargo nextest run -p fret-ui --lib --no-fail-fast` | Pass: 1,330/1,330 | Input, command, accessibility, layout, prepaint, paint, semantics, text, cache, panic-restoration, and stack-safety behavior remains unchanged |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 140/140 | Removed-symbol and token-sequence policy behavior remains covered |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 fields, 2 field debts, 16 owners, 0 coverage debts, 4 migrated states, 2 generic boundaries, 41 removed identifiers, and 6,869 Rust files | The forwarding macro is absent; the only retained debts remain `WindowElementState.next_state` and `rendered_state` |
| `python3 tools/test_vnext_mechanism_rust_tests.py` and `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 7468e877ab --print-contract-digest` | Pass: 6/6; digest remains `2c73b6f39ce002bf78a0a00978e764dd1a65f330cc435aab6ded4c8d236f090d` | Production-only routing changes do not alter or weaken the protected behavior corpus |
| `python3 tools/vnext/shrink_legacy_surface_checkpoint.py` and `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass: allowance unchanged; surface gate passes | The private kernel routing change neither expands legacy callsites nor public responsibility |
| `python3 tools/check_workstream_catalog.py`, `python3 tools/check_adr_supersession.py`, `python3 tools/check_layering.py`, and `jq empty docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json` | Pass: 544 workstream directories, 47 standalone docs, 104 package roles, valid JSON | Evidence, ADR ownership, package boundaries, and workstream metadata remain coherent |
| `cargo fmt --all -- --check` and `git diff --check` | Pass | Rust formatting and patch whitespace are clean |

## U9 retained kernel ownership split evidence (partial checkpoint 2026-07-29)

U9 remains open. This slice replaces the twenty-two flat fields of `ElementKernelState` with three
sealed owners: `KernelElementIdentity`, `KernelLocalState`, and `KernelPhaseProducts`. Stable element
identity is now structurally separate from concrete text/panel interaction state and from caches,
resource handles, transforms, and derived phase flags. All production phase paths access those
owners directly; no forwarding getter or compatibility field preserves the flat shape.

The retention policy promotes `ElementKernelState` to an exact retained owner, binds its field
inventory digest, and recursively analyzes all three fields. The full ledger therefore rises from
sixteen to seventeen retained owners while keeping 131 exact retained fields, the same two
`WindowElementState` typed-state debts, and zero owner-coverage debt. The generic element-state
reference digest changed only because the audited calls now sit beside nested owner paths; no
accessor call was added, removed, or rewritten.

This is not static phase dispatch. `KernelElementIdentity` intentionally contains only
`GlobalElementId` and is not named `ElementRecord`. Every `NodeKernel::Element` arm still delegates
to one universal inherent-method state that recovers and matches `ElementInstance`. Final sealed
record-kind routing, code-free release batches, remaining scan/index products, interaction epoch
snapshots, and the complete Window product remain explicit U9 work.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo check -p fret-ui --all-targets` after introducing the three owners but before migrating all accesses | Expected fail: 125 missing-flat-field errors | The new structure has no forwarding compatibility layer; every old `self`/`this` field access had to move to an explicit owner |
| `cargo check -p fret-ui --all-targets` | Pass | Production and test-only kernel paths type-check with the three owner blocks |
| `cargo clippy -p fret-ui --all-targets -- -D warnings` | Pass | The ownership split adds no accessor workaround or lint debt |
| `cargo nextest run -p fret-ui --lib --no-fail-fast` | Pass: 1,330/1,330 | Input, accessibility, layout, measure, prepaint, paint, semantics, text, cache, cleanup, and stack-safety behavior remains unchanged |
| `cargo nextest run -p fret-ui --lib -E 'test(/scroll/) or test(/scrollbar/)' --no-fail-fast` | Pass: 181/181 | The final local identity-copy simplification preserves scroll, scrollbar, virtual-list, selection, semantics, cache, and invalidation behavior |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 140/140 | Exact owner inventory, recursive type closure, aliases, and policy failure modes remain covered |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 fields, 2 field debts, 17 owners, 0 coverage debts, 4 migrated states, 2 generic boundaries, 41 removed identifiers, and 6,869 Rust files | The new outer owner is exact and recursively code-free; only `WindowElementState.next_state` and `rendered_state` remain declared debts |
| `python3 tools/test_vnext_mechanism_rust_tests.py` and `python3 tools/check_vnext_mechanism_baseline.py --compare-ref 7468e877ab --print-contract-digest` | Pass: 6/6; digest remains `2c73b6f39ce002bf78a0a00978e764dd1a65f330cc435aab6ded4c8d236f090d` | Production-only field ownership changes do not alter or weaken the protected behavior corpus |
| `python3 tools/vnext/shrink_legacy_surface_checkpoint.py` and `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass: allowance unchanged at 37,881; surface gate passes | The private split adds no legacy callsite or public responsibility |
| `python3 tools/check_layering.py`, `python3 tools/check_adr_supersession.py`, `python3 tools/check_workstream_catalog.py`, and `jq empty docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json` | Pass: 104 package roles, coherent ADR graph, 544 workstream directories, and valid JSON | The split remains inside `fret-ui` and its contract evidence is coherent |
| `cargo fmt --all -- --check` and `git diff --check` | Pass | Rust formatting and patch whitespace are clean after the ownership migration |

## U9 WindowFrame reverse-index evidence (partial checkpoint 2026-07-28)

U9 remains open. This slice replaces the unbounded element-identity lookups over
`WindowFrame.instances` with one authoritative `ElementRecordStore`. The store owns both the
mounted `NodeId -> ElementRecord` product and a `GlobalElementId -> NodeId candidates` reverse
index.
Insert, same-node replacement, and removal update both directions through the same private API;
duplicate identities fail closed instead of choosing an iteration-order winner. Mutable access is
limited to `ElementInstance`, so a caller cannot change `ElementRecord.element` behind the index.

Normal frame identity lookup now uses the reverse index. The retained virtual-list cache-hit path
may use the unique frame candidate only as a seed; it then calls the existing `UiTree` resolver to
validate current identity and live-layer attachment before touching retained state. This preserves
the current behavior while removing the full-frame fallback. It is not the ADR 0343 target:
retained row callbacks and post-prepaint mini reconciliation still exist, and authoritative
placement transaction membership, subtree scan closure, and code-free row construction remain
explicit U9 work.

The first focused run failed to compile on the intentionally missing `ElementRecordStore` and
`ElementRecordLookup`. The final five tests prove one-candidate resolution among 10,000 records,
same-identity replacement, same-node rebind cleanup, removal cleanup, and duplicate rejection. A
reusable token-sequence rule
was added to the existing retention checker. It scans production Rust after comments, literals, and
pure `cfg(test)` items are masked, so it rejects the deleted
`instances.iter()` traversal without brittle formatting or false-positive bait. Policy validation
and source scanning use the same Rust lexer, so accepted multi-character tokens remain enforceable.
Strict retention still reports exactly the two typed-state fields and incomplete `Node` owner
coverage.

The follow-up integration first failed on a missing test-only `NodeEntry` removal boundary, and the
detached-candidate probe then failed on the intentionally unextracted resolver. Review then proved
that removing both seeds before `render_root` was insufficient because topology synchronization
reindexed the live subtree before retained reconciliation. The final fixture therefore arms one
object-scoped test fault consumed after topology synchronization and immediately before production
seed resolution. It removes both the runtime `NodeEntry` and UiTree identity-index seed, proves the
current frame still finds the exact attached host without mutating UiTree's index, and observes the
production reconcile restoring `NodeEntry`. The paired unit probe keeps the node and frame candidate
alive after detachment and proves live-attachment validation rejects it.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| `cargo nextest run -p fret-ui element_record_store` before implementation | Expected compile failure: 9 missing-type errors | The tests name the intended store and lookup semantics before production code exists |
| `cargo nextest run -p fret-ui element_record_store --no-fail-fast` | Pass: 5/5 | A 10,000-record lookup visits one candidate; same-identity replacement, rebind, removal, and duplicate identities preserve fail-closed reverse-index invariants |
| Cache-hit fixture before test support and detached probe before resolver extraction | Expected compile failures: missing `test_remove_node_entry`, then 2 missing `resolve_retained_virtual_list_host_node` errors | The red phase requires the exact dual-seed and detached-candidate states rather than inferring them from separate suites |
| `cargo nextest run -p fret-ui -E 'test(retained_virtual_list_host_updates_window_without_rerendering_view_cache_root) or test(retained_virtual_list_frame_seed_rejects_a_detached_candidate)' --no-fail-fast` | Pass: 2/2 | A post-topology fault proves the frame candidate recovers a live cache-hit host only after both ordinary seeds are removed, remains read-only, restores `NodeEntry` through production reconciliation, and fails closed for a still-live detached node |
| `cargo nextest run -p fret-ui -E 'test(/retained_virtual_list/) or test(/element_record_store/)' --no-fail-fast` | Pass: 14/14 | Store invariants, viewport deferral, prefetch, reconciliation, keep-alive, mechanism fixtures, and the dual-seed authority boundary remain coherent together |
| `cargo nextest run -p fret-ui focus_repair` | Pass: 1/1 | A stale detached runtime seed still resolves to the indexed live frame node |
| `cargo nextest run -p fret-ui retained_virtual_list --no-fail-fast` | Pass: 9/9 | Cache-hit prefetch, retained reconciliation, keep-alive, viewport deferral, overlap behavior, and detached frame-seed rejection remain coherent |
| `cargo nextest run -p fret-ui --lib --no-fail-fast` | Pass: 1,332/1,332 | Every `fret-ui` library mechanism accepts the encapsulated record store and object-scoped test fault |
| `cargo clippy -p fret-ui --lib --all-features -- -D warnings` | Pass | Default and diagnostics store methods remain warning-free |
| `python3 tools/test_vnext_mechanism_rust_tests.py` | Pass: 6/6 | The shared Rust lexer preserves exact source offsets, and normalized whole-body fingerprints detect moving an unchanged assertion into dead control flow |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 140/140 | The token rule rejects every configured `instances.iter()` traversal, accepts and detects multi-character Rust tokens, fails closed on malformed policies, and ignores comments, literals, and pure test items |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 fields, 2 field debts, 16 owners, 1 coverage debt, 4 migrated states, 2 generic boundaries, 35 removed identifiers, and 6,872 Rust files | Production lowering contains no forbidden frame identity scan and the retained-state ledger is unchanged |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 3 violations | Only `WindowElementState.next_state`, `WindowElementState.rendered_state`, and incomplete `Node` coverage remain |
| `python3 tools/test_generate_vnext_mechanism_oracles.py` and `python3 tools/generate_vnext_mechanism_oracles.py --write` | Pass: 9/9; generated section refreshed | Preview/write equivalence remains protected; seven inline mount tests join the UI domain and every Rust oracle gains one domain-separated normalized whole-body fingerprint |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref HEAD --print-contract-digest` | Pass: 1,030 protected tests, digest `146ad9bdf41b5700b42a739c2c5ccf7c63192fb6f6803c08b8c9f03eed5e63e2` | Assertions remain individually visible while setup, ordering, and control-flow context are now part of the protected contract |
| `python3 tools/check_layering.py` | Pass: 104 package roles | The index stays inside the existing `fret-ui` mechanism owner |
| `python3 tools/check_surface_policy.py --compare-ref HEAD` | Pass | No public authoring noun or responsibility surface expands |
| `python3 tools/check_workstream_catalog.py`, `python3 tools/check_adr_supersession.py`, and `jq empty docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json` | Pass | Workstream metadata, ADR ownership, and JSON syntax remain coherent |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Pass: report generated; `crates/fret-ui/src/elements/runtime.rs` is 6,349 lines | The production owner remains unchanged; this checkpoint adds the object-scoped test fault while U9 runtime decomposition stays open |
| `ce-code-review` with four focused Codex reviewers plus an independent Codex validator | Ready after fixes: the real post-topology frame fallback, alive-but-detached rejection, normalized test-body contract, refreshed counts, and inline mount-test coverage are all executable; no actionable finding remains | Cross-model review was intentionally skipped under repository policy; the validator independently confirmed the production-path and dead-control-flow findings before the fixes |
| `cargo fmt --all -- --check` and `git diff --check` | Pass | Rust formatting and patch whitespace are clean |

## U9 retained element record spine evidence (partial checkpoint 2026-07-29)

U9 remains open. This slice separates the callback-capable current-frame `FrameElementRecord` from
the code-free retained `ElementRecord`. The retained record owns stable `GlobalElementId` and an
exhaustive `KernelElementKind`; one exhaustive lowering constructs the current `ElementInstance`
and retained kind without a second authoring-kind map. Node creation and reuse install the record
together with the indexed element projection. Same-identity kind replacement preserves binding
generation, while an identity rebind advances it and invalidates the prior stable handle.

Phase entry requires both current-frame identity and kind to match the retained record before it
recovers `ElementInstance`. A mismatch returns no phase instance in normal mode and panics in strict
mode. Installing a record on a non-element node or observing a split record/index projection aborts
the frame, so no caller can continue after partial topology mutation. This establishes the exact
identity/kind spine; it is not the final ADR 0342 record. Final style, semantics, handler, and
portable-product payloads, static record-kind phase dispatch, code-free release batches, remaining
scans, interaction epoch snapshots, and the complete Window product remain open.

The mechanism baseline adds two protected record regressions and refreshes twenty-two full-body
fingerprints whose helper names now distinguish frame records from retained records. No protected
test name, assertion fingerprint, fixture case, threshold, or minimum is removed. ADR 0342 binds
the transition from `2c73b6f39ce002bf78a0a00978e764dd1a65f330cc435aab6ded4c8d236f090d`
to `8ab1b0150e6dde7afc5a57e29107191c4e72adffa866aac88dcb5f91d3e88fb3`.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| Focused `cargo nextest run -p fret-ui` expression for the four retained-record regressions | Pass: 4/4 | Atomic node creation, same-identity kind replacement, identity rebind, non-element rejection, and frame/retained mismatch are executable |
| `cargo check -p fret-ui --all-targets` | Pass | The retained record, frame-store rename, and all production/test call sites type-check |
| `cargo nextest run -p fret-ui --lib --no-fail-fast` | Pass: 1,333/1,333 | The full input, accessibility, layout, measure, prepaint, paint, semantics, cache, cleanup, and stack-safety corpus accepts the record split |
| `cargo clippy -p fret-ui --all-targets -- -D warnings` | Pass | The new record and atomic update path add no warning or compatibility workaround |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 140/140 | Exact owner inventory, tombstones, recursive closure, and failure modes remain covered |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 fields, 2 field debts, 18 owners, 0 coverage debts, 4 migrated states, 2 generic boundaries, 45 removed identifiers, and 6,870 Rust files | `ElementRecord` and `ElementKernelState` are exact recursively code-free owners; only `WindowElementState.next_state` and `rendered_state` remain debts |
| `python3 tools/test_vnext_mechanism_rust_tests.py` and `python3 tools/test_generate_vnext_mechanism_oracles.py` | Pass: 6/6 and 9/9 | Rust test parsing and preview/write oracle generation remain protected |
| `python3 tools/generate_vnext_mechanism_oracles.py --write` and `python3 tools/check_vnext_mechanism_baseline.py --compare-ref e0aff0c434 --print-contract-digest` | Pass: 1,032 protected tests above the unchanged 995 minimum; digest `8ab1b0150e6dde7afc5a57e29107191c4e72adffa866aac88dcb5f91d3e88fb3` | Two tests are additive; ADR 0342 authorizes only the audited helper-name fingerprint refresh |
| `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass | The private record split adds no public authoring noun, legacy callsite, or responsibility |
| `python3 tools/check_layering.py`, `python3 tools/check_adr_supersession.py`, `python3 tools/check_workstream_catalog.py`, and `jq empty docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json` | Pass: 104 package roles, coherent ADR graph, 544 workstream directories, and valid JSON | The implementation, contract ownership, package boundaries, and workstream metadata remain coherent |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Pass: report generated; `crates/fret-ui/src/elements/runtime.rs` is 6,348 lines | The universal runtime owner remains explicit U9 decomposition debt |
| `ce-simplify-code` and `ce-code-review` over the complete slice | Ready after fix | Review moved record/index validation before retained-record mutation, added panic-after-state-preservation coverage, reduced phase lookup to cloning only `ElementInstance`, and verified all non-core Rust drift is symbol migration plus rustfmt |
| `cargo fmt --all -- --check` and `git diff --check` | Pass | Workspace Rust formatting and patch whitespace are clean after the review fix |

## U9 static command and platform-text routing evidence (partial checkpoint 2026-07-29)

U9 remains open. Command dispatch, command availability, and platform text input are the first
phase families to select behavior directly from the code-free retained `KernelElementKind`.
One exhaustive `KernelElementKind` capability table contains no wildcard arm and projects sealed
`KernelCommandRoute` and `KernelPlatformTextInputRoute` values, so every future element kind
requires an explicit capability decision. The command
phase obtains only route-selected typed props after retained and current-frame identity and kind
agree. Platform text input selects only the exact retained TextInput or TextArea local slot and
fails closed when that slot is absent. `TextInputRegion` query, edit, and post-paint snapshot paths
use the same validated retained/frame projection, so a stale Region frame cannot invoke old hooks
after a retained-kind change. The retention-policy source gate rejects the universal dispatcher in
either static module. A production-wide exact reference inventory additionally binds
`universal_element_instance`, `frame_element_record_for_node`, and
`with_frame_element_record_for_node`; resolved explicit aliases, local re-exports, and module-
qualified calls through those re-exports are included, so UFCS spelling or sibling-helper
extraction cannot silently bypass review.

The original red regression changed one retained node from TextInput to Spacer without another
layout and observed that the old layout-derived `KernelPhaseProducts::is_text_input` remained true.
The final implementation deletes that duplicate product and derives platform text-input capability
from retained kind. The permanent regression
`retained_kind_revokes_text_input_capability_after_kind_change` proves immediate revocation.
Command availability likewise selects the exact TextInput or TextArea local slot authorized by its
retained route. A same-node TextInput-to-TextArea-to-TextInput regression seeds both local slots and
proves that ordinary and composed edits, every platform query shape, and the Window snapshot reach
only the slot selected by the current retained kind. The same regression creates a retained/frame
kind mismatch and proves command availability and dispatch reject it without changing either model,
focus, or effects.
Another regression leaves a stale TextInputRegion frame behind a non-text retained record and
proves that query, both edit forms, and snapshot publication reject it before any old hook runs.

This checkpoint does not complete the final record payload or static phase conversion. Layout,
event/observer, accessibility, semantics, scroll, prepaint, measure, and paint still enter the
universal dispatcher. Final style, semantics, handler, and portable-product payloads, code-free
release batches, remaining scans and interaction snapshots, the two typed-state debts, and the
complete Window product remain explicit U9 work.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| Red run of `retained_kind_rejects_stale_text_input_phase_products_after_kind_change` before implementation | Expected fail | The stale layout product incorrectly kept TextInput capability after a retained `TextInput -> Spacer` transition |
| Review regression run of `cargo nextest run -p fret-ui --lib --no-fail-fast --status-level fail` | Expected fail: 1/1 at `publish_window_runtime_snapshots_refreshes_pending_shortcut_overlay_input_context` | The former fixture mixed a `TestBehavior` retained kernel with an unrelated mutable frame instance; replacing it with a dynamic test-kernel capability preserves the snapshot contract without restoring frame-first authority |
| Focused `cargo nextest run -p fret-ui --lib` expression for retained-kind revocation, retained/frame mismatch, command-hook focus, TextInput rebind/release, cross-kind local slots, and stale Region hooks | Pass: 6/6 | Static capability, exact typed projection, hook ordering, non-owning local-state lifetime, slot isolation, and Region revocation remain executable together |
| `cargo nextest run -p fret-ui --lib -E 'test(/command_hooks/) or test(/text_input/) or test(/text_area/) or test(/focus_scope/)' --no-fail-fast` | Pass: 125/125 | The affected command, platform text, IME, snapshot, and focus-scope behavior corpus accepts static routing |
| `cargo check -p fret-ui --all-targets` | Pass | Both new phase modules and all target-specific call sites type-check |
| `cargo nextest run -p fret-ui --lib --no-fail-fast --status-level fail` after the fixture correction | Pass: 1,336/1,336 | The complete UI mechanism corpus accepts capability revocation, typed frame projection, and authoritative test-kernel routing |
| `cargo clippy -p fret-ui --all-targets -- -D warnings` | Pass | The frame-local Region snapshot keeps its deliberate allocation-free large variant with a scoped rationale; no warning is suppressed outside that representation choice |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 145/145 | Direct dispatch movement, same-file aliases, bare imported re-exports, and both crate- and module-qualified calls through an already accepted re-export all drift the global inventory |
| `python3 tools/check_code_retention_zones.py` | Pass: 131 exact fields, 2 field debts, 18 owners, 0 coverage debts, 4 migrated states, 2 generic boundaries, 3 universal-dispatch identifiers, 45 removed identifiers, and 6,872 production Rust files | Static routes and all universal frame access references are source-gated; only `WindowElementState.next_state` and `rendered_state` remain debts |
| `python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail: exactly 2 violations | Strict mode rejects only `WindowElementState.next_state` and `rendered_state`; no hidden third debt entered with static routing |
| `python3 tools/test_vnext_mechanism_rust_tests.py` and `python3 tools/test_generate_vnext_mechanism_oracles.py` | Pass: 6/6 and 9/9 | Test discovery and preview/write oracle generation remain protected |
| `python3 tools/check_vnext_mechanism_baseline.py --compare-ref e0aff0c434 --print-contract-digest` and `--verify-compiled-inventory` | Pass: 1,034 protected tests; digest `0037d1375a84483f68a4ff3cfd191d8965dcda1a206a1d4fb4b6db7b41398bd2`; compiled inventory complete | The two new regressions are additive, the corrected test bodies are bound, and no protected assertion, fixture case, threshold, or minimum is weakened |
| `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Pass: report generated; `crates/fret-ui/src/elements/runtime.rs` remains visible at 6,348 lines | Direct counts are 969 lines for `host_widget.rs`, 439 for `command.rs`, and 367 for `platform_text_input.rs`; extraction does not hide the remaining universal owner |
| `cargo nextest run -p fret-ui --lib retained_kind_revokes_stale_text_input_region_platform_hooks_and_snapshot --no-fail-fast` and `python3 tools/check_surface_policy.py --compare-ref a48b4b16044c0465053315c10dc58c1e3c7e0077` | Pass: 1/1 and surface policy clean after one expected gate failure | Removing an unnecessary legacy `PlatformCapabilities` global from the new fixture preserves the regression without expanding the frozen five-callsite allowance |
| `python3 tools/check_layering.py`, `python3 tools/check_adr_supersession.py`, `python3 tools/check_workstream_catalog.py`, `python3 tools/check_vnext_topology.py`, and `jq empty docs/workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json` | Pass: 104 dependency roles, coherent ADR graph, 544 workstream directories, 105 topology packages, and valid JSON | Static routing remains inside the UI mechanism owner and the execution metadata stays coherent |
| `ce-simplify-code` and `ce-code-review` over the complete slice | Pass after fixes: all 3 final correctness/testing findings applied; no actionable finding remains | Qualified re-export calls now enter the inventory; the cross-kind regression covers all query shapes, composition, snapshot, and command mismatch. Project-standards review found no issue. Region projection hot-path cloning was removed; the shared immutable source-index optimization remains explicit U9 work rather than a narrow duplicate cache |
| `cargo fmt --all -- --check` and `git diff --check` | Pass | Rust formatting and patch whitespace are clean after the review fixes and documentation receipt |

## U9 immutable production-source index evidence (partial checkpoint 2026-07-29)

U9 remains open. This slice replaces repeated production-source traversal with one build-local,
deeply immutable snapshot. `check_repository` is the only normal/strict construction boundary;
every selected Rust source is validated, read, lexed, parsed, and indexed once. Drop discovery,
removed-symbol checks, migrated-state references, generic and universal access inventories,
boundary checks, forbidden token sequences, and module-surface resolution consume snapshot records
only. A pass cannot reopen a file, parse another copy, or combine an index with a different root.

The index deduplicates overlapping roots, precomputes stable root views, rejects nonliteral
configured path spellings, symlink traversal, and a file replaced during an open read, and keeps
source, syntax, delimiter, scope, and nested binding maps immutable. Exact snapshot membership also
closes a macOS-only false resolution where the Rust type `Effect` could be mistaken for the real
module file `effect.rs`; module discovery now has the same case-sensitive behavior on every host.

The original deterministic regression observed `(read, lex, parse) = (4, 3, 2)` for one production
source in both normal and strict mode. The final contract requires `(1, 1, 1)` in both modes and
asserts that no source I/O is possible after snapshot construction. Inventory digests and the
production ledger remain unchanged. The local wall-clock measurement is supporting evidence only:
the pre-index run took 315.46 seconds, while the final reviewed run took 249.95 seconds on the
same checkout. Correctness is bound by call counts and exact inventories rather than timing.

This checkpoint does not extract the stable migrated-state implementation or re-export resolver,
does not yet promote generic access to exact accessor-definition selectors, and does not close the
two typed-state debts or remaining static phase families.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| New per-file call-count regression against the previous checker | Expected fail in normal and strict modes: observed `(4, 3, 2)`, expected `(1, 1, 1)` | The old orchestrator reread and reparsed one production source across independent passes |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 153/153 | Single read/lex/parse, no post-build I/O even after disk mutation, deep immutability, stable ordering, root deduplication, build-local freshness, literal configured paths, exact-case membership, checkout-independent line endings, symlink and invalid-UTF-8 rejection, and replacement-during-read failure are executable |
| `/usr/bin/time -p python3 tools/check_code_retention_zones.py` | Pass in 249.95 seconds: 131 exact fields, 2 field debts, 18 owners, 0 coverage debts, 4 migrated states, 2 generic boundaries, 3 universal identifiers, 45 removed identifiers, and 6,872 Rust files | The source index preserves every production inventory and debt coordinate; the timing is auxiliary to the deterministic call-count gate |
| `/usr/bin/time -p python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail in 237.09 seconds: exactly 2 `temporary-debt-remains` violations | Strict mode rejects only `WindowElementState.next_state` and `WindowElementState.rendered_state`; it finds no hidden third debt |
| `ce-simplify-code` over the complete slice | Pass after fixes | Reuse, quality, and efficiency reviews removed duplicate path/root state, made nested syntax mappings immutable, precomputed root views, reused token line metadata, and closed the source-open replacement window |
| `ce-code-review` with four focused Codex reviewers plus an independent Codex validator | Pass after fixes: one merged P1 path-identity defect and one P2 test gap applied; the validator confirmed the P1 and its root/exact-path repair; no actionable finding remains | Correctness and maintainability independently reproduced wrong-case duplicate indexing; testing strengthened snapshot isolation against direct reads; project-standards found no issue. Cross-model review was intentionally skipped under repository policy |

## U9 definition-bound retention analyzer evidence (partial checkpoint 2026-07-29)

U9 remains open. This slice turns the stable source-index checkpoint into one-way analysis modules
and removes terminal accessor names as a policy identity boundary. `contracts.py` owns immutable
policy/result values; `rust_syntax.py` owns the parsed Rust model; `reference_resolver.py` owns
scope, alias, glob, and re-export resolution; `reference_scan.py` owns exact definition-bound
reference inventories; `retained_type_analysis.py` owns retained policy, Cargo trust, and Drop
classification; and `migrated_state.py` owns the one-way migrated-state rule. None imports the CLI
or accepts callback/service injection from it. `check_code_retention_zones.py` remains the policy
loader, composition root, compatibility re-export facade, and CLI.

The generic access contract binds nineteen production functions and methods; the universal
dispatch contract binds three. A source path, exact function item, Cargo package root, and one
canonical local Rust path form the policy coordinate. Direct paths, lexical aliases, local and
cross-module re-exports, function-namespace globs, explicit UFCS, simple local function-item aliases,
and fully classified methods resolve through the same index. Local alias taint follows casts,
borrows, and transitive bindings but does not confuse accessor call results or destructuring with a
function item. An unrelated same-named function, local boundary helper, or identical `crate::` path
in another package is excluded. Missing, duplicate, empty, or incorrectly owned definitions emit a
stale-accessor or policy error. Deprecated identifier-list fields are explicit policy errors.
Candidate-name closure is only an optimization before exact resolution. The audited inventory
refresh removed old terminal-name false positives in test modules and ordinary `root_state` or
`with_state` variables; it introduced no unaudited production accessor reference.

This checkpoint does not remove the two typed-state maps, finish static retained-kind phase
routing, produce code-free release batches, close every subtree/membership scan, implement the
interaction epoch snapshot, or establish the complete Window product.

### Observed verification

| Command | Result | Evidence |
| --- | --- | --- |
| Focused deep-module, universal-dispatch, generic-boundary, migrated-state, and policy/CLI tests | Pass: 73/73 | One-way imports, object-identity re-exports, exact aliases/re-exports, package-root identity, UFCS, local function-item taint, deprecated-field rejection, and shared migrated-state enforcement are executable together |
| `python3 tools/test_check_code_retention_zones.py` | Pass: 180/180 | Same-name and cross-package exclusion, function-namespace glob reachability, exact nominal `impl` ownership, missing/ambiguous/empty definition failure, snapshot-only analysis, exact boundary calls, and deep-module architecture join the immutable-index corpus |
| `/usr/bin/time -p python3 tools/check_code_retention_zones.py` | Pass in 71.04 seconds: 131 exact fields, 2 field debts, 18 owners, 0 coverage debts, 4 migrated states, 2 generic boundaries, 19 generic access definitions, 3 universal definitions, 45 removed identifiers, and 6,872 Rust files | The production policy resolves every exact accessor definition and the audited inventories exclude terminal-name and cross-package false positives |
| `/usr/bin/time -p python3 tools/check_code_retention_zones.py --require-zero-debt` | Expected fail in 66.14 seconds: exactly 2 `temporary-debt-remains` violations | Strict mode still rejects only `WindowElementState.next_state` and `WindowElementState.rendered_state`; a production-policy unit test pins exactly these two coordinates in CI |
