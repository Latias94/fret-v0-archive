# Font System Comparison: Parley, Zed, And Xilem (2026-02)

Status: non-normative reference evidence. ADR 0257 owns font selection, fallback, and variable-font
identity. ADR 0259 owns system rescan and injected-font retention. This document does not report
current implementation progress.

## Scope

This comparison covers:

- font enumeration and family resolution;
- fallback-chain composition;
- cache identity and invalidation;
- variable-font instance identity; and
- diagnostics and system-font rescan behavior.

Optional upstream snapshots are pinned through `docs/repo-ref.md`:

- Parley/fontique: `repo-ref/parley`
- Zed/GPUI: `repo-ref/zed`
- Xilem/Masonry: `repo-ref/xilem`

## Upstream Patterns

### Zed And cosmic-text

Zed's Linux text system delegates shaping and fallback to `cosmic_text::FontSystem`, then adapts
selected fallback faces into application-level font identities. It also caches family resolution
inputs rather than repeatedly scanning the font database.

Reference: `repo-ref/zed/crates/gpui_linux/src/linux/text_system.rs`.

Durable implications:

- fallback is dynamic even when the caller requests one family;
- diagnostics need to distinguish requested families from faces actually used by shaped runs; and
- family resolution belongs behind a renderer/font-resolver cache.

### Parley And fontique

Parley treats font selection as a pipeline stage, while fontique provides platform enumeration and
structured fallback lookup. Script, locale, character coverage, and platform font availability all
participate in selection.

References:

- `repo-ref/parley/doc/design.md`
- `repo-ref/parley/fontique/`

Durable implications:

- native fallback should use script and locale where the platform supplies that information;
- deterministic bundled families are an override tier, especially on wasm, rather than the whole
  native fallback model; and
- the effective fallback policy must participate in shaping-cache identity.

### Xilem And Masonry

Xilem exposes Parley-style generic and named font stacks. Its variable-font examples demonstrate a
useful v1 bias: ordinary weight and style inputs should map to axes when possible, while arbitrary
axis controls can remain an advanced surface.

Reference: `repo-ref/xilem/xilem/examples/variable_clock.rs`.

## Architecture Conclusions

### Selection must be auditable

A bounded renderer-owned trace should record the requested family or generic family, the effective
fallback policy revision, and the faces used by shaped runs. Default diagnostics can focus on
missing-glyph cases; deeper traces may be opt-in. This makes tofu and platform drift diagnosable
without moving font policy into the UI layer.

### Policy composition must be explicit

The renderer's effective selection input needs to compose:

- requested family or generic family;
- language/locale and derived script;
- curated or bundled override tiers;
- system-font availability; and
- the font database/configuration revision.

A fingerprint of that composition must participate in the font-stack key. Backend fallback that is
invisible to cache identity can otherwise reuse stale shaping results.

### Cache at the resolver boundary

Useful resolver caches include:

- normalized family name to family identity;
- generic family plus configuration revision to an effective stack; and
- script/locale to fallback candidates when system fonts are available.

Cache invalidation follows the font database and policy revision, not UI component lifetimes.

### Variable-font identity is structural

Normalized axis coordinates belong in the authoritative instance/cache identity. Human-readable
axis tags and values belong in diagnostics, not in a second identity system. Ordinary weight and
slant inputs may select axes implicitly, while arbitrary axes remain an explicit advanced input.

### Rescan and injected-font ownership are separate

System enumeration and rescans can be expensive and should not make the UI thread responsible for
font discovery. Injected fonts need explicit bounded retention across a system rescan; a rescan must
not silently discard application-provided faces or create unbounded hot-reload retention.

## Fret Contract Anchors

- `docs/adr/0006-text-system.md`
- `docs/adr/0147-font-stack-bootstrap-and-textfontstackkey-v1.md`
- `docs/adr/0257-font-selection-fallback-and-variable-font-instances-v1.md`
- `docs/adr/0259-system-font-rescan-and-injected-font-retention-v1.md`
- `crates/fret-render-text/src/parley_shaper.rs`
- `crates/fret-render-wgpu/src/text/mod.rs`
