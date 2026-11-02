# U15b: independently rooted public native executable

Date: 2026-11-02. Base: `7d0040de742afd3c2a053f089d9e954765ccaadc`.
Status: actual consumer code generation and linking pass. OS/GPU execution is not admitted.
U15b/U26/U24a/U29 remain open.

The [public native Spec composition](U15B_PROGRESS_2026-11-02_PUBLIC_NATIVE_RUN.md) previously
passed source/compiler and CPU owner checks. This follow-on runs a full offline locked build of
the independently rooted counter, which directly depends on fret alone. It does not add a
launcher, raw owner import, second runtime, new facade feature or ordinary wrapper abstraction.
The executable calls the actual public Spec run operation and reports its structured outcome.

## Initial failure and bounded configuration correction

The first full consumer build uses its independent workspace's implicit Cargo dev settings:
unoptimized code and full debug information. It stops101 with LLVM disk exhaustion while
compiling UI, before producing the consumer executable. The failure and all parent commands are
retained. This is not an executed native application or behavior result.

The fixture now uses the existing repository dev settings: optimization1, debug1,16 codegen
units,16 build-dependency codegen units, and the same Taffy override3/1. Incremental compilation
is explicitly off, matching the serialized validation environment and avoiding another cache.
The only source changes are this fixture manifest and its README. Actual comparison confirms
those root settings, unchanged consumer lock, unchanged library/entrypoint Rust sources and
the sole direct dependency fret. No dependency version or runtime behavior is modified.

Space recovery touches only known own generated artifacts:16 duplicate debug objects from the
completed probe UI archive (572,727,440 bytes), four partial UI objects from the failed first
consumer build (836,272,368 bytes), and two exact own earlier feature-tuple UI archives
(1,177,699,624 bytes). Exact paths/sizes/times and scopes remain in the new raw evidence. Original
source, tests, executable artifacts and all sealed evidence remain; no broad cargo clean occurs.

The corrected unchanged-code build passes in241.623 seconds. This is functional build evidence,
not an application startup latency, release profile or performance measurement. Final all-target
strict Clippy and consumer formatting pass under the actual selected profile. The source profile
delta is checked unchanged across the build.

## Frozen executable and native admission

The linked executable is copied to a separate fixed location and checked byte-for-byte:

- Local binary: `/tmp/fret-u15b-public-native-spec-20261102-frozen-binary/fret-vnext-native-spec-downstream`
- Size:37,940,224 bytes.
- SHA-256:`57fbe7c148b986769163b79e703fb2fd9288a5530bf482448fba2cecead7b53a`.
- Source: the base commit plus the archived fixture-only profile/README delta;22 primary non-doc
  source/configuration inputs have explicit hashes. This is not exhaustive compiler provenance.
- Profile: functional dev, optimization1/debug1/codegen16, incremental off; no release claim.

A fresh passive observation after linking at06:25:02UTC remains locked/current-user-on-console.
No application child starts and no OS session state changes. This binary has no successful OS
Window, actual GPU, click/close, pixel, supervisor or packaged run. Its presence does not replace
the older managed-probe tuples or complete U15b/U24a.

The next native proof must first obtain fresh passive admission, then retain the exact binary,
source, environment, bounded actual input and close/exit observations. The existing supervisor
still owns request/checkpoint wire data and first-frame acknowledgement, while the native host
owns the runtime's typed recovery handoff. Connecting those ports must preserve their existing
owner boundary and must not make ordinary author code import tooling/old launch/bootstrap APIs.
The full public child-Entity/Resource/Task/Dialog workbench and packaged restart journey remain
separate from this counter's code generation and linking.

Raw source: `/tmp/fret-u15b-public-native-run-postcommit-20261102`.
The [source artifact](evidence/u15b-native-consumer-link-2026-11-02/README.md) retains original
failures, precise cleanup and profile facts, final build/lint/format receipts and binary binding.
