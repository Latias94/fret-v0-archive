# fret-ui-gallery

Native + web gallery app for validating `fret-ui-shadcn` component behavior.

This is a maintainer conformance, diagnostics, and product-polish harness. It is not a current
authoring tutorial; see [example status](../../docs/examples/README.md).

## Features

By default the gallery only exposes a small set of Core pages + the Shadcn component set.

- `gallery-dev`: shows internal harness/debug pages (perf torture pages, AI/Magic spikes, etc).
- `gallery-web-ime-harness`: enables the lightweight text diagnostics harness pages used for IME and
  bundled font fallback probes, and pulls in the optional emoji extension bundle for those
  conformance runs.
- `gallery-material3`: enables Material 3 pages (pulls in optional `fret-ui-material3`).
- `gallery-full`: enables everything (`gallery-dev` + `gallery-material3`).

## Run (native)

- `cargo run -p fret-ui-gallery`

Optional:

- Enable internal pages: `cargo run -p fret-ui-gallery --features gallery-dev`
- Enable lightweight text harness pages: `cargo run -p fret-ui-gallery --features gallery-web-ime-harness`
- Enable Material 3 pages: `cargo run -p fret-ui-gallery --features gallery-material3`
- Enable all pages: `cargo run -p fret-ui-gallery --features gallery-full`
- Start on a specific page: `FRET_UI_GALLERY_START_PAGE=data_table`
- Enable bisect flags: `FRET_UI_GALLERY_BISECT=<u32>`

## Diagnostics

Lite mode smoke gate (first frame + basic navigation):

- `cargo run -p fretboard-dev -- diag suite ui-gallery-lite-smoke --launch -- cargo run -p fret-ui-gallery`

Text/IME/fallback harness pages are feature-gated:

- For scripts that start on `text_mixed_script_fallback` or `web_ime_harness`, launch with
  `cargo run -p fret-ui-gallery --features gallery-web-ime-harness`

## Run (web / wasm32)

Use the dedicated web harness:

- `cd apps/fret-ui-gallery-web`
- `trunk serve`

Then open the URL printed by Trunk.
