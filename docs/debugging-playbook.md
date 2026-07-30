# Debugging Playbook

This is the short maintainer decision tree for repeatable Fret diagnosis. Start with the highest
level that can still explain the failure, capture one bounded artifact, and move down only when the
evidence requires it.

Generated captures and dumps belong under ignored task output such as `target/fret-diag/<task>` or
`.fret/`; never commit them by default.

## 1. Choose the Evidence Layer

| Symptom | First tool | Evidence |
| --- | --- | --- |
| Input, focus, overlay, or semantics | diagnostics script | bundle slice and traces |
| Wrong position or size | layout sidecar or profile | logical bounds and slow nodes |
| Correct state, stale pixels | fingerprints and screenshot | semantics/scene delta plus pixels |
| Wrong draw order, clip, or effect | render-plan dump | pass and resource ordering |
| GPU-only corruption | RenderDoc | one representative frame |
| CPU frame spike | tracing or Tracy | bounded worst-frame interval |

Do not begin with a full log dump. Reproduce first, identify the failing layer, and preserve the
smallest artifact that disproves the expected invariant.

## 2. UI Behavior

Use the canonical diagnostics loop:

```bash
cargo run -p fretboard-dev -- diag run <script.json> \
  --dir target/fret-diag/<task> \
  --session-auto \
  --launch -- <target command>
```

Then read bounded evidence:

```bash
cargo run -p fretboard-dev -- diag meta <bundle-or-session> --json
cargo run -p fretboard-dev -- diag slice <bundle-or-session> --test-id <id>
```

Relevant guides:

- `docs/diagnostics-first-open.md`: shortest end-to-end workflow.
- `docs/ui-diagnostics-and-scripted-tests.md`: artifact and script rules.
- `docs/debugging-ui-with-inspector-and-scripts.md`: interactive picker workflow.

For a behavior regression, prefer a focused Rust mechanism test when no real host behavior is
required. Keep a scripted repro when routing, window ownership, platform input, or rendered output
is part of the failure.

## 3. Layout

Capture layout evidence before changing constraints. Useful debug controls are implemented in
`crates/fret-ui/src/runtime_config.rs`:

```bash
FRET_TAFFY_DUMP=1 \
FRET_TAFFY_DUMP_ONCE=1 \
FRET_TAFFY_DUMP_DIR=.fret/taffy-dumps \
<target command>
```

Narrow noisy dumps with `FRET_TAFFY_DUMP_ROOT` or `FRET_TAFFY_DUMP_ROOT_LABEL`. Profile only after
the incorrect subtree is known:

```bash
FRET_LAYOUT_NODE_PROFILE=1 \
FRET_LAYOUT_NODE_PROFILE_TOP=16 \
FRET_LAYOUT_NODE_PROFILE_MIN_US=500 \
<target command>
```

Use `FRET_MEASURE_NODE_PROFILE` and its matching `TOP`/`MIN_US` controls when measurement rather
than layout is suspect. `FRET_LAYOUT_ALL_PROFILE` is an escalation tool; avoid it as a default.

To detect widget-local fallback solves during boundary tightening:

```bash
FRET_LAYOUT_TRACE_WIDGET_FALLBACK_SOLVES=1 <target command>
FRET_LAYOUT_FORBID_WIDGET_FALLBACK_SOLVES=1 <focused test command>
```

The forbid form intentionally turns the first fallback into a hard failure and is best used with a
small repro.

## 4. Rendering

When state and layout are correct but output is not, dump the CPU render plan:

```bash
FRET_RENDERPLAN_DUMP=1 \
FRET_RENDERPLAN_DUMP_DIR=.fret/renderplan \
<target command>
```

Use `FRET_RENDERPLAN_DUMP_FRAME`, `FRET_RENDERPLAN_DUMP_AFTER_FRAMES`, or
`FRET_RENDERPLAN_DUMP_EVERY` to select representative frames. The source of truth for these knobs
is `crates/fret-render-wgpu/src/renderer/render_plan_dump_emit.rs`.

Inspect, in order:

1. whether the expected scene operation exists;
2. whether clips and transforms are attached at the expected scope;
3. whether intermediate resources are read after they are produced;
4. whether the final target is cleared and composed exactly once;
5. whether the failing result is deterministic with caches disabled by the focused harness.

Do not infer GPU corruption until the CPU plan is correct.

## 5. RenderDoc

Use RenderDoc only for GPU-specific pass, binding, texture, or shader failures. The native runner
supports in-process capture when RenderDoc is available:

```bash
FRET_RENDERDOC=1 \
FRET_RENDERDOC_AUTOCAPTURE_AFTER_FRAMES=60 \
FRET_RENDERDOC_CAPTURE_DIR=.fret/renderdoc \
<target command>
```

On Windows, `FRET_RENDERDOC_DLL` may point to `renderdoc.dll`; injected launch through RenderDoc is
also supported. `FRET_RENDERDOC_AUTOCAPTURE=1` captures the first frame, which is often less useful
than selecting a settled frame.

In the capture, verify resource contents before shader math, then bind groups, scissor/viewport,
blend state, and pass ordering. Keep one `.rdc` file for the failing frame, not an unbounded capture
series.

## 6. CPU Timing

Use ordinary tracing for ownership and control-flow questions. Use Tracy for a frame-time question
that requires a timeline. The integration is enabled with `FRET_TRACY=1`; the detailed workflow is
owned by `docs/tracy.md`.

Always record:

- the exact scenario and input sequence;
- build profile and relevant feature flags;
- the selected frame or time interval;
- the observed worst-frame value;
- the code span or resource operation that explains it.

An average without a worst-frame explanation is not sufficient evidence for editor interaction.

## 7. Turn the Diagnosis into a Gate

A completed diagnosis should end in one of these forms:

- a focused unit or integration test for a mechanism invariant;
- a checked-in JSON script for a host interaction;
- a bounded fixture plus a deterministic diagnostics check;
- a measured performance gate with scenario, threshold, and artifact provenance.

Avoid permanent environment-variable matrices, per-demo status tables, or copied command catalogs in
documentation. Code and CLI help own volatile inventory; ADRs own hard contracts; this playbook owns
only the decision process.
