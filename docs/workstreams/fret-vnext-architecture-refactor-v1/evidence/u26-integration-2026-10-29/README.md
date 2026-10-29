# U26 development integration receipts

Source: `e7b7224e4f`.

`manifest.json` identifies the lockfile, executable, compiler, development profile, device, and
exact successful command shapes. The seven JSON receipts are immutable raw output from the probe.
This is local integration evidence, not an admitted performance campaign or hosted CI result.

- `diagnostics.json` and `timing-only.json` succeed under temporary macOS display assertions.
  Each includes all 14 presented frames, 10 child revisions, exact 1000 × 700/revision-2 completed
  frames, and acknowledged release. The two modes are not statistically comparable benchmarks.
- `drawable-failure-1.json` through `drawable-failure-3.json` preserve the preceding first-drawable
  failures without display assertions. The exact native occlusion/power condition was not observed.
- `invalid-backend.json` and `invalid-backend-caffeinate.json` intentionally fail with the original
  backend configuration error. Both commands return nonzero; the display wrapper cannot hide failure.

GPU completion is a host callback observation including the declared polling delay. Present timing
measures host submit/present-call return. Neither establishes physical display scanout. The source
still rebuilds the root for local child changes, which its authoring counters expose.
