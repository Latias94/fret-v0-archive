# U26 owner-cost development integration receipts

Committed instrumentation source: `1f9b4f1e05`.

`manifest.json` records source state, lockfile, compiler, development profile, executable digest,
machine, commands, and receipt digests. `diagnostics.json` and `timing-only.json` are immutable raw
output produced after that source commit. Each contains all 14 presented/completed frames, ten
child updates, the exact new physical size at a newer metrics revision, and acknowledged close.
The diagnostic receipt binds every UI sample to its frame sequence and reports actual named-stream
upload bytes; the timing-only receipt has no detailed observations. Authoring counts agree.

Four `development-*` receipts preserve the preceding successful development runs. Their exact
producing source was not frozen, so their manifest entries deliberately carry no source commit.
They are not reassigned to the final commit or included in an accepted timing comparison. The
earlier schema-1 integration archive and its failures remain unchanged.

These are integration checks on Apple M4/Metal, not an admitted release measurement campaign.
The first local update still rebuilds all 408 current frame records. Inventory invocations are not
node visits; row count is not element count. Inclusive time fields overlap, and upload totals cover
only their named streams. Completion callbacks include the declared polling/scheduling delay;
present-call return does not establish physical display scanout.

The [slice report](../../U26_PROGRESS_2026-10-29_OWNER_COSTS.md) records tests and review dispositions.
The [measurement protocol](../U26_MEASUREMENT_PROTOCOL_V1.md) remains a draft. U26 and U29 are open.
