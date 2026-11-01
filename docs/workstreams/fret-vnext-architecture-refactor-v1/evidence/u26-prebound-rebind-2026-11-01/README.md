# Bootstrap prebound surface coordinate custody - 2026-11-01

Base: `6598d20777252e2bf30220f503db5b7419fbcb23`.
Status: focused custody RED/GREEN, complete affected acceptance and independent source review
PASS. Inherited workstream surface debt remains FAIL; packaging follows. The [progress note](../../U26_PROGRESS_2026-11-01_PREBOUND_REBIND.md) records the scope.
U26-U29 remain open.

Archive: `raw-validation.zip`, 101 entries, 224,481 bytes; SHA-256
`d368e61f06e0e7ff9ec5953fc92a3611dcca2ec0090c380055033d94b225fe5e`. ZIP CRC and each content entry's byte count/hash
match the embedded manifest. All twenty original commands retain argv, controlled environment,
streams and exit code. [Archive metadata](archive-info.json) records the finite identity/scope;
the pre-identity receipt is preserved inside the archive. Packaging-only read checks stay beside it.

The default bootstrap prepares a surface and exact target/target-generation/binding-generation
coordinates. Originally create_surface consumed the surface but left its coordinate guard behind;
a new legitimate binding was rejected before the fresh target-thread creation path. Context-only
offscreen backend construction had no prebound guard and did not exercise this default path.

V1 extracts the exact original check-and-take into one private function, leaving behavior intact.
Four drop-sentinel tests execute in01: the no-prebound path and foreign-coordinate preservation
pass; guard consumption and the next-generation request fail with the original behavior. V2
clears coordinates only after successful exact comparison while transferring the surface. All
four original tests pass in02; matching custody drops once and foreign requests retain it.
No GPU/OS surface is fabricated, no stale raw handle is reused, and target-thread/coordinator/
release/service-namespace checks remain outside the helper and unchanged.

Complete renderer03 passes 274 tests without skips; actual required font/manifest hardware04
passes thirteen cases. Both complete facade/probe configurations05/06 pass 122 each with seventeen manual skips each.
Strict owner/consumer Clippy07 and format08 pass. Independent focused source review finds no
confirmed P0-P2, with sixteen recorded read paths and precise native/GPU limits.
The context-only hardware fixtures verify their own pixels/resources but cannot turn this private
handoff proof into a native default-bootstrap surface-rebind execution. That native journey,
actual Device-loss notification and the declared existing-owner quarantine/restart outcome are
still open, as are native CLI/OS surfaces, release costs and complete memory. ADR 0338 permits
quarantine/restart; this correction adds no in-place Device/Renderer replacement mechanism.

All original source identities/commands/failures are retained. Parent custody09 verifies 847 named
inputs, two Rust deltas, four exact source snapshots and sixteen recorded review reads. Layering,
topology, own-base surface, debt, ADR/state/skills/teaching and whitespace pass. The inherited
workstream surface remains FAIL in fourteen unchanged categories. These are finite source/read
checks, not complete external/shader/binary provenance. No dependency/toolchain/font/rule changes.
Archive CRC/entry hashes are sealed separately below.
