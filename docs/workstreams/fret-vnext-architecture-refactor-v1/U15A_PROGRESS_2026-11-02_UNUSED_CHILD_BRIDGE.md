# U15a: delete the unused embedded legacy View bridge

Date: 2026-11-02. Source base: `19cc6ac6a6a51065227b5609426e79d7385c419c`; documentation-only
producer checkpoint `51c9002292` adds no source change to that base.
Status: bounded deletion and its affected behavior/lint checks pass. Full U15a and U24a remain open.

The old `view_child` and `view_child_with` implementations have no actual callers in the current
Rust source, tools or documentation corpus: the pre-change search finds only their definitions,
one internal delegation and two re-export sites. They stored an old View inside an element-local
slot and reused the old root/action cache to produce a child. Delete those implementations, their
exclusive Rc/RefCell imports, and both re-exports. The patch touches three source files and adds
no replacement, wrapper, feature, dependency or consumer migration.

The bounded Codex intake distinguishes these unused public old APIs from live root View,
theme-hook and interop responsibilities. Those live owners and callers are retained. This is
source deletion under the existing vNext migration contract, not a new parallel authoring path
or a supported-API compatibility claim. The separate unadopted gallery candidate is untouched.

Existing ordinary Entity behavior remains the independent dynamic-child witness. The complete
defaults-off facade suite passes88 with zero skips, including real press-created child Entities,
reordering identity, exact removal destruction, remaining-child destruction at exit, and the
command/focus outcome test. Two explicitly selected default-profile root/action-cache regressions
also pass;122 tests are filtered out by that selection, so this is not a full default-suite claim.
Both retained root tests also pass in the complete defaults-off run. Default all-target strict
Clippy and package formatting pass. No redundant name-snapshot test or replacement implementation
is added. The final symbol search, own-base policy and documentation checks are retained in the
[evidence receipt](evidence/u15a-unused-child-bridge-2026-11-02/README.md).

The facade still has live old app/kit responsibilities and explicitly selects the old Model
owner. This deletion does not make its ordinary dependency graph Model-free, close U15a/U15b,
admit a packaged consumer, complete native startup/restart or replace U26-U29 cost/cold-author
evidence. The already verified producer archives remain bound to their original source; they
are not rebuilt or relabeled for this source-only deletion.
