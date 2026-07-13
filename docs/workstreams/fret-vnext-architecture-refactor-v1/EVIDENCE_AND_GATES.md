# Fret vNext Architecture Refactor v1 - Evidence and Gates

Status: Active evidence ledger

Last updated: 2026-07-12

## Baseline

| Date | Unit | Command | Result | Evidence |
| --- | --- | --- | --- | --- |
| 2026-07-12 | U1 | `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass: 19 skills checked | Terminal transcript |
| 2026-07-12 | U1 | `python3 -m unittest tools.test_check_adr_supersession -v` | Pass: 15 tests | `tools/test_check_adr_supersession.py` |
| 2026-07-12 | U1 | `python3 tools/check_adr_supersession.py` | Pass: replacement, amendment, and active-domain graph coherent | `tools/check_adr_supersession.py` |
| 2026-07-12 | U1 | `python3 tools/test_vnext_coherence.py` | Pass: 4 downstream Rust 1.92 coherence scenarios | `tools/fixtures/vnext-coherence/` |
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
python3 tools/test_vnext_coherence.py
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
- The alignment index contains 338 rows: 115 `Aligned`, 104 `Aligned (with known gaps)`, 24
  `N/A (superseded)`, 47 `Not audited`, 10 `Not implemented`, and 38 `Partially aligned`.
- Eight earlier implementation plans are marked historical and point to the vNext plan. The
  external-workbench plan is an active follow-on whose executable V1 starts from U17's immutable
  handoff rather than republishing the 0.1 generation.
- Current architecture entry documents distinguish accepted vNext target contracts from runnable
  0.1 migration evidence. Remaining obsolete-name occurrences in current docs are deletion,
  historical, or explicitly labeled current-implementation references.
- `repo-ref/zed` and `docs/repo-ref.md` agree on
  `65e1c5af258d4c80036467d583691f3f9ded0897`; `repo-ref/dioxus` and the document agree on
  `f717a8e184a522d078b70bb4b4d62a5f9a99ddfc`.
- Module-size drift was recorded with
  `python3 tools/report_largest_files.py --top 30 --min-lines 800`. The largest files are existing
  ecosystem/test owners; U1 added no Rust module growth. Their decomposition is not silently added
  to this architecture lane unless an owning migration unit requires it.

## Cumulative verification

The plan's Verification Contract is cumulative. Add each observed command, target, environment,
result, and evidence anchor here as its owning unit closes. A skipped target or environment gate is
not a pass and must remain an explicit open item until the plan says it is inapplicable.

## U2 evidence (in progress)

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
| `python3 tools/check_surface_policy.py --compare-ref 2d35b5e84ca5b4a000ac45d8379b7f615797f42a` | Expected fail-closed pending foundation binding: the placeholder ledger is still bound to the pre-vNext tree, so U1/U2 edits produce 223 count and 256 callsite-fingerprint mismatches; this is not a pass | `tools/vnext/legacy_surface_allowance.toml` |
| `python3 tools/test_vnext_ci_wiring.py` | Pass: 15 tests | `.github/workflows/ci.yml`, `.github/workflows/consistency-checks.yml`, `tools/pre_release.py` |
| `python3 tools/pre_release.py --compare-ref 2d35b5e84ca5b4a000ac45d8379b7f615797f42a --skip-icons` | Pending rerun after both baseline manifests are foundation-bound; pre-release must remain red before then | `tools/pre_release.py` |
| `python3 tools/test_vnext_mechanism_manifest_contract.py` | Pass: 5 manifest-contract tests | `tools/vnext_mechanism_baseline/manifest_contract.py` |
| `python3 tools/test_vnext_mechanism_snapshots.py` | Pass: 4 immutable/working snapshot tests | `tools/vnext_mechanism_baseline/snapshots.py` |
| `python3 tools/test_vnext_mechanism_rust_tests.py` | Pass: 4 Rust discovery and compiled-inventory tests | `tools/vnext_mechanism_baseline/rust_tests.py` |
| `python3 tools/test_vnext_mechanism_checker.py` | Pass: 50 checker fact/composition tests | `tools/vnext_mechanism_baseline/checker.py` |
| `python3 tools/test_check_vnext_mechanism_baseline.py` | Pass: 6 CLI facade tests | `tools/check_vnext_mechanism_baseline.py` |
| `python3 tools/test_generate_vnext_mechanism_oracles.py` | Pass: 9 generator tests; preview and `--write` share one prospective manifest, including immutable SHA binding, path/symlink confinement, TOML validation, and atomic failure preservation | `tools/generate_vnext_mechanism_oracles.py` |
| `python3 tools/check_vnext_mechanism_baseline.py` | Pass | `tools/vnext/mechanism_baseline.toml` |
| `python3 tools/check_vnext_mechanism_baseline.py --verify-compiled-inventory` | Pass: declared test inventory compiled through `cargo nextest list --all-features` | `tools/check_vnext_mechanism_baseline.py` |
| `python3 tools/test_vnext_live_code_protocol.py` | Pass: 10 protocol/statistics tests | `tools/vnext_live_code_latency/protocol.py` |
| `python3 tools/test_vnext_live_code_artifacts.py` | Pass: 10 artifact/atomic-publication tests | `tools/vnext_live_code_latency/artifacts.py` |
| `python3 tools/test_vnext_live_code_environment.py` | Pass: 6 environment-qualification tests | `tools/vnext_live_code_latency/environment.py` |
| `python3 tools/test_vnext_live_code_runner.py` | Pass: 8 process/deadline tests | `tools/vnext_live_code_latency/runner.py` |
| `python3 tools/test_measure_vnext_live_code_latency.py` | Pass: 7 CLI facade tests; total live-code harness coverage is 41 tests | `tools/measure_vnext_live_code_latency.py` |
| `cargo nextest run -p fretboard --lib` | Pass: 96 tests, including complete probe-tuple, sample-monotonicity, custom-probe-subtree, monotonic-timeout, parent-terminal, and terminal-schema paths | `crates/fretboard/src/dev/live_code_latency.rs`, `crates/fretboard/src/dev/native.rs` |
| `cargo nextest run -p fret-launch --lib` | Pass: 103 tests | `crates/fret-launch/src/runner/desktop/runner/committed_frame_probe.rs` |
| `cargo clippy -p fretboard -p fret-launch --all-targets -- -D warnings` | Pass | `crates/fretboard/`, `crates/fret-launch/` |
| `cargo fmt --all -- --check` | Pass | Workspace |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass | Workspace |
| `actionlint .github/workflows/ci.yml .github/workflows/consistency-checks.yml` | Pass | GitHub Actions workflows |
| `git diff --check` | Pass | Working tree |

### Immutable U2 baseline bootstrap

The first immutable legacy-surface and mechanism baselines need two ordered commits. The U1/U2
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

### Live-code preflight and smoke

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

A read-only environment recheck on 2026-07-13 still does not qualify the machine for a formal run:
`system_profiler SPDisplaysDataType` reported the UGREEN display as `Online: Yes` and
`Display Asleep: Yes`, while `pmset -g assertions` reported `UserIsActive 0`. The worktree is also
necessarily dirty before foundation binding. No campaign was started, so this recheck creates no
latency percentile or formal sample artifact and leaves the existing U2 blocker unchanged.

U2 remains open until all of the following are observed:

1. The U1/U2 foundation has an immutable committed revision, and both baseline manifests are rebuilt
   and verified from that Git tree with their initial-introduction lineage checks.
2. A native display is online and awake, with the formal campaign preflight reporting no blockers.
3. The default four-corpus supervised-restart campaign records three committed warmups and thirty
   committed samples per corpus with zero censored samples, preserving raw artifacts and hashes.
4. CI/pre-release is rerun using the committed comparison ref so the first-introduction and later
   comparison paths are both proven against real Git commits.

## Review tail

Before final closeout, run simplification and independent code review over the full diff, apply
eligible findings, remove abandoned experiments, then re-open the plan and audit every unit,
Verification Contract row, and Definition of Done clause against current evidence.
