# U26 schema 3 actual-GPU integration receipts

Result: **Six actual wgpu journeys passed** on Metal after a new console observation reported
`IOConsoleLocked=false` and an active console. The prior locked-display failures remain unchanged.
That environment change justified a new attempt; it is not exclusive proof of the earlier cause.

Each run used 100 mounted rows, two warmup requests and eight measured requests. Each presented
14 frames and completed all 12 admitted requests: setup, ten steady requests and resize. Each
retained one extra redraw without an input ID or input latency. All exact ledger/frame joins and
resize size/revision conditions passed data validation, and surface release/close completed.

| Scenario | Detailed diagnostics | Measured completed | Completed observations over 8,333 us | Entity local updates |
| --- | --- | --- | --- | --- |
| Local edit | on | 8/8 | 8/8 | 10 |
| Unchanged present | on | 8/8 | 4/8 | 0 |
| Pointer only | on | 8/8 | 3/8 | 0 |
| Local edit | off | 8/8 | 8/8 | 10 |
| Unchanged present | off | 8/8 | 3/8 | 0 |
| Pointer only | off | 8/8 | 4/8 | 0 |

These are development-profile integration observations, **not budget passage or an admitted
release comparison**. All late observations remain in the raw inputs and denominators. The
short warmup/sample count, run ordering, uncommitted unrelated slice, unfrozen font/memory tuple
and absence of five alternating baseline/candidate pairs prevent campaign admission. Diagnostics
on/off rows cannot establish observer overhead or comparative performance. Callback latency
includes the declared 1 ms polling cadence and scheduling; physical scanout is not measured.

The first measured local-edit diagnostic frame records 408 actual mounted frame records, 408
construction writes, 408 child-slice constructions with 407 logical child elements/3,256 logical
payload bytes, one full-root publication, 408 layout/paint/prepaint calls, and 1,712 measure calls.
Each named operation was performed. This remains whole-root fallback, not clean physical reuse.
Four retained audits reported incomplete before reaching the named predicate loops, yielding zero
named predicate visits; that does not mean no audit work. Storage roles include current/candidate
and a completed retirement with no pending retirement at that observation. These are scalar
source operations and shallow capacities, not allocator totals, machine copies or peak live sets.

The probe source is unchanged from `74d04f290f`. Execution HEAD was `1257ed8ddc`; the pending
neutral facade/fixture/script/docs slice and its facade-only lockfile edge were explicitly dirty.
The manifest records those paths/diff hash, the actual lockfile and executable hashes, build mode,
commands, timestamps and limits. Probe source, actual lock/toolchain, raw receipts/logs and all
37 hashed entries are in `raw-receipts.zip`. This is not a full archive of the unrelated dirty tree.

All six runs establish actual schema 3 export and scenario integration for this tuple. Complete
allocation/copy/live-set evidence, the full workload matrix, source-author gates and the frozen
release campaign remain open; these results do not close U26 or establish U29 Continue/Narrow.
