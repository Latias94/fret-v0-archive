# vNext release wave

Use this note when the hard part is release policy rather than a command failure.

## Current rule

- U17 owns the final package disposition, exact-version wave, registry ledger, and registry-only
  consumer proof.
- Do not infer that wave from the transitional 0.1 whitelist in `release-plz.toml`.
- An open U17 means no release, even when an isolated package dry-run succeeds.
- Every publishable internal dependency must name the exact same-wave version and the closure check
  must produce one deterministic publish order.
- Incubating ecosystem crates excluded by the final disposition do not join the core wave merely
  because they remain in the workspace.

Changing exact-wave policy requires the owning topology/release contract to change first. A release
task does not invent independent version groups locally.

## Output checklist

Leave behind:

- final U17 package disposition with include/exclude rationale;
- exact-version dependency and publish-order evidence;
- local package/dry-run evidence from unmodified package archives;
- one canonical U17 workflow validated from release PR through publish;
- registry-only consumer proof for the released facade.

## Common failures

- `all dependencies must have a version requirement specified when publishing`
  - an internal dependency is path-only or lacks the exact same-wave version.
- Closure check reports an excluded or deleted crate
  - `release-plz.toml` or the final disposition still describes the transitional graph.
- GitHub API 401/403
  - credentials or workflow permissions are wrong; do not weaken package gates to compensate.
- Release PR exists but no publish occurred
  - verify the canonical U17 trigger and merged release commit before retrying.
