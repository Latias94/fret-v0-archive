# U26 retained-inventory integration attempts

Source: `8c959cd472`. The source tree was clean at run start. `manifest.json` records the source,
lockfile, executable, toolchain, development profile, device, commands and receipt hashes.

All four attempts failed with `SurfaceAcquireFailed { source: Other }` before presenting any frame:
three diagnostics attempts and one timing-only control. The second diagnostics retry and the
timing-only attempt allowed two seconds after the temporary display-wake assertion. A subsequent
console-session inspection reported the desktop locked. This is a plausible environmental cause,
not proof that no other cause exists. No unlock was attempted and no further identical retry is
scheduled without a display-state change.

These receipts establish failure, not successful execution of the new counters, timing, resize,
GPU completion or release acknowledgement. The earlier successful node-work receipts retain their
own source identity and cannot stand in for this source. Automated owner tests cover complete,
short-circuit, early-rejection and repeated-phase scan observations with unchanged admission.

The [slice report](../../U26_PROGRESS_2026-10-29_INVENTORY_VISITS.md) records validation/review limits.
Actual-GPU export for this slice, [U26 measurement admission](../U26_MEASUREMENT_PROTOCOL_V1.md),
and U29 remain open. Continue non-display-dependent owner observations while that export is blocked.
