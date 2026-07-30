# Shadcn Web Golden Workflow

Web goldens capture browser-computed geometry and selected style facts from the pinned shadcn
reference checkout. They are internal conformance fixtures, not screenshots and not a public Fret
authoring API.

## Artifact Contract

Fixtures live under `goldens/shadcn-web/v4/new-york-v4/`. An artifact may contain:

- viewport and device-scale metadata;
- element tag, attributes, and stable selector identity;
- bounding rectangles;
- selected computed-style values;
- open-state or named-variant metadata.

The extractor intentionally records a bounded contract rather than a DOM dump. Add a field only
when a Fret conformance test consumes it.

## Reproducibility

- Use the upstream revision pinned by [the repository reference policy](./repo-ref.md).
- Use a production reference build; the extractor rejects development/HMR output.
- Record viewport, device scale, theme, mode, selector, and interaction steps in the fixture.
- Keep closed and open variants distinct.
- Never treat the number of generated files as a product metric; upstream routes change.
- Review fixture changes together with the Fret test that needs them.

The local checkout under `repo-ref/ui` is optional and is never a Fret build dependency.

## Prerequisites

The extraction tool requires Node.js and pnpm. Install the pinned reference dependencies from the
reference checkout, then build or start its production application on a local port.

Run the extractor help for the current option set:

```bash
node goldens/shadcn-web/scripts/extract-golden.mts --help
```

## Extract Fixtures

Extract a closed-state page while letting the tool start the reference server:

```bash
node goldens/shadcn-web/scripts/extract-golden.mts \
  --startServer \
  --baseUrl=http://localhost:4020 \
  button-demo \
  --update
```

Extract closed and open states:

```bash
node goldens/shadcn-web/scripts/extract-golden.mts \
  --startServer \
  --baseUrl=http://localhost:4020 \
  dialog-demo \
  --modes=closed,open \
  --update
```

Use `--openSelector`, `--openAction`, `--openKeys`, `--steps`, `--openSteps`, or named
`--openVariants` when the default interaction cannot identify the intended state. Encode unusual
interaction sequences in the command or a checked-in fixture-generation manifest rather than in a
long prose catalog.

Use `--all` only for deliberate fixture refreshes. Routine work should regenerate the smallest
affected set.

## Consume from Rust

Run the ingest smoke test:

```bash
cargo nextest run -p fret-ui-shadcn --test web_goldens_smoke
```

Focused conformance suites live under
`ecosystem/fret-ui-shadcn/tests/web_vs_fret_*`. Select the suite that owns the behavior under
review instead of running every recipe package for a fixture-only change.

## Comparison Principles

Prefer geometry and semantic state over pixel diffs:

- compare rects, gaps, insets, row heights, and placement relationships;
- compare border width or color only when it is part of the recipe contract;
- compare overlay open state, focus, and semantics through behavior evidence, not screenshots;
- use tolerances that account for documented font and color-space conversion, not broad visual
  slack;
- keep browser CSS details out of runtime APIs.

Pixel screenshots remain useful for human review, but they are supporting evidence rather than the
layout oracle.

## Updating Fixtures

1. Pin or verify the upstream revision.
2. Regenerate only the affected page, theme, viewport, and state variants.
3. Inspect the JSON diff for unexpected selector or route drift.
4. Run the focused Rust conformance test.
5. Record the reason for intentional contract changes in the owning ADR or code review, not in a
   growing component ledger.

For a rough coverage query, use:

```bash
python3 tools/golden_coverage.py --kind shadcn-web --style v4/new-york-v4 --show-missing
```

Coverage is discovery evidence. It does not imply behavioral parity or vNext readiness.
