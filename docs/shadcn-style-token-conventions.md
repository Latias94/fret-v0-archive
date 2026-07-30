# Recipe Style Token Conventions

Theme tokens are stable semantic keys resolved through typed UI mechanisms. This page defines the
portable naming vocabulary used by shadcn-aligned and future recipe crates; it does not define a
complete design system.

## Semantic States

Use these suffixes consistently:

- `hover`: pointer hover;
- `active`: transient pressed or active interaction;
- `disabled`: unavailable interaction;
- `selected`: persistent selected, checked, or current state;
- `open`: expanded or open state;
- `focus_visible`: modality-aware focus indication.

`focus_visible` is intentionally distinct from `focused`. Reuse the semantic ring token unless a
design system requires a separate focus-visible color.

## Common Slots

Prefer a small shared vocabulary:

- `background`;
- `foreground`;
- `border`;
- `ring`.

Add a slot only when multiple recipes need the same semantic distinction.

## Key Forms

Use cross-component semantic keys for palette roles, for example `background`, `foreground`,
`card`, `popover`, `border`, `input`, `ring`, `muted`, `accent`, `primary`, `secondary`, and
`destructive`, with matching foreground roles where needed.

Optional state-specific keys use:

```text
<base>.<state>.<slot>
```

Per-recipe metrics and exceptional colors use:

```text
component.<recipe>.<slot>
component.<recipe>.<state>.<slot>
```

Prefer semantic keys over component keys when the meaning is shared.

## Fallbacks

State-specific tokens are optional. Recipes use small deterministic fallback rules:

- hover and active may derive from the base or accent role;
- disabled reduces emphasis or uses the muted foreground role;
- focus-visible uses the ring role;
- selected navigation surfaces normally use accent roles;
- primary roles remain reserved for primary action emphasis.

Do not require themes to enumerate every state/slot product. Introduce a new key only when a shared
semantic need cannot be expressed by an existing role and fallback.

## Lifecycle

Token lookup records an exact scoped Resource dependency. Theme changes advance the observed
revision and invalidate only dependent placements. Retained products store resolved code-free
values or stable keys, not arbitrary typed provider objects.

## References

- [Typed token theming](./adr/0032-style-tokens-and-theme-resolution.md)
- [Baseline semantic tokens](./adr/0050-theme-config-schema-and-baseline-tokens.md)
- [Focus-visible semantics](./adr/0061-focus-rings-and-focus-visible.md)
- [Style override rules](./shadcn-style-override-patterns.md)
