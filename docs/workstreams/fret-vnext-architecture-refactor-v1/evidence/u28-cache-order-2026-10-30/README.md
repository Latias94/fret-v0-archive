# U28 cache lookup order evidence

This receipt covers one private complete-frame cache-order repair on base
`6675669da17ce2cba34bfbad1540a3554f05941b`. The lockfile is unchanged. See
[the progress note](../../U28_PROGRESS_2026-10-30_CACHE_ORDER.md) for owner contracts and limits.

`raw-validation.zip` contains exact command argv/environment changes/cwd/clock boundaries and
raw combined output, old and final source snapshots/patches, all failed attempts and independent
reviews. `manifest.json` hashes every entry and the archive.

The relocated owner regression actually fails with the original assembly-first code and passes
with the repair. Its final-suite output identifies Apple M4 / Metal. It requires an adapter,
checks nonempty stream contents and pointer/capacity custody, rejects a real viewport miss with
missing payloads, then accepts the original complete cache without payload reassembly.

The final library suite passes 259 tests, four selected existing FlatCompat conformance binaries
report nine passes, and strict all-target Clippy, formatting, workstream, ADR and layering checks
pass. The conformance fixtures retain existing no-adapter returns; their aggregate pass count is
not a new chunk pixel oracle. First-attempt nextest option parsing, private test placement and
default-Python tomllib failures remain in the archive with the successful follow-ups. The first
implementation review missed test visibility; its later correction is preserved alongside it.

This is test-profile order/custody evidence. It provides no release timing, net-performance,
actual-host workload, mixed-stream, text-batching or full U28/U26/U29 acceptance claim.
