# U15a: remove the minimal facade's old application dependency

Date: 2026-11-02. Base: `987301d942ebb032bb030012c76100d49f36f375`.
Status: bounded dependency cut accepted with executed source-graph, public/minimal/workspace/
default behavior, strict lint and independent source review. Complete U15a/native/package and
U26-U29 acceptance remain open.

## Actual package boundary

The standalone public fixture depends only on default-features-off `fret`. Its original resolved
normal/build graph contains73 packages including the old application package. After the existing
command seam correction, remaining unconditional facade references only name values already
owned and exported by Runtime: Model identity, create-Window requests, effects and Window
requests. Those references now use their actual definitions directly, preserving type/trait
identity and all handler behavior.

The sole non-forwarded implementation remains the old workspace menu policy. The existing
`workspace` capability now explicitly selects the already-existing, now-optional old application
dependency. Its menu implementation, layering/settings policy and tests remain unchanged.
There is no new compatibility feature, replacement owner, wrapper or second facade. The existing
advanced source check names the actual Effect owner; all other export assertions remain.

The candidate standalone normal/build graph contains72 packages and excludes only the old
application package. The existing public compiler harness now also rejects that package in its
selected graph; this check uses Cargo metadata, not source-name inference. Kit and Model remain
in that graph, and default desktop/bootstrap plus workspace may still select old application
transitively or explicitly. This is a bounded minimal-profile package cut, not a vNext-only facade
or default-host claim.

The first locked metadata request rejects the stale standalone lock before execution. Cargo's
single offline refresh removes exactly one package and its one direct dependency edge. Every
surviving version, source, checksum and dependency record is unchanged; the workspace lock is
byte-identical. The subsequent locked metadata succeeds. Original rejection, before/after locks
and explicit equality evaluation remain in the evidence. This source/path dependency proof does
not replace unmodified archive preparation, isolated packaged journeys or release-root admission.

## Workspace-only profile correction

The first actual workspace-only build fails before tests because its module imports native
builder names even though those exports and all consuming methods already require desktop.
A separate actual check of the clean main base reproduces the same E0432 and unused Result
warning; its unchanged original source and outputs remain. The import now has the same exact
native/desktop condition as those consumers.

The next test build exposes24 unresolved references from test-only native workbench state and
handler calls. That failure is also retained. The state, its two implementations and five native
handler tests receive their production boundary's same condition. Both generic command-install
and menu-baseline tests remain in the workspace-only profile. The complete desktop+workspace
profile must execute all five native handler cases with unchanged bodies/assertions; successful
headless compilation alone does not prove those oracles. No feature gains an implicit desktop
capability and no runtime/menu implementation is rewritten for this correction.

## Verification

| Executed profile | Result |
| --- | --- |
| Standalone public composition | 4 PASS, 0 skipped; exact only-facade/defaults-off dependency. |
| Minimal facade | 88 PASS, 0 skipped. |
| Workspace without desktop | 90 PASS, 0 skipped; both original command/menu cases execute. |
| Default desktop plus workspace | 131 PASS, 0 skipped; all five original native-handler cases and both generic cases execute. |
| Default desktop | 124 PASS, 0 skipped. |
| All-target strict Clippy | All four minimal/workspace/default/desktop+workspace configurations PASS. |
| Existing standalone compiler harness | PASS, including the new resolved-package exclusion and all existing type/negative/behavior checks. |

These overlapping configurations are separate executions, not a sum of distinct test cases.
Native-handler tests call the existing CPU contract; none opens an OS Window or proves native
startup/presentation. The exact complete workspace file is reconstructed with only the import
split and eight test-item conditions; all implementation, fixture and assertion bodies remain
byte-identical. Separate completed original/delta Codex reviews find no confirmed P1/P2 and bind
all nine final source/configuration files. Their execution claims remain parent-owned.

Cargo tree confirms that workspace still selects the existing direct migration dependency.
Default desktop has no such direct edge but still selects old application policy transitively
through bootstrap/framework. No runtime/UI Model exclusion, timing benefit, package root or
final facade closure is inferred. The [source artifact](evidence/u15a-app-dependency-2026-11-02/README.md)
retains all original failures, exact baseline/source/lock evidence and final gates.

Final affected-package format, own-base surface delta, layering105, topology106/23apps,
retained debt9/9, strict skills19, canonical teaching, ADR, workstream5 and whitespace pass.
Inherited surface remains FAIL14/exit1 with exactly the same rule/root/count messages as the
previous sealed comparison. Gate rules, references and budgets are unchanged. The initial lock
reader also stops on the default Python lacking tomllib; the corrected installed Python3.14
reader confirms the exact lock delta without modifying it. All original records remain.

The new explicit-Occluded binary remains a separate frozen ca912/a4fc tuple. Its35 recorded
non-doc inputs and binary hash are rechecked on the clean command-owner descendant before the
fresh `2026-11-02T04:14:35.535637+00:00` passive admission. The console remains locked with the
current user on-console, so no native child or session intervention occurs. No new owner-native
PASS, actual Occluded observation or old Other attribution follows.
