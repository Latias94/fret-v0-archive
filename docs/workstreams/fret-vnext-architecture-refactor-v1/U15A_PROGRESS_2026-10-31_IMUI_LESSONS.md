# U15a: preserve response-signals outcomes before lesson retirement

Date: 2026-10-31. Integration base: `cf878aa74f`; source intake: `b5c40f0d08`.
Status: bounded response preservation and existing picker-focus correction validated in
`309c7d8faa`; the separate response-only lesson retirement now passes its affected tests, caller
compilation, strict lint, registry and repository gates. Four other IMUI lessons and their existing
native/pixel/script callers remain present.

## Finite consumer disposition

The five facade-backed IMUI lessons are not an alias-only migration or an authorized package
deletion. Their source-derived disposition preserves existing IMUI owners and extracts missing
behavior before an exact lesson can retire. The smallest current slice is response-signals;
hello still needs its pixel-gate disposition, floating windows need child activation/context and
stale-paint evidence, and showcase/adapter need actual feedback/shell/sort/width outcomes. None
of those remaining gaps is closed by a generic counter or an unrelated green test.

The initial extraction changes six existing, already registered IMUI owner-test files. Full
validation and review lead to the bounded menu-close, picker-focus and submenu handoff corrections
described below, for twelve Rust files in total. There is no new production API, harness framework,
dependency, manifest, feature or compatibility facade, and no moved View/AppUi/LocalState runtime.
At that owner-proof commit, the lesson, both binary wrappers, module/re-export registrations,
source policy, promoted scripts, suite and registry remain untouched. The separate response-only
retirement below consumes that proof without changing its owner assertions.

## Extracted owner outcomes

- The existing input-focus bounds test now checks initial, focused and edited height within
  24 +/- 1 pixels, width at least 120 pixels, exact origin/size stability, and the actual typed
  model value. Its original test name is retained so two sealed 2026-04-28 closeout commands
  still select it; no wrapper, duplicate test or historical-record edit is added.
- A mounted owner scene consumes actual slider/input lifecycle responses into persistent counters
  and renders three semantic text readouts. Complete drag/release and focus/type/blur input must
  produce slider after-edit 0 -> 1 and text activation/deactivation/after-edit 0/0/0 -> 1/1/1.
  Each intermediate phase and three-frame idle tail checks the exact accumulated text, not just
  response accessors. Model values persist and no idle frame repeats a counter increment.
- The existing slider and text lifecycle tests add post-commit/blur idle tails: all one-shot
  edges reset while committed model and observed values remain unchanged.
- The button's existing right-click test now checks its actual pointer anchor while retaining
  one-shot request/secondary-click reset. It does not invent an anchor-reset guarantee.
- The existing drag test retains start/drag/stop and frame-delta assertions, adds total
  displacement over another held move, and checks the warmed response rectangle against actual
  mounted bounds. Frame delta and accumulated displacement are observed separately.
- Focused review identifies one more required response outcome before retirement: top-level
  `closed()`. The existing menu/submenu test now uses a real scoped Ctrl+K activation on the same
  menu to close it, checks the positive close edge and content removal, and verifies three idle
  frames reset that edge without repeating click/open/close counts (2/1/1). Its original opening
  and submenu assertions remain intact.

The promoted response scripts check numeric input bounds and rendered lifecycle counters.
These owner tests preserve those CPU interaction/layout/readout outcomes. They do not execute
native Window sizing, diagnostic bundles/sidecars, OS input, GPU pixels or screenshots. The
existing response scripts request no screenshots and have neither hello's pixel policy nor the
floating demo's stale-paint policy; that fact does not turn owner tests into native evidence.

## Validation receipt

The worker's source-only patch and full five-lesson disposition are retained separately from
the parent's execution. The first focused run passes all six cases under the proposed renamed
bounds selector. The parent then restores only that test's original name for historical command
custody; its strengthened assertions remain. The first final-name full suite runs 192 cases with no
skips: 190 pass and two unchanged completion/history keyboard picker cases fail. Source review
finds no must-fix issue in R1-R4, but identifies a missing positive top-level menu-close response
edge that must be preserved before the later exact lesson retirement. The additional menu-close
oracle described above addresses that gap; the lesson remains present. All original assertions
remain intact.

The first attempted baseline control reuses the candidate test binary from the shared target:
its listing contains the new mounted counter test absent from the baseline source. That control
is explicitly rejected. Refreshing only the unchanged baseline crate root's mtime forces an actual
rebuild; the resulting 191-test binary omits the new case, all six original-source hashes match,
and both picker assertions fail identically. The candidate root's mtime is then refreshed before
returning to candidate validation. Source bytes remain unchanged by those refreshes. Exact binary/
source custody, the rejected control and real control remain separate raw records.

## Existing picker regression discovered by full-owner validation

Temporary diagnostics show the first arrow updates the highlighted candidate, then the open
popup takes focus and subsequent renders no longer install the input's focused keyboard handler.
The existing `auto_focus = false` adapter supplied no initial target, which still permits the
overlay's default first-descendant fallback. The adapter now supplies the existing open
auto-focus hook and prevents that default when the explicit option is false. The true branch
keeps its modality-derived entry targets. This honors the existing option through ADR 0067's
policy hook; no focus mechanism, recipe API or compatibility layer is added.

Both original failing regressions retain all their assertions and now additionally require the
input's actual focus through repeated navigation/idle publications. The fix and positive menu-close
oracle pass a three-case focused run. All temporary diagnostics are removed and both diagnostic
files match their exact pre-diagnostic hashes. A combined full-owner run passes 914 cases with
no skips; strict lint, format and repository gates also pass on that intermediate source. These
are preliminary results: independent review identifies that default submenus also disable overlay
auto-focus and previously relied on its fallback because their explicit focus target was not
registered. A real opening-arrow/timer/idle first-enabled-child oracle is added to preserve that
keyboard entry through the existing submenu focus mechanism. The initial test setup omits the
menubar owner needed to open its root and fails before reaching the focus assertion; that result
is retained as setup feedback. The corrected scene reproduces the focus failure after the actual
timer boundary. The adapter now registers the built first-enabled child into the inherited
parent's existing focus target only when its selected submenu ID matches this popup. No new
context, timer or runtime owner is added. The same regression and both pickers plus menu-close
pass a four-case run. Final combined execution passes all 193 IMUI and 722 UI-kit cases (915 total,
zero skips); strict all-target Clippy, formatting, layering, topology, ADR, workstream and skill
gates pass again on that source. Independent follow-up review identifies no remaining must-fix
issue in the bounded handoff correction and closes the original P2. Nested/sibling isolation is
checked in source; the new runtime case covers default LTR keyboard entry, not every direction or
dynamic-content change. The historical failed full-suite, preliminary green run, source-review P2
and true baseline stay visible.

## Final evidence custody and limits

Twenty-eight scoped behavior/build inputs remain identical across final validation, including
the diagnostic sites restored to their original bytes, manifests/lockfile and both retained
promoted scripts. Older generated incremental caches alone are reclaimed to preserve disk
capacity; sources, test binaries and evidence remain. The complete original twelve Rust files,
worker patches/reports, source reviews and their findings, parent corrections, source/binary
custody, original failures and final gates are retained in
`evidence/u15a-imui-response-preservation-2026-10-31/raw-validation.zip`. The adjacent README records
the archive digest and entry count. A follow-up reviewer that ended without a report receives no
review credit; the final report and exact hashes are present separately.

Cargo runs serially on Rust 1.92 with the shared target, one build job, `--locked --offline` and
two test threads. No native/GPU/performance campaign or public recipe acceptance is inferred.
Complete facade isolation, other lesson dispositions, U15b/U24a and U26-U29 remain open.

## Response-only lesson retirement

The separate retirement starts from `309c7d8faa` after the complete owner preservation and
focused reviews above. It removes the exact 599-line response-signals lesson, its split-package
and fret-demo binary wrappers, its cfg/module registration and re-export, and its include-string
test that required old LocalState/facade spellings. All twelve preserved owner files remain
byte-identical to the accepted proof. Three active showcase references now point to owner tests
instead of the removed executable; the showcase's code, selectors, layout and other text remain.
The other four lessons, their source assertions, dependency edges and adapter default-run stay.

The two canonical response diagnostic scripts and their one suite manifest retire with their
only executable. The existing registry generator removes precisely those two records (798 ->
796), with all other objects and order identical. They are not relabeled as a native diagnostic
suite over CPU owner tests. Historical closed workstream records and archived diagnostic evidence
remain immutable; no active source/script caller remains. No manifest, feature, lockfile, owner
implementation or new public API changes are needed.

All six remaining split-example tests pass across nine built test binaries, retaining both
responsive-layout outcomes and the other four source-policy cases. Empty binary harnesses are
compiled evidence, not additional behavior tests. All four fret-demo aliases compile through the
retained examples re-exports. Strict all-target split-example and examples-library Clippy, package
formatting, the registry check, all 39 existing registry unit cases, layering, topology, ADR,
workstream and skill gates pass. The independent source review identifies no
must-fix issue in the eleven-path retirement diff and separately checks the accepted owner-source
hashes; it does not claim to have rerun the earlier 915 CPU tests or any native/pixel journey.

The exact original lesson, wrappers, scripts, suite, registry and unchanged manifests/lockfile
are retained before deletion in
`evidence/u15a-response-lesson-retirement-2026-10-31/raw-validation.zip`, together with the exact
retirement delta, review, unchanged owner hashes and raw argv/streams. The adjacent README records
the digest and entry count. Only older generated incremental caches are reclaimed for capacity;
sources, test binaries and historical evidence remain. The locked-console read-only preflight
does not attempt an OS surface or establish native presentation evidence.

## Hello: composed owner preservation with native/pixel chain retained

The separate follow-up starts from `aff03a5780` and adds one test in the existing registered
`composition/mount_smoke.rs`. It recreates hello's default `imui_in` host, mixed mounted text,
button, separator, model-backed checkbox and conditional changed feedback using existing owner
Models. It does not copy or move the old View/AppUi/LocalState bridge. Every byte of the original
test file outside the inserted case is retained; the other eleven accepted owner Rust files
remain byte-identical to `309c7d8faa`.

At CPU bounds 520x240, the test checks exactly one fill host and nonoverlapping vertical readout/
control geometry, initial Count 0 / Enabled false / unchecked state and no feedback. A real
pointer-down held over three frames must not increment; complete release and the next publication
produce Count 1. A second complete click produces Count 2. Actual checkbox clicks then change
false -> true -> false, preserve Count 2 and publish the corresponding checked state and Enabled
text. Each `Toggled to` semantic text appears only when consuming `changed()`, disappears on the
next render, and remains absent during three idle frames while models/readouts stay stable.
The count is sampled before the button response mutates it; the test allows the original next-
render readout rather than requiring an already-built text node to change inside the same render.

The new focused case and all 194 default IMUI library cases pass initially with zero skips.
The compiler reports one new redundant trait import; removing exactly that unused import changes
no test behavior. The next full-library run still passes 194; strict Clippy then rejects a needless closure
borrow in the first run_frame call. That call adopts the existing `|cx| render(cx)` form, leaving
all input/response/readout assertions unchanged. Final complete-library, strict lint, formatting
and repository acceptance are recorded separately on that final source: all 194 default
IMUI cases pass with zero skips, strict all-target Clippy and formatting pass, and layering,
topology, ADR, workstream, skill and whitespace gates pass. Independent source review finds no P0-P2 oracle gap in
the exact pre-cleanup source; the parent records the import/closure-only cleanup separately.
No production API, manifest, dependency, feature, harness module, script or registry changes.

The hello lesson, both wrappers, module/re-export, include-string policy, canonical script,
suite/registry and fret-diag suite-specific changed-count-pixel default all remain unchanged.
This CPU combination test closes the identified owner gap; it does not prove legacy LocalState
invalidation, OS launch/input, GPU pixels, screenshots or native count-region pixel changes.
Hello cannot be retired while silently reporting that native chain as preserved by CPU results.
The bounded read-only disposition and these exact retained input identities are archived with
original/final complete sources, source review and raw argv/streams in
`evidence/u15a-imui-hello-owner-2026-10-31/raw-validation.zip`. Its adjacent README records the
archive digest and entry count. Other lesson/native/pixel dispositions and complete U15a/U15b/
U24a/U26-U29 remain open.

All 243 final scoped behavior/build input hashes remain identical through acceptance. Sources,
binaries and prior evidence remain; no generated-cache cleanup is needed for this slice. The
archive also preserves the original two narrow lint issues and the parent's exact cleanup/source
comparisons. No diagnostic, native or pixel outcome is withdrawn or inferred.
