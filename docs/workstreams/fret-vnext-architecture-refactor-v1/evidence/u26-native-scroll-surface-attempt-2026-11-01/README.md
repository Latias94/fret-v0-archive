# Native scroll-results surface attempt — 2026-11-01

Source: clean `ebd54ba3e4865189c28848ddf6ece1f17ef7dd14`.
Result: **FAIL before the first presented frame**. This is a bounded native availability
integration attempt, not an admitted timing baseline or a change to the earlier offscreen PASS.
Archive: `raw-validation.zip`, 36 entries; SHA-256
`f9a3cbbadf8ce684cffb4c13792de337ebdcb51a8e8f837e0c31ee797f28fa1f`. All content entries match the embedded manifest and ZIP CRC.

The ordinary probe is built serially with Rust 1.92, locked/offline dependencies, the shared
target directory and no heap-profile feature. The visible `scroll-results` run requests 32
physical rows, one warmup and two measured requests, diagnostics and bundled fonts. It has a
12-second internal timeout and a 30-second external watchdog. A separate task-owned
`caffeinate -d -u -t 35` child supplies the documented display assertion. The sanitized console
preflight reports locked; this attempt directly tests surface availability rather than deriving
it from that preflight alone.

The real Apple M4/Metal backend creates one OS Window surface. Its first drawable acquisition
fails with `wgpu render failed: Render(SurfaceAcquireFailed { source: Other })`. The process
returns exit 1 normally after about 1.075 seconds; neither timeout nor forced termination occurs.
The receipt records zero presented frames, zero admitted/completed inputs and zero release
starts/acknowledgements. No successful wheel, frame/GPU association, close, resource envelope
or native pixels can be inferred from these zero denominators.

Six bundled font faces and the configured family catalog load, with system fonts disabled;
`first_frame_resolution` remains null. This supplies bootstrap configuration only, not resolved
native-frame font or glyph evidence. The native binary SHA-256 is
`273734792168632e97a8539283d320a6016f68ac6f839293f31140c08a103455`.
It and all 1,290 explicitly scoped local Rust/WGSL/font/fixture/build inputs remain unchanged
through execution. The scope is not an exhaustive external build attestation.

The archive contains raw command/environment metadata, the actual failure receipt, stdout/stderr,
normal exit/watchdog outcome, predicate evaluation, build argv/streams, pinned source-input and
binary hashes, toolchain/OS records, original/final documentation and the bounded one-off Python
driver. Its assertions evaluate the failure, never convert it into a rendering PASS. An unrelated
Docker workspace is active on the same machine; no timing comparison is attempted.

The existing three required-hardware offscreen cases remain their separately executed correctness
evidence. Native successful present/completion, the scroll request/frame observation journey,
five paired release campaigns, complete allocation/copy/live-set and U26-U29 admission remain open.
No owner/render behavior, acceptance threshold, dependency, or workload source changes in this slice.
