# IMUI response preservation and popup focus evidence — 2026-10-31

Integration base: `cf878aa74f9c43b821d2f83ae46dd7ca4e4d88ed`.
Worker/source intake: `b5c40f0d087d914e95174ef8fdfc764f94708bae`.
Archive: `raw-validation.zip`, 130 entries; SHA-256 `eb5b4f98df5a95338e9dccc9293363e3293d7ce0d70022349d22788627459810`.
Every entry matches the embedded manifest and ZIP CRC.

Final outcomes: 193 IMUI + 722 UI-kit library cases pass (915 total, zero skips); strict
all-target Clippy, format and repository gates pass after the final submenu handoff correction.
Twenty-eight scoped behavior/build inputs match before and after; original twelve Rust files,
worker/source reports and patches, exact final sources, raw argv/streams and receipts are retained.

Historical failures remain distinct: first full owner190PASS/2pickerFAIL; rejected shared-target
cached baseline; forced-rebuild clean191-test baseline with same2failures; diagnostic2failures;
initial submenu setup failure; real submenu focusRED. Intermediate914PASS/strictPASS predates
the independent P2 finding and is not the final result. The first-enabled submenu oracle passes
only after existing parent focus-target registration. Final follow-up review closes the P2.
A reviewer that ended without a report receives no review credit. Temporary diagnostics are
removed to exact original hashes; only older generated incremental caches are reclaimed.

Owner tests preserve real CPU input/layout/semantic outcomes; explicit timer delivery does not
measure wall-clock delay. No native Window/pixel/GPU, packaged journey or full workspace claim.
All five old lessons, runners, scripts and registry entries remain; no manifest, feature,
lockfile, new production API, harness framework, compatibility facade or old-runtime move.
Response-only retirement is a separate subsequent patch. Complete U15a/U29 remains open.
