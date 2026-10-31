# Response-only lesson retirement — 2026-10-31

Base / accepted owner proof: `309c7d8faa76da85dbf1288ba9da8d5e8164bd13`.
Archive: `raw-validation.zip`, 58 entries. SHA-256 `477b1cbec8fd4f0af67ed906a7197041d7fd9382b7461bc98768fa96f69403e6`.
All entries match the embedded manifest and ZIP CRC.

Original15exactsource/manifest/lock inputs are captured before retirement, including the599-line
lesson, both wrappers, pure spelling test, two canonical scripts, suite and registry. All12
accepted owner Rust files remain byte-identical to the preceding proof archive. The new index
is exactly the old index minus the two retired records (798→796), with no other value/order delta.
Closed historical workstream records remain unchanged.

Six retained example tests pass across nine built test binaries; four fret-demo aliases compile
through retained re-exports. Strict all-target split-example / examples-lib Clippy, package fmt,
registry validation,39registry unit cases and repository gates pass. Independent source review
identifies no scoped findings; it does not rerun the prior915owner cases or assert native proof.

No manifest/feature/lockfile/owner implementation change. Other four IMUI lessons and their
native/pixel/shell gaps remain. This withdraws the obsolete script/native entrypoint instead of
advertising a CPU owner test as a native diagnostic suite. Native console remains locked on the
sanitized read-only preflight; no OS surface is attempted. Only generated old incremental caches
are reclaimed. Complete U15a/U29 and package/native evidence remain open.
