# `fret-bootstrap`

`fret-bootstrap` is the frozen 0.1 bootstrap aggregate. It remains for unmigrated consumers and is
scheduled for deletion.

Its responsibilities are being split into:

- focused Resource and Extension owners for settings, assets, themes, icons, fonts, i18n, and
  commands;
- `fret-diag-runtime` for application diagnostics integration;
- `fret-live-subsecond` for the optional engine adapter;
- `fret` for final target selection and default composition.

Do not add entry paths, installers, builder variants, diagnostics transports, or host policy here.
Existing implementations and tests are migration evidence only, not supported vNext authoring.
See ADR 0338 and `tools/vnext/package_disposition.toml`.
