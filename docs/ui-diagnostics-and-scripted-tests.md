---
title: UI Diagnostics and Scripted Reproductions
status: living
scope: internal diagnostics protocol and maintainer workflow
---

# UI Diagnostics and Scripted Reproductions

Fret diagnostics turn a UI failure into a bounded, portable artifact. This page is the maintainer
reference for producing and reading that artifact. It is not a public vNext app-authoring guide:
the current in-app exporter still enters through a frozen migration adapter, and a target host must
own protocol publication before diagnostics can become a supported framework capability.

## Authority

- `docs/diagnostics-first-open.md` owns the shortest default workflow.
- `docs/debugging-ui-with-inspector-and-scripts.md` owns interactive inspect and picker UX.
- ADR 0159 owns snapshot, bundle, selector, and scripted-interaction semantics.
- ADR 0189 owns diagnostics capability and extension boundaries.
- `crates/fret-diag-protocol` is the executable schema authority.
- `crates/fret-diag` implements artifact reads, checks, comparisons, and launched runs.
- `apps/fretboard` exposes those operations as the internal `fretboard-dev diag` CLI.
- `ecosystem/fret-bootstrap/src/ui_diagnostics.rs` is a migration implementation, not a target
  architectural owner.

This page deliberately does not enumerate every script step, environment variable, suite, or
historical regression. Those inventories drift quickly and must be discovered from CLI help,
protocol types, and checked-in fixtures.

## Default Workflow

Use one artifacts root per task or agent:

```bash
cargo run -p fretboard-dev -- diag run <script.json> \
  --dir target/fret-diag/<task> \
  --session-auto \
  --launch -- <target command>
```

Then inspect bounded evidence before opening a raw bundle:

```bash
cargo run -p fretboard-dev -- diag resolve latest \
  --dir target/fret-diag/<task> --json
cargo run -p fretboard-dev -- diag meta <bundle-or-session> --json
cargo run -p fretboard-dev -- diag query test-id <bundle-or-session> <pattern> --top 50
cargo run -p fretboard-dev -- diag slice <bundle-or-session> --test-id <id>
```

Compare two known states with:

```bash
cargo run -p fretboard-dev -- diag compare <before> <after> --json
```

`ok=false` can be a valid comparison result. Distinguish a successfully computed difference from
a tooling or launch failure.

For interactive target discovery:

```bash
cargo run -p fretboard-dev -- diag inspect on
cargo run -p fretboard-dev -- diag pick-apply <script.json> --ptr <json-pointer>
```

## Artifact Contract

The bundle directory is the portable handoff unit. Consumers should resolve the directory instead
of assuming that every optional file exists.

Primary artifacts:

- `bundle.schema2.json`: preferred compact snapshot representation.
- `bundle.json`: optional raw representation.
- `script.result.json`: script stage, reason code, and bounded failure evidence.
- `bundle.meta.json`: bounded counts and bundle metadata.
- `bundle.index.json`: window and snapshot lookup data.
- `test_ids.index.json`: stable selector index when semantics evidence is available.
- `layout.taffy.v1.json`: optional logical-pixel layout evidence requested by a script.
- screenshot files: optional physical-pixel evidence requested by a script.

Schema v2 stores semantics in tables and fingerprints snapshots. Readers may retain compatibility
with older artifacts, but new producers and tests should target v2. Do not add another bundle
shape merely to optimize one consumer; derive bounded sidecars from the shared artifact instead.

### Coordinate Units

- Layout and Fret semantics bounds use window-local logical pixels.
- Web DOM reference captures use CSS pixels and may be compared with logical layout evidence when
  the comparison explicitly states that mapping.
- Screenshots use physical/device pixels.
- Screen-position cursor operations use physical pixels; operations named `logical` use logical
  pixels.

Never compare layout bounds with screenshot pixels without applying the recorded scale factor.

### Isolation and Termination

The filesystem transport has shared control files inside an artifacts root. Concurrent runs must
not share that root. `--session-auto` is the normal launched-run policy.

Launched runs request graceful process exit and may force termination after a bounded grace period.
Treat a passed script plus a forced kill as a runtime or shutdown failure, not as a clean pass. The
resource-footprint and script-result artifacts distinguish these cases.

## Selector Policy

Selectors are behavior contracts, not paint coordinates.

Prefer, in order:

1. a unique `test_id` for stable automation seams;
2. a semantics role plus stable label or value when it is genuinely user-facing;
3. a scoped relationship such as a target under a stable container.

Avoid geometry-only selectors, generated element paths, localized copy used only for convenience,
or assumptions about paint order. Duplicate `test_id` values are defects in the scripted surface.
`test_id` remains debug/test metadata and must not become an accessibility name.

## Script Authoring Rules

- Keep committed scripts as plain JSON.
- Use the protocol builders or a small generator for large matrices, but commit the generated JSON
  that the runtime executes.
- Prefer predicates and `wait_until` over arbitrary frame sleeps.
- Capture the smallest evidence needed to explain a failure.
- Give timeouts stable reason codes and bounded trace tails.
- Keep transport, selectors, and assertions independent of a particular demo shell.
- Promote repeated failures into focused Rust tests when the mechanism can be tested below a host.

Script versioning belongs in `crates/fret-diag-protocol`. This page should describe authoring rules,
not duplicate the Rust enum as a prose schema.

## Configuration

Prefer `--launch`; the CLI writes a per-run configuration and scrubs inherited `FRET_DIAG_*`
variables that could make a run non-reproducible.

For a manually launched migration demo, the minimum controls are:

- `FRET_DIAG=1`: enable the exporter.
- `FRET_DIAG_DIR=<unique-dir>`: select its artifacts root.
- `FRET_DIAG_GPU_SCREENSHOTS=1`: enable optional screenshot capture.
- `FRET_DIAG_REDACT_TEXT=1`: redact text in artifacts that may be shared.

Other knobs are implementation details. Inspect `diag config`, CLI help, or
`crates/fret-diag/src/commands/config.rs` rather than copying a large environment-variable table
into another document.

## Bounded Triage

Use the failure class to choose evidence:

| Symptom | Read first | Escalate to |
| --- | --- | --- |
| Click misses or is blocked | target slice, hit-test and layer traces | inspect/pick workflow |
| Focus moves unexpectedly | focused semantics node and focus trace | scoped focus assertion |
| Overlay does not dismiss | layer order and outside-press trace | overlay mechanism test |
| UI state changes but pixels do not | semantics and scene fingerprints | screenshot or render-plan evidence |
| Script remains running | script reason, last step, no-frame evidence | keepalive or shutdown diagnosis |
| Two runs differ | machine-readable compare result | one bounded slice from each run |

Do not attach a multi-megabyte raw bundle when a meta record, slice, or packed bounded repro answers
the question. Do not reduce a real failure to screenshots alone; preserve selector, event, and
runtime evidence whenever available.

## Privacy and Retention

Diagnostics can contain labels, values, paths, screenshots, and host metadata. Redact text for
portable artifacts unless the test explicitly requires value assertions. Review screenshots and
environment sidecars before sharing outside the repository. Generated bundles belong under
ignored task output, not in Git.

## vNext Closure Condition

Diagnostics are release-ready only when a target host can:

- publish snapshots without the frozen bootstrap/UiTree adapter;
- execute the protocol through an explicit host capability;
- isolate per-window and per-session ownership;
- shut down without leaked exporters, pending scripts, or control files;
- pass an external consumer workflow using the same artifacts as repository tooling.

Until then, these commands are strong internal evidence but not a supported public API promise.
