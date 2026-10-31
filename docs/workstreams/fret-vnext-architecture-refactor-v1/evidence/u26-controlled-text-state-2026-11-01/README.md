# Controlled text state foundation — 2026-11-01

Base: `48f959fd451b35d1710e285d35dc1b3788eca4f1`.
Archive: `raw-validation.zip`, 156 entries; SHA-256
`1ae5d114b13364c24b21e5b90c63dd4a20b6c1332e57b0bb5f3f5429de8bf265`. All content entries match the embedded manifest and ZIP CRC.

Six Rust paths isolate eight owned editing fields from TextInput's live resource, timer,
clipboard and geometry custody. Existing editing helpers, public methods, defaults, Debug and
legacy Model retention rules remain. Two helper regressions prove candidate independence and
cloned same-tick IME deduplication. This supplies private proposal data, not a controlled field.

Existing ADRs 0341/0342/0344 now freeze the typed expected/proposed value protocol and require
complete same-epoch editor/focus/selection/preedit plus route custody. Structural/cross-epoch
IME snapshots remain payload-free. The original two wording P2 findings are preserved and
independent focused review closes both. Code review finds no P0-P2; all six Rust and three final
ADR whole-file hashes still match their independent review freezes.

The initial standard-profile build fails ENOSPC/LLVM ICE before any test. Only its exact failed
temporary incremental working directory is removed (812,408,832 allocated bytes); existing
caches, binaries, sources and other worktrees remain. The explicit retry disables incremental
cache and fret-ui test debug symbols while preserving Rust 1.92, test optimization, debug
assertions, locked graph and feature semantics. It is not a release/performance tuple or a
retroactive ordinary-profile PASS.

Final focused text PASS 79; complete default UI PASS 1,764 and diagnostics UI PASS 1,773, each
with one unexecuted manual case and both 20,000-deep small-stack tests executed. Minimal facade
plus heap-profile probe PASS 104 with eight manual cases unexecuted. Strict all-target Clippy
passes for both UI configurations and those consumers. Format and repository gates pass.
All 1,291 named local source/build input hashes remain unchanged through remaining acceptance;
this is scoped source custody, not exhaustive external or exact-binary performance attestation.

Original worker sources/WIP, formatted/final sources, design source-drift checks, three code/
contract reports, the contract follow-up, exact source freezes, ENOSPC raw streams and cleanup
inventory, low-storage tuple, all argv/streams/results and final documentation remain available.
No tests or native/GPU outcomes are inferred from source review.

Typed receiver installation, all committed mutation ingress, exact ordinary active-preedit
kernel/route continuation, connected Entity draft/mirror, native OS text-client/keyboard/IME,
new string-specific GPU pixels, actual OS presentation, five-pair release measurements, complete
allocation/copy/live-set, packaged cold authors and U26-U29 closure remain open. The existing
native scroll first-drawable failure and prior offscreen PASS remain separate immutable receipts.
