# Typed Layout Semantics Inspired by Tailwind

Fret borrows concise layout vocabulary and composition outcomes from Tailwind; it does not parse
class strings or implement a CSS cascade. This page records portable semantics used by layout and
recipe code. Current 0.1 fluent builders are migration inputs, not the vNext public API.

## Ownership

- `fret-ui` owns typed layout values, algorithms, bounds, and invalidation.
- primitive and recipe crates may expose ergonomic typed refinements without changing layout
  meaning.
- concrete renderer code consumes resolved geometry and paint data, not style policy.

## Invariants

### Fit content is the default

Basic primitives do not fill available space implicitly. Fill, flex growth, and definite sizing
remain explicit. Percent and fill semantics resolve only against definite available space.

### Position and inset are typed

Static elements ignore inset offsets. Relative elements remain in flow and then apply an offset.
Absolute elements leave flow; paired horizontal or vertical insets constrain the corresponding
dimension.

### Margin participates in flow

Margins are per-edge typed values consumed by flow layout. Automatic margins and negative values
have explicit representation; they are not encoded in strings.

### Aspect ratio does not invent size

Aspect ratio derives one automatic dimension from a definite other dimension. If both dimensions
are automatic, the ratio alone does not create a size.

### Clipping and scrolling are different

Overflow clipping constrains paint and hit testing. Scrolling is an explicit mechanism with offset,
extent, input, focus, and virtualization behavior. A boolean overflow flag cannot substitute for a
scroll owner.

### Layout and chrome remain separate

Layout properties define geometry and participation in flow. Chrome properties define padding,
border, radius, background, foreground, shadow, and rings. A recipe may compose both, but neither
silently changes the other's semantics.

## Vocabulary

The typed API should be able to express common intent such as:

- row, column, grid, gap, alignment, and justification;
- minimum, maximum, fixed, content, and fill sizing;
- margin, padding, position, inset, and aspect ratio;
- clipping, truncation, and explicit scroll containers;
- flex growth, shrink, basis, and minimum-content escape;
- semantic shadows and focus-visible rings.

Exact method names are not frozen by this document. ADRs own behavior; vNext authoring owns the
eventual ergonomic spelling.

## Evidence

Layout conformance tests should assert bounds and relationships, then use paint evidence only for
chrome that materially affects the contract. Browser reference fixtures are non-normative inputs,
not proof by themselves.

## References

- [Declarative layout semantics](./adr/0057-declarative-layout-style-and-flex-semantics.md)
- [Typed layout primitives](./adr/0062-tailwind-layout-primitives-margin-position-grid-aspect-ratio.md)
- [Available space and intrinsic measurement](./adr/0113-available-space-and-non-reentrant-measurement.md)
- [Web golden workflow](./shadcn-web-goldens.md)
