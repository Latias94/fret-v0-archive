# `fret-framework`

This is a frozen pre-vNext aggregate crate. It is unpublished and scheduled for deletion.

The feature/re-export matrix does not own a semantic boundary. Ordinary applications will use the
small `fret` facade; advanced integrations will depend directly on `fret-core`, `fret-platform`,
`fret-runtime`, `fret-ui`, `fret-render`, a concrete renderer, or a target host.

Do not add features, re-exports, consumers, examples, or compatibility aliases here. Existing uses
are migration inventory only. See ADR 0338 and `tools/vnext/package_disposition.toml`.
