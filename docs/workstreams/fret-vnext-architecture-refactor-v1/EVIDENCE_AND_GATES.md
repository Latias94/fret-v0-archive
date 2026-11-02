# Fret vNext Architecture Refactor v1 - Evidence and Gates

Status: Active evidence

Last updated: 2026-11-02

The [independent public native executable](U15B_PROGRESS_2026-11-02_NATIVE_CONSUMER_LINK.md)
now passes a complete offline locked build, all-target strict lint and format under an explicit
repository-equivalent dev profile. The original disk-full build is retained. The exact37,940,224-byte
frozen binary and22 primary source/configuration identities are separate from native execution;
the post-link06:25UTC console is locked and no application child starts.

The [public Spec native composition](U15B_PROGRESS_2026-11-02_PUBLIC_NATIVE_RUN.md) now uses
that same startup and concrete atomic family in the existing desktop feature. The host owns
the consuming loop and revocable notification; one production executor scheduler is shared with
the probe. Complete executor33/host208/minimal92/desktop131/default-workspace148/runtime-off1079
pass with zero skips; thirteen final native cases pass after boxed receipt storage, with113
unrelated cases filtered out. Exact accepted bounds, typed clean rejection/Uncalled custody,
explicit versus operational public results and retained execution/drain receipts are covered.
Independent bounded source and final-delta review find no confirmed P1/P2. Actual OS/GPU admission,
complete service/default supply and packaged/supervised journeys remain distinct scopes.

```text
cargo check --locked --offline --all-targets --manifest-path tools/fixtures/vnext-native-spec-run/Cargo.toml
cargo nextest run --locked --offline -p fret --features workspace --lib -E 'test(application::native::)'
```

The [shared typed Spec startup](U15B_PROGRESS_2026-11-02_SHARED_SPEC_STARTUP.md) replaces the
actual TestApp prefix and proves the same preparation through real native owner/opaque-target
composition. Complete minimal92/default-workspace135 pass with zero skips. A final four-case
rerun strengthens rejected Resource and original-exit/panic-payload custody;67 unrelated library
cases are filtered out. Both strict lint profiles, full standalone public compiler harness and
format pass. The normal standalone graph stays72 with no new host/render/winit dev edge.
[Exact evidence](evidence/u15b-shared-spec-startup-2026-11-02/README.md) retains original lock,
Debug/lint failures and review-driven oracle corrections. Public Spec run, OS/GPU supply,
execution ports/defaults/supervisor and full U15b/U24a remain open.

```text
cargo nextest run --locked --offline -p fret --no-default-features --test-threads 2 --no-fail-fast
cargo nextest run --locked --offline -p fret --features workspace --test-threads 2 --no-fail-fast
cargo nextest run --locked --offline -p fret --no-default-features --lib --test-threads 2 -E 'test(native_startup_tests)' --no-fail-fast
python3 tools/test_vnext_facade_authoring.py
```

The [minimal facade package cut](U15A_PROGRESS_2026-11-02_APP_DEPENDENCY.md) removes only
the old application package from the standalone73-to72 selected normal/build graph. Cargo's
source-only lock prune changes no surviving version/source/checksum; the original locked
rejection remains. Public4/minimal88/workspace90/desktop-workspace131/default124 and all four
all-target strict lint configurations pass, as does the existing downstream compiler harness
with its resolved-package exclusion. Every original workspace test body remains; all five native
handler cases execute with desktop, and both generic menu cases also execute without desktop.
Original/delta source review finds no P1/P2. [Exact evidence](evidence/u15a-app-dependency-2026-11-02/README.md)
keeps source, locks, actual clean-base cfg failure and the later24-error test build distinct.
Default desktop remains transitively old-policy-bearing; no final facade/package/OS claim follows.

```text
cargo nextest run --locked --offline -p fret --no-default-features --features workspace --test-threads 2
cargo nextest run --locked --offline -p fret --features workspace --test-threads 2
cargo nextest run --locked --offline -p fret --test-threads 2
python3 tools/test_vnext_facade_authoring.py
```

The [focused command-owner correction](U15A_PROGRESS_2026-11-02_COMMAND_OWNER.md) passes
four downstream public behavior cases, defaults-off facade88 and complete cookbook38, all with
zero skips. The full existing negative harness and exact raw E0432 reject the old Application
installer. Four command/docking examples and one async example compile and pass strict lint.
Initial own-base/cookbook failures, clean-base policy36/2 and independent reviews remain in the
[source artifact](evidence/u15a-command-owner-2026-11-02/README.md). This source seam correction
does not remove the remaining old app/kit package edges or admit U15a/U24a.

Reproduce the focused public supply with:

```text
cargo nextest run --locked --offline --manifest-path tools/fixtures/vnext-facade-authoring/Cargo.toml --lib --test-threads 2
cargo nextest run --locked --offline -p fret --no-default-features --test-threads 2
python3 tools/test_vnext_facade_authoring.py
cargo nextest run --locked --offline -p fret-cookbook --lib --test-threads 2 --no-fail-fast
```

The new-owner passive native preflights at03:34 and03:50 UTC are locked/no-child records, not
executed native failures. All35 non-doc source/configuration inputs and the frozen a4fc binary
match ca912. Its native execution remains open independently of the older8511/14038 success.

The [explicit Occluded owner](U26_PROGRESS_2026-11-02_OCCLUDED_OWNER.md) preserves render-only
no-ticket/no-present deferral, exact bounded visibility permits and maintenance/close. Complete
runtime/UI/render/native/probe3,619, defaults-off runtime1,079, native/default/browser strict lint,
real Device-loss priority control and browser compilation pass. Completed source/delta reviews
find no confirmed P1/P2; original compile/oracle/lint failures and inherited review limits remain.
This implementation is not the source of the earlier frozen native success below.

The [admitted frozen managed-native run](U26_PROGRESS_2026-11-02_NATIVE_MANAGED_RUN.md) passes
all ten checkpoint/GPU-completed frames, real idle-proxy result delivery and distinct clean
finalization receipts on M4/Metal. It uses committed8511/binary14038, predating the pending
Occluded owner. Completed bounded receipt review finds zero confirmed P1/P2. No acquire error
occurs, so old Other stays unknown; no pixels/cost/memory/package/U29 or old-campaign replacement
claim follows.

The [packaged descriptor control](U24A_PROGRESS_2026-11-02_PACKAGED_DESCRIPTOR.md) prepares89
authenticated original archives and executes through a fresh49-dependency registry graph under
actual checkout/cache/network denial. Four import rejections and actual six-file Model-source
exclusion pass. The timeout-only download retry has three focused regressions and bounded source
review; the successful actual fetch needs no retry. Both earlier failures remain immutable. This
inert maintainer control is not full Extension lifecycle, TestApp/native/cold-author or root admission.

The [native acquire diagnostic](U26_PROGRESS_2026-11-02_NATIVE_ACQUIRE.md) preserves the actual
pre-OS font-guard failure, managed first-frame failure and fixed-campaign row1 failure separately.
It splits Occluded/Validation causes and adds a bounded opt-in callback/render tail without changing
owner failure semantics. Affected649 (23 manual skips), both strict lint profiles, build and focused
source review pass. Its later frozen native execution passes as recorded above; old failed Other
cannot be retroactively attributed to either raw cause.

The [unused old child View deletion](U15A_PROGRESS_2026-11-02_UNUSED_CHILD_BRIDGE.md) removes
one uncalled state implementation and its two re-exports. Existing defaults-off facade88 and
two selected default root/action-cache regressions pass; default all-target strict Clippy and
format pass. It does not migrate consumers or cut the remaining live facade dependencies.

The [Cargo-native producer experiment](U24A_PROGRESS_2026-11-02_CARGO_MULTIPACKAGE.md) verifies
all eighteen original archives with package verification enabled. Docking's own embedded lock
selects thirteen Fret and seventy-six third-party packages; no lock union occurs. Both direct
and single local-proxy HTTPS mirror attempts fail and retain partial outputs without a preparation
receipt at that checkpoint; later authenticated acquisition/consumption is recorded above. The
early producer boundary is explicit in the plan/ADR0338;
the final coherent support closure and all journey/root admissions remain unchanged.

The [runtime Model source-boundary slice](U15A_PROGRESS_2026-11-02_RUNTIME_MODEL_BOUNDARY.md)
uses separate default-off and explicit legacy runtime suites plus the existing standalone docking
compiler gate. Off/on results pass1078/1102, and actual rustc dependency files distinguish all six
Model inputs while retaining Entity/Resource/Extension controls. The final independent graph
rejects Model, WeakModel and the model module; affected UI/domain/executor suites pass2079/56/29.
Source exclusion, public import rejection, real on-profile epoch blockers and archive/package
availability are separate claims. Twenty native CI packages and selected affected strict lint
pass; pure-domain lint and inherited surface FAIL14 reproduce the clean base. Final own-base and
repository checks pass. Exact commands and source/configuration are in the slice's
[sealed evidence](evidence/u15a-runtime-model-boundary-2026-11-02/README.md). No performance or
native acceptance is inferred from these builds.

The [docking descriptor/profile prerequisite](U15A_PROGRESS_2026-11-02_DOCKING_CONTRACT.md)
uses `python3 tools/test_vnext_docking_contract.py`, also wired into the existing portable
consumption gate after locked fixture fetch. Independent graph/positive execution/negative import,
four corrected owners, two public observations, retained docking175, defaults-off facade88 and
affected strict lint pass. The schema-review false positive remains historical. The real offline
package command fails101 on optional `fret-authoring`; the runtime source boundary above supersedes
that checkpoint's unconditional Model compilation, while optional archive resolution and the
complete facade/journey obligations still block U15a/U24a acceptance. Neither checkers nor frozen surface
baselines are changed for this prerequisite.

The [U24a locked archive transport foundation](U24A_PROGRESS_2026-11-02_REGISTRY_TRANSPORT.md)
uses the bounded [preparation and consumer commands](../../../tools/vnext/external_preflight/README.md).
One original Cargo-verified support archive, 26 checksum-verified third-party entries, independent
consumer locks and five actual Cargo rejection cases pass. Receipt-bound raw replay, archive/index
drift, inherited configuration and deliberately invalid environment controls retain their distinct
preflight/execution outcomes. The initial shared-target sandbox denial and independent source review
findings remain in the evidence. This is not package-root, TestApp/native/Extension, cold-author,
complete U24a or U29 admission.

The [connected managed-validation slice](U26_PROGRESS_2026-11-02_MANAGED_VALIDATION.md) adds real Tokio Tasks to the retained Workbench. Its final five focused controls, default/combined consumers (143/144), two required M4/Metal encoding routes and strict Clippy pass. Seven literal scenes independently verify result glyphs, panel revision and visible dense content. The original compile and dense-rerender failures, oracle review findings, App-domain child-close synchronization finding and strict-lint failure remain distinct. Window close, controls capture destruction, final exit and executor/dispatcher drainage have separate assertions. Native proxy/OS admission, complete costs/memory and U26-U29 remain open.

The subsequent [opt-in native managed-validation route](U26_PROGRESS_2026-11-02_NATIVE_MANAGED_VALIDATION.md) uses the same View/Task/lifecycle owners and existing TokioSpawner, with a proxy-only decisive idle wait and separate terminal receipts. The source, native-free controls, build and affected lint are checked; original startup-cause and maintenance-redraw review findings are preserved and fixed. Later fresh passive admission permits actual M4/Metal surface creation, but managed and fixed-campaign first frames fail acquire. The [bounded acquire diagnostic](U26_PROGRESS_2026-11-02_NATIVE_ACQUIRE.md) preserves those failures and passes the source checks above; the later frozen tuple completes the finite native route above; public packaged/native obligations remain open.

The [third S2 source-author attempt](evidence/u26-source-author-s2-2026-10-30-attempt3/README.md)
passed an independent public TestApp replay of non-zero surviving state and Dialog behavior, but
failed its original source-reading and report/finish requirements. Its 142-entry archive preserves
the consumer and all 35 command/raw/snapshot groups; this is not an accepted cold-author result.
The [fourth attempt](evidence/u26-source-author-s2-2026-10-30-attempt4/README.md) executes all 15
behavior outcomes and delivers complete report/finish records within the original time budget,
but discloses private-declaration overexposure and an interrupted missing command record. It
remains behavior feedback, not strict source-author admission.

The [fifth S2 attempt](U26_PROGRESS_2026-10-30_S2_ATTEMPT5.md) passes one exact three-test replay
and the original 90-minute budget, but fails public-doc-only/read-only protocol after an overbroad
formatter exposes 805 framework paths. All 345 original files and 19,014 public-doc entries remain
unchanged across replay. The full failure and root Dialog/focus/Tab/default-feature friction are
preserved; the final green sequence does not close S2 or the packaged/U29 gates.

The [sixth S2 attempt](U26_PROGRESS_2026-10-31_S2_ATTEMPT6.md) passes one unchanged behavior replay
and the original budget in 2,292.773169 seconds, but fails v1's exclusive learning-material rule
because the mandatory generic Rust skill is read. All 215 original consumer files and frozen
public-doc/framework hashes remain unchanged; complete available canonical/tool records pass.
The overall failure remains immutable. A new protocol campaign must reconcile mandatory
operational inputs before another author begins; no S2 or U29 acceptance follows.
The prospective [v2 protocol](evidence/U26_SOURCE_AUTHOR_PROTOCOL_V2.md) admits only a frozen,
manifested mandatory generic Rust skill as operational input, with its reading time included.
It changes no task, budget, Fret source/assistance boundary, or historical verdict.

The [first v2 S2 trial](U26_PROGRESS_2026-10-31_S2_V2_ATTEMPT1.md) now independently passes
behavior, protocol, time and overall evaluation on frozen source `35b67f8ad3`. The author and
one unchanged independent replay execute the same public child/Dialog regression: one passed,
zero failed, zero skipped. The conservative final-seal bound is 2,852.093441 seconds and the
later original-consumer custody bound is 3,092.861585 seconds, both below 90 minutes with zero
wait exclusions. The 42 complete canonical command groups, 110 visible transcript items and all
219 original consumer files remain unchanged; the predeclared generic Rust skill is read first
through the recorder. Fixed coordinates, disabled outside-press, default-feature/native build
friction and no private reclamation assertion remain explicit. This admits source-level S2 only,
preserves all v1 failures, and supplies no package, native/GPU, performance or U29 acceptance.

The [fixed-topology physical-owner slice](U27_PROGRESS_2026-10-31_PHYSICAL_OWNER.md) connects cold
dirty staging, complete frame projection and actual Node/child/Taffy ownership reuse through the
real partial-publication head swap. The source/abort/stale, exact new-input/focus, foreign pin,
post-move panic and completed-release-panic gates pass. A newly Owned Pressable regression first
fails and then follows the existing one-render detached fallback. Complete inventories and target
directory writes remain; final measurement and bounded validation receipts are recorded in that
slice, without admitting U26/U27/U29 or a new cold-author result.

The later [immutable Frame proof slice](U27_PROGRESS_2026-10-31_SEALED_FRAME.md) uses a private owner,
pre-borrow mutation revocation and exact immutable borrowed proof for the narrow Shared shape.
Only ordinary phases may replace its three Frame predicates; other product, authority, fallback
and existing lifecycle obligations remain. Constructor validation and actual phase proof/full-audit
work have separate counters. The geometry/chrome differential executes both physical and detached
paths over three successive commits. Default/diagnostics UI, facade/heap-probe, actual-adapter
resource owners, strict lint and source/format gates pass. The independent 233-check review
closes all raw profile totals and 21 frame rows: the local allocation delta is only -56 bytes,
while the full-cycle total grows 324 bytes and the snapshot-buffer residual grows 1,344 bytes.
No timing, whole-product locality, complete memory or U27 acceptance follows from this entry.

The [wrapped-Text cache-input slice](U27_PROGRESS_2026-10-31_WRAPPED_TEXT.md) rejects a real
16px-versus-64px seal-only scale regression and binds effective inputs to the actual Taffy cache.
Unkeyed refill revokes its key and active resize retains original revalidation. Final default/
diagnostics UI (1,753/1,760), facade/heap-probe (144), strict lint, source review and exact-binary
local/three-scale confirmation pass. Local measurements fall from 16,012 to six and requested
bytes from 36,503,878 to 17,175,510. Context residency and startup/all-dirty costs increase;
the complete tracked peak rises 1,835,872 bytes. Both rejected and intermediate results remain
separate in the receipt. Complete U27, release-cost and actual-host gates stay open.

The [closed mixed-input slice](U28_PROGRESS_2026-10-31_MIXED_INPUT.md) makes authoritative
resource-bearing manifests executable via internal compact assembly without a debug scene or
FlatCompat relabeling. Exact resource availability, SVG result and actual shared-scope checks
precede encoding; required M4/Metal offscreen pixels and original red/green records cover five
registered gates. Final renderer unit (267), selected neighbor conformance (21), strict lint and
source/binary custody pass. Local-mask origin/recorder and legal effect/clip lifetime corrections
retain their original failures. These are offscreen correctness results; native complete
directory/surface/present, broader resource/mixed semantics and net frame-cost gates remain open.

The later [native-manifest input slice](U18A_PROGRESS_2026-10-31_NATIVE_MANIFEST.md)
returns a complete UI-owned Window directory to the native lifecycle, with separate assembly
counters and schema 4/workload 3 receipts. Three focused owner/host and eight required-hardware
offscreen gates pass, including nonempty effects, image-mask switches and warm viewport metadata
updates. Full affected default/diagnostics/consumer/renderer tests, actual-adapter reference
owners and strict lint pass. Exact-binary three-scale observations retain the new full-frame
conversion cost; independent allocation review passes 1,356 evidence checks and explains all
tracked end blocks, including 1,344 additional scalar-observation bytes. Original oracle failures
are retained.
Actual native surface/present/completion and complete lifetime/release-cost gates stay open.

The subsequent [authored native offscreen bridge](U18A_PROGRESS_2026-10-31_AUTHORED_OFFSCREEN.md)
connects actual UI-owned native manifests to hardware submission, queue completion and pixel
readback. Its exact-binary two-logical-Window overlay/scale/close execution passes on M4/Metal
with independent visible glyph/color and unchanged-frame oracles, 1,144-input custody and reviewed
source. Probe default/heap and strict lint pass. Separate devices and texture targets do not
prove shared-device isolation or OS surface/native presentation acceptance.

The later [shared-device authored test](U18A_PROGRESS_2026-10-31_SHARED_DEVICE.md) uses one exact
Device/Queue and independent renderers. Actual TextBlobIds collide; A retirement/destruction
leaves newly submitted B pixels and live resources intact. Both hardware modes, default/heap
probe, strict lint and final exact-binary/1,145-input custody pass. This does not prove shared
atlas, in-flight retirement, device recovery, OS presentation or complete memory/cost gates.

The [closed element-state catalog slice](U27_PROGRESS_2026-10-31_ELEMENT_CATALOGS.md) omits only
six closed-schema catalog walks in ordinary phases, preserving dynamic predicates and all full
oracles. Default UI/host 1,843, diagnostics UI 1,769, facade/heap probe 144, three required-adapter
regressions, strict lint and repository gates pass. Exact-binary/1,145-input allocation observations
retain unchanged local request counts and whole-cycle +504 bytes; independent review accounts for
every final block, with a qualified scalar-layout reconciliation. This is not a CPU-time gain or
full U27 acceptance. A slot-only census and a later raw mutable-kernel escape are rejected.
The subsequent [NodeStore total-cost experiment](U27_PROGRESS_2026-10-31_NODE_STORE_EXPERIMENT.md)
does not adopt the isolated summary: three uncensored 30-execution campaigns include a release
control without UI owner samples, retain every slow pair and do not show stable sparse-edit/
total-cycle improvement across scales. Production storage/full inventories stay unchanged.

The [bounded native initial-batch owner](U15B_PROGRESS_2026-10-31_NATIVE_BATCH.md) consumes the
same prepared lifecycle and concrete typed family through the existing static publication.
Independent focused reviews close the actual-poststate, terminal owner handback, exact release,
never-bound reactivation, unpublished-registry extraction, UI preparation-stack and sibling-budget
counterexamples in their stated source scopes. The final default UI/native/render run passes
1,902 tests with one existing manual skip, including default-stack eight-root publication and
close/final exit. Earlier compiler/test failures and intermediate debugger observations remain
separate. Full native final-exit/execution-port/deadline/supervisor composition, the public
Spec/native route, real OS display, U24a and U29 remain open.

The [gallery direct-owner import slice](U15A_PROGRESS_2026-10-31_GALLERY_OWNER_IMPORTS.md)
passes 19 existing routing/navigation/asset behavior tests. Only direct dependency edges change;
all locked package identities/checksums and the remaining facade feature selection are preserved.
This is internal-consumer preparation, not a public facade/native/package acceptance gate.

The [private gallery menubar move](U15A_PROGRESS_2026-10-31_PRIVATE_MENUBAR.md) preserves the
complete implementation and eight existing oracles while removing the old public facade export.
Facade/gallery libraries pass 229 tests, retaining one 128-second scrolling case and three manual
skips; the relevant teaching policy, strict lint and repository gates pass. Platform-specific
mnemonic execution, remaining facade evacuation and public/package acceptance remain open.

The [checkbox/sidebar direct action owners](U15A_PROGRESS_2026-10-31_GALLERY_ACTION_OWNERS.md)
retain the original stable command, model isolation and redraw/notification semantics in two
frozen internal probes. Two real-input tests pass first on the old helpers; the final stronger
demo-scoped and adjacent five-test run, eight policy/docs cases, strict lint, repository gates
and focused source review pass. The earlier ENOSPC attempt remains recorded. The harness rebuilds
explicitly, so these outcomes do not establish native invalidation-only scheduling or complete
facade isolation.

The [action-first lesson disposition](U15A_PROGRESS_2026-10-31_ACTION_FIRST_RETIREMENT.md)
extracts shared-state activation/emission into the facade-only neutral corpus and actual
Button/Badge command consumption/readouts/availability into the existing recipe owner. Fourteen
Badge-owner, four public-corpus, five Command-page and five affected policy cases pass, as do strict
lint, formatting and repository gates. Exact deleted-source custody and distinct evidence limits
are retained. Retiring this single lesson does not establish public recipe or complete facade
acceptance.

The [IMUI response-owner extraction](U15A_PROGRESS_2026-10-31_IMUI_LESSONS.md) adds actual
mounted lifecycle readouts, stable edited-input bounds, idle resets, pointer anchors, drag
displacement and a positive menu-close response before lesson retirement. The original focused
six pass. A full-owner run exposes two existing picker failures, reproduced after rejecting a
shared-target stale-binary control and forcing the real unchanged baseline to rebuild. The
explicit `auto_focus = false` fix also preserves keyboard submenu entry with the existing parent
target/timer; a new actual focus assertion fails before that registration and passes after it.
Final combined execution passes 193 IMUI plus 722 UI-kit cases, with zero skips; strict lint,
repository gates and independent follow-up review pass. The rejected control, preliminary passes,
P2 finding and correction remain distinct. At that proof checkpoint, native scripts and all lesson callers remain intact.

The separate [response-only lesson retirement](U15A_PROGRESS_2026-10-31_IMUI_LESSONS.md#response-only-lesson-retirement)
consumes that owner proof without changing its twelve Rust files. Six retained example tests,
four wrapper/re-export compile checks, strict lint, registry checks/39 unit cases and repository
gates pass. Exact deleted-source/script custody and a two-entry-only registry delta are retained;
the other four lessons, dependencies and native/pixel evidence remain. This is one obsolete
facade consumer removed, not complete IMUI/facade or native acceptance.

The [gallery page owner-import slice](U15A_PROGRESS_2026-10-31_GALLERY_PAGE_OWNERS.md) preserves
complete source bodies across 125 exact context/conversion substitutions and rustfmt. The final
alias policy initially retains 366 complete cases byte-identically; an independently found AI-scan
omission is corrected explicitly. The complete default run passes 856 with two old OTP marker
failures and three manual skips; the real original policy reproduces those failures. Final 409
policy/AI source cases pass, retaining all required/invalid assertions. Both strict profiles and
repository gates pass after two optional snippets receive minimal repairs for three original
compiler errors. Exact source custody retains 853 other snippets and all 88 other test/support
files. Earlier failures and separate final scopes remain explicit; no final single 858-pass or
complete facade/native acceptance is claimed.

## Current planning checkpoint — 2026-10-29

Source baseline: `38fe6397f542007dced10b84077baed46f4dc6c1`.
The source reassessment is `docs/audits/rendering-architecture-reassessment-2026-10.md`.
ADR 0345 and U26-U29 are accepted targets, not new runtime evidence.
No GPU benchmark or Cargo test was run for the planning checkpoint.
The source contains supervised restart implementation in `crates/fretboard/src/dev/native/supervisor.rs` and `crates/fretboard/tests/native_restart_supervision.rs` from `ce3f5b9989`; the latency fixture was repaired in `38fe6397f5`.
These source facts do not close the packaged public native restart journey.

Planning-document checks:

```text
python3 tools/check_adr_supersession.py
python3 tools/check_workstream_state.py
python3 tools/check_vnext_topology.py
python3 tools/check_layering.py
git diff --check
```

Implementation checks for U26-U28 will use focused serial Cargo/nextest commands in the owning crates and actual display/GPU modes.
The [initial U26 integration probe](U26_PROGRESS_2026-10-29_GPU_PROBE.md) now exists with default-off host phase timings. Complete work/byte counters, frozen workload/budget artifacts, and diagnostics-off release measurement evidence remain required before tuning.
The [UI-owner cost slice](U26_PROGRESS_2026-10-29_OWNER_COSTS.md) adds exact-frame scalar costs
outside retained products and existing renderer counters, including actual named upload streams.
Its coverage limits remain explicit; it does not close the complete-frame-cost gate.
The [input-accounting slice](U26_PROGRESS_2026-10-29_INPUT_ACCOUNTING.md) adds schema 3 phase/request
outcomes and unchanged-present/pointer-only scenarios. Its lifecycle/report proofs are not new GPU evidence.
The [subsequent actual schema 3 receipts](evidence/u26-schema3-gpu-2026-10-30/README.md) add six
successful GPU integrations after the display state changed: local edit, unchanged present and
pointer only, each in diagnostics-on/off mode. All request/frame outcomes and extra redraws are
retained, including late callbacks. The dirty facade/lock tuple, development profile and short
sample count prevent release-campaign or observer-overhead claims.
The [version 2 all-dirty workload](U26_PROGRESS_2026-10-30_ALL_DIRTY.md) adds real root/child scene
updates and painted-background assertions with fixed keyed topology. Its one actual Metal attempt
failed before the first presentation. The workload version prevents historical versionless GPU
receipts from being treated as the same-content baseline.
The [connected scroll-results slice](U26_PROGRESS_2026-11-01_SCROLL_RESULTS.md) adds schema 5 /
workload 4 only for this opt-in scenario. Default/heap suites each pass 19 tests; the actual
required M4/Metal trio passes with glyph translation, clipping, round trip and the original
two-Window/cardinality oracles. Frozen request/frame association has source and ledger proof;
new native-surface receipts remain unexecuted. Bound-Scroll physical reconstruction remains
observed, without a locality budget or performance verdict. All original integration failures,
source reviews and exact final hardware/source custody are in its linked archive.

```text
CARGO_BUILD_JOBS=1 cargo +1.92 nextest run -p fret-vnext-render-probe --locked --offline --all-targets --test-threads=2
CARGO_BUILD_JOBS=1 cargo +1.92 nextest run -p fret-vnext-render-probe --features heap-profile --locked --offline --all-targets --test-threads=2
FRET_TEXT_SYSTEM_FONTS=0 FRET_TEXT_RELEASED_BLOB_CACHE_ENTRIES=0 CARGO_BUILD_JOBS=1 cargo +1.92 nextest run -p fret-vnext-render-probe --locked --offline --run-ignored ignored-only -E 'test(native_manifest_)' --no-fail-fast --no-capture
```

The explicit hardware selection requires an actual adapter; ordinary runs leaving these cases
ignored provide no GPU evidence. Offscreen completion/readback is separate from OS surface
presentation and the five-pair release campaign. Historical non-scroll receipts are not a
same-source performance control for the new typed composition branch.

The later [native scroll surface attempt](evidence/u26-native-scroll-surface-attempt-2026-11-01/README.md)
directly tests the current visible Window under a documented display assertion and locked console.
It creates one Metal surface and fails first drawable acquisition with `Other`: no presented
frames or admitted inputs, normal exit 1 and unchanged 1,290-input/binary identity. All raw records
and bootstrap font configuration are preserved. This is a failed native capability result,
separate from the offscreen trio, with no native presentation or timing admission.

The [controlled-text state foundation](U26_PROGRESS_2026-11-01_CONTROLLED_TEXT_STATE.md) separates
eight private editing fields without changing the current Model-backed retention or receiver
eligibility. Its original ordinary-profile build fails ENOSPC before any test. The subsequent
explicit low-storage verification omits fret-ui test debug symbols and disables incremental
cache, preserving test optimization, debug assertions and feature semantics. Commands and
outcomes remain separate from any release/performance tuple:

```text
CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 cargo +1.92 nextest run -p fret-ui --locked --offline --no-default-features --all-targets --config profile.test.package.fret-ui.debug=0 --test-threads=2
CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 cargo +1.92 nextest run -p fret-ui --locked --offline --no-default-features --features diagnostics --all-targets --config profile.test.package.fret-ui.debug=0 --test-threads=2
```

Final explicit-tuple results are focused text 79 PASS, default UI 1,764 PASS and diagnostics
UI 1,773 PASS (one manual case unexecuted per full suite), minimal facade/heap probe 104 PASS
(eight manual cases unexecuted), strict all-target lint in all three modes and repository gates
PASS. Exact sources, original failures and build-tuple limits are in the linked receipt.

The later [typed receiver and ordinary editor-custody slice](U26_PROGRESS_2026-11-01_CONTROLLED_TEXT_RECEIVER.md)
passes 75 focused owner/ingress/proposal/legacy gates, a real native-lifecycle CPU text journey and
a required M4/Metal literal-glyph/active-preedit/independent-publication/retirement oracle. Both
original GPU failures and their exact viewport/selection-oracle corrections remain preserved.
Complete default/diagnostics UI passes 1,805/1,814 tests, both default and heap-profile consumer
configurations pass 106, and strict all-target lint passes. The legacy-surface gate is FAIL:
14 categories already grow at the prior HEAD against the workstream baseline, and this slice
adds two `UiTree` type uses plus two test-only global configuration calls in two of those
categories. No scanner or rule is relaxed. Private Clone and contract review alone do not
supply the executed outcomes. Portable input/offscreen GPU does not establish native OS
text-client/IME, OS-surface presentation or the frozen release/memory campaign.

The [native text-ingress slice](U26_PROGRESS_2026-11-01_NATIVE_TEXT_INGRESS.md) connects admitted
winit values to the concrete lifecycle queue, with Runtime-owned input turns, bounded adjacent
packet completion, exact-Window redraw continuation, rebind retention and close discard. The
final Runtime/native owner suites pass 1,095/132 tests; facade/heap probe passes 106; strict lint,
format and four required M4/Metal native-manifest cases pass. Original clock, budget and capacity
REDs and fixture failures remain immutable. The tests inject winit values and initial pointer
focus: native enable/caret feedback, real OS callbacks/candidate behavior and presentation are
unexecuted. Its own-base legacy delta passes; the workstream baseline still fails in the same
14 preexisting categories, without a waiver or complete repository-policy acceptance.

The later [present-bound IME-feedback slice](U26_PROGRESS_2026-11-01_NATIVE_IME_FEEDBACK.md)
captures current paint's opaque text focus/caret, retains it with the exact present ticket and
uses only successful matching presentation in the real Window request adapter. An active
same-Window renderer-rebind regression genuinely records an unwanted Disable before the narrow
WAIT correction. Final host22 passes 145 tests, consumers23 pass 106, strict24/format25 and all
four required M4/Metal hardware26 cases pass. Default UI/Runtime07 (1,805/1,095) and diagnostics
UI08 (1,814) remain exact-source evidence. Its own-base surface delta is FAIL for one internal
UiTree type use and an alignment-document type mention; the inherited workstream gate remains
FAIL. The request/core tests inject focus,
native event values and a renderer, while hardware checks use offscreen targets. Neither proves
live OS callback/candidate behavior, native surface presentation, complete costs or U26 closure.

The [typing/IME probe slice](U26_PROGRESS_2026-11-01_TYPING_IME_PROBE.md) implements an opt-in
fixed eight-request cycle and exact corresponding-frame committed draft/mirror/edit accounting.
Ordinary text during both preedits must remain uncommitted, while post-cancel input is accepted.
Final focused07 passes six tests, including two repeated lifecycle cycles and wrong/missing
snapshot rejection that later frames cannot repair. Both full consumer configurations08/09
pass 109 tests; strict10/format11 and four existing M4/Metal offscreen12 cases pass. Own-base13
passes; inherited workstream14 fails in 14 categories. The native CLI and its Unicode glyph/
geometry/marked-state/OS journeys remain unexecuted; no workload/cost or U26 closure follows.

The [native mouse connection](U26_PROGRESS_2026-11-01_NATIVE_POINTER.md) adds exact-Window
mouse normalization and ordered input-prefix geometry through renderer rebind. Original missing
blur-cancel, returning-drag activation and resize-hit REDs remain retained. Their candidate
corrections pass all 3,225 default core/UI/Runtime/native tests, including explicit cancellation,
height grow/shrink, bounded scale/size packets and real native-value owner cases. One manual UI
case is skipped. Diagnostics UI passes 1,815. A later genuine DPI-roundtrip RED exposes missed
click/history invalidation even after scale returns; the corrected final native suite passes
178. Both final consumers pass 109 each; strict lint/format, frozen diagnostics, layering/topology
and four existing M4/Metal offscreen cases pass. All original REDs and both corrected lint failures
remain archived. Its own-base surface delta fails for one added UI test type use; inherited policy
also fails. Recorded native events, injected renderers and focused source reviews do not establish
physical OS acquisition, capture, native presentation, full costs or U26 closure.

The [independent typing state/Unicode oracles](U26_PROGRESS_2026-11-01_TYPING_ORACLES.md)
retain a genuine six-face font-coverage failure and an invalid edge-crop reference failure. The
corrected explicit eight-face tuple passes both font checks (including missing-glyph rejection)
and all five native-manifest offscreen cases on M4/Metal. The new cycle uses independent literal
mirror pixels and marked-color ink, not an exact preedit/selection/caret pixel oracle. Complete
UI passes 1,807 default/1,816 diagnostics; consumers 109 each, strict lint/format/layering/topology
pass. Own-base policy passes; inherited policy fails. Extra font costs remain part of the new tuple,
and historical six-face receipts are not matching controls.

The subsequent [exact field reference](U26_PROGRESS_2026-11-01_TYPING_GEOMETRY.md) strengthens
that same eight-request fixture: every interior field pixel matches independent literal SceneOp
composition at the same coordinates, and isolated wrong-glyph, moved-caret and widened-selection
references are rejected. Eleven reference GPU readbacks are separate from 21 native lifecycle
presentations. Seven hardware cases, both complete consumers and strict lint/format pass. Initial
compile failure and rounded-layout reference failures remain retained. Bounded v5 source review
finds no confirmed P0-P2 while preserving common-mode metric/placement/renderer limits.
No OS text-client/candidate, native surface or cost passage follows.

The [nested-overlay receipt](U26_PROGRESS_2026-11-01_NESTED_OVERLAY.md) freezes workload 6 /
schema 7 and two sixteen-request cycles through real Workbench controls. Owner focus-regression
RED/GREEN and final complete acceptance pass while preserving original import/input/geometry and
ordinary-root regression failures. The hardware fixture binds request N to actual frame N+2,
uses 32 independent literal state rows, six separate literal glyph submissions and 34 authored
completion/readbacks, ordered content/backdrop samples and byte-exact lower-scene restoration.
Final target retirement reaches zero text blobs before acknowledgment and explicit exit. Eight
required hardware cases, default/diagnostics owners, both consumers and strict lint pass; bounded
source reviews find no confirmed P0-P2. Own-base policy passes, inherited 14-category policy fails.
Source/synthetic ledger association is separate from the offscreen behavior proof; no native CLI
schema 7 OS-surface receipt, physical input/focus, in-flight release or complete costs are admitted.

The [global Theme/resize receipt](U26_PROGRESS_2026-11-01_GLOBAL_CHANGE.md) freezes workload 7 /
schema 8, actual Theme content revisions and physical metrics independently. Real child actions
invalidate the root through THEME while the root Entity is not updated. Two four-request cycles
bind actual RenderFrame N+2 to eight literal Theme/counter/size states. Four literal Renderer
submissions are separate from ten authored completion/readbacks; fixed glyph/row bands, exact
160px responsive motion, unchanged left overlap, lower-scene restore and final zero-text release
pass. Original row-edge oracle failure remains. Nine hardware cases, both consumer builds and
strict lint/format/layering/topology pass. Same-renderer common errors, synchronous in-flight
limits, native schema 8 surface export and complete release/memory/workload gates remain open.

The [unrelated-image receipt](U26_PROGRESS_2026-11-01_UNRELATED_IMAGE.md) freezes workload 8 /
schema 9 and two repeated cycles of alternating real image replacements. Actual last-frame/aggregate registry
telemetry distinguishes image delta N from target delta 0 and accepted sequence. Seven UI frames,
seven separate source copies and five standalone registered-ID projections are independently
counted. All UI bytes and viewport quadrants stay unchanged while actual image content changes;
registry/Text zero, release acknowledgment and exit pass. Eleven hardware cases, 270 renderer unit
tests, both consumers 117 each and strict lint/format pass. One original import compile failure
remains. The control shows image-generation-only global-key misses reencoding 33 quads/66 texts/
one viewport, versus zero ops on unchanged presentation; both request 48,848 geometry-write bytes.
This is an uncensored fixed-scale test observation, not a released performance or memory result.
Bounded source review has no confirmed P0-P2; native schema 9 surface, in-flight release, complete
workload/scales and allocation/copy/live-set gates stay open.

The [virtualization receipt](U26_PROGRESS_2026-11-01_VIRTUAL_RESULTS.md) freezes workload 9 /
schema 10, fixed twenty-row visibility and logical counts 100/1,000/10,000. Strict requested-frame
GPU windows, wheel translation/clipping and full restoration pass two eight-request cycles at each
scale; exact input-owner scheduling tests pass separately. Three setup plus sixteen requested UI
frames per scale and eight independent literal references remain separately counted. Source review
identifies a native setup callback/frame accounting P2, fixed by a new-frame identity wait; no real
native callback run is inferred. Original wrong-frame, pixel and fixture failures are retained.
Selected-profile acceptance passes full UI default/diagnostics 1,818 each, default-optimization
host/primitives 189, both consumers 121 each and strict default lint/format. The opt-level=0
eight-root host stack abort remains open. Final custody authenticates 842 named inputs, 26 Rust
deltas and 150 source snapshots; bounded source review retains its original P2 and source-level
resolution, with no new confirmed P0-P2. Bounded mounted/constructed rows do
not hide O(N) keys, full-root scroll fallback or 40,336-byte named geometry writes on the selected
request frames. No native schema 10 surface, release/memory campaign or U26-U29 admission follows.

The [two-Window transfer receipt](U26_PROGRESS_2026-11-01_WINDOW_TRANSFER.md) freezes dynamic B
installation after A setup, two eight-action cycles, two explicitly retained Window frames per
action and a final A interaction after B closes. The same Entity identity/state resolves A11→13
and B22 during rendering and handler execution; its sole App Resource owner drops it after final
exit. Thirty-seven UI frames (A19/B18) plus 23 independent literal frames pass full RGBA partitions,
release/text-zero/drop checks. Their readback copies are separate. Thirteen required hardware
cases, both consumer builds (122 each), strict lint and format pass on final test-only source.
Original clear/line-height reference mismatches and lint failures remain. Bounded source review,
raw source custody and archive sealing are tracked in the progress note. This does not prove native
multi-Window OS/CLI, cross-Window atomic publication, direct retired-handler invocation, exact raw
Resource slot identities, in-flight memory, release timings or actual device-loss/restart outcomes.

The [bootstrap coordinate handoff](U26_PROGRESS_2026-11-01_PREBOUND_REBIND.md) has an executed
private-production custody RED/GREEN: pending exact coordinates preserve the first surface under
foreign requests, matching consumption clears the guard, and a later binding requests fresh
surface creation under the existing lease/target-thread checks. Its sentinel is not a GPU surface;
complete native rebind and actual Device loss/quarantine/restart remain separate obligations.
Complete renderer274, required hardware13, both consumers122 each, strict lint/format and focused
source review pass. Finite custody and raw sealing are tracked in the progress note.

The [reported Device-health receipt](U26_PROGRESS_2026-11-01_DEVICE_HEALTH.md) keeps the initial
raw-handle equality and actual admission failures alongside strong shared-allocation identity.
Two required hardware cases and the same-lifecycle destroyed-device handoff pass. Custody
RED/GREEN, complete owners1,318, renderer275, both consumers122 each, hardware14+2 and strict
lint/format pass; independent follow-up closes the two custody defects. Cleanup keeps the original
namespace, while first CPU publication on an already bound pending target remains unguarded.
Raw sealing is tracked in the progress note.
The observed one blocked target and acknowledgments [0,1] are not a zero-live-set or supervisor
restart claim. No native surface, physical reset, release-cost or full-memory gate is admitted.

The [initial CPU publication fence](U26_PROGRESS_2026-11-01_INITIAL_DEVICE_HEALTH.md) retains a
real required-adapter RED where B authors after reported Destroyed, then checks the exact target
before scope/root allocation and the entire staged family before publication. Focused known-None,
primary error, heterogeneous rollback/retry and panic tests pass. A subsequent actual recovery
FAIL exposes terminal Fatal target custody. AdmissionFailed now retains the original target and
returns the same owner's terminal handoff. Five Runtime/four host focused, owners1,327,
UIdefault1,809/diagnostics1,818, both consumers122 each, hardware15 and strict lint/format pass;
independent final review closes the findings. No native OS/supervisor, physical reset or cost/memory
gate follows from these checks. Raw original failures and final source custody remain in the receipt.

The [borrowed node-work slice](U26_PROGRESS_2026-10-29_NODE_WORK.md) counts actual tree-operation
invocations through temporary phase borrows; complete inventory visits, copies and live sets remain open.
The [retained-inventory observations](U26_PROGRESS_2026-10-29_INVENTORY_VISITS.md) instrument four
named predicate scans in the existing post-phase audit, preserving short-circuit admission. They
do not cover every earlier/nested field or directory, nor physical CPU memory traffic.
The [construction/storage slice](U26_PROGRESS_2026-10-29_CONSTRUCTION_STORAGE.md) observes actual
detached mount/shell operations and O(1) container capacities at named ownership boundaries.
Capacity and logical slice payload bytes do not establish allocator totals or a complete live set.
The [memory-tool follow-up](evidence/u26-memory-tools-2026-10-30/README.md) retains another failed
external recorder attempt and a successful standalone pinned DHAT release experiment. The latter
proves a standard allocation/free counter and profile path, without a Fret dependency or new
owner/live-set measurement. It does not admit U26 or change the release-timing requirements.
The subsequent [public Fret DHAT pilot](U26_PROGRESS_2026-10-30_DHAT_PILOT.md) passes 64 measured
cycles and 128 public UI updates through close/final-exit. Its process-wide Rust heap totals and
standard profile are archived with exact source/lock/binary identity; public-ID assertion overhead,
reallocation semantics and nonzero residuals are disclosed. It remains feasibility evidence and
does not provide owner attribution, native/GPU memory, RSS, timing or U26 memory-budget admission.
The [optional probe heap-profile slice](U26_PROGRESS_2026-10-30_HEAP_PROFILE.md) uses that same
standard DHAT facility behind explicit feature/CLI admission. Default/feature tests and strict lint
pass, and CLI preflight preserves existing output. Failed redraws retain heap observations even
without a presented frame. Native frame profile execution is still unverified; unprofiled timing
builds must omit the feature, and per-owner/native/GPU/copy/live-set gates remain open.
The [row-scaling trial](U26_PROGRESS_2026-10-30_CPU_SCALING.md) executes three injected-backend
scales with the same workload and existing UiWork schema. Local edit still invokes root/child
authoring and rewrites all 408/4,008/40,008 records. An initial teardown-boundary error and missed
review finding remain archived; the corrected consuming final-exit series passes. It is one
profiled structural trial per scale, not the native/GPU, exact-element or release-timing campaign.
The [default-environment characterization](U26_PROGRESS_2026-10-30_DEFAULT_ENVIRONMENT.md)
isolates Theme/font legacy-global observation indexes as sufficient for early retained-tree
rejection in a real typed-View fixture. The intact product refuses the local shell and still
paints/shuts down normally. Default/diagnostics targeted proofs, 56 neighboring tests and strict
UI lib/test lint pass; production ownership/invalidation migration is still required.
The [scoped environment foundation](U26_PROGRESS_2026-10-30_SCOPED_ENVIRONMENT.md) verifies Runtime
Resource declarations, nearest scoped resolution, immutable capture and exact dependency identity.
Its sealed Theme capture copies static OpenType labels into inline/heap storage after independent
review exposed the original Clone provenance error. Nine environment tests and the adjacent Theme
and fallback checks pass. This is not phase/cache cutover or selective-publication admission.
The [owned font-tag follow-up](U26_PROGRESS_2026-10-30_TEXT_TAG_OWNERSHIP.md) replaces raw labels in
both portable settings with sealed inline/heap-owned values. It removes the intermediate
Theme-only copier and preserves the string wire format and renderer's best-effort interpretation.
This proof concerns nested label data, not complete UI, Resource invalidation or backend lifetime.
The [published environment cutover](U26_PROGRESS_2026-10-30_PUBLISHED_ENVIRONMENT.md) now carries
captured Theme/font data through authoring and phases, records both optional dependencies per
placement, rejects stale presentation products, and invalidates virtual-list extents/row handoff
by exact environment identity. Input and its geometry deliberately consume the current immutable
snapshot until the existing publication boundary; native coalesced clicks prove that a Resource
update cannot strand the next event. Absent legacy Pressable/hover lookups no longer allocate typed
state, while a real legacy callback still executes and keeps inventory incomplete.
The [clean selective-authoring follow-up](U26_PROGRESS_2026-10-30_SCOPED_CPU_SCALING.md) observes
root/child renders 0/1 and no full-root fallback at each row scale, but still writes every record,
clones the preserved shell, and runs four complete phase inventories. The
[cold-kernel storage correction](U26_PROGRESS_2026-10-30_KERNEL_FOOTPRINT.md) independently reduces
inline kernel size from 3,608 to 992 bytes and records whole-profile Rust heap peak bytes
843,746,075 → 634,977,083 with the same operation/allocation-event counts. Those injected-backend
structural/heap receipts do not admit actual GPU, release timing, owner budgets or U27 locality.
The [per-frame heap boundary](U26_PROGRESS_2026-10-30_FRAME_HEAP.md) subsequently measures the
same workload through enqueue/drive return: local edits allocate 9.36/86.96/1,029.18 MB at the
three row scales, while unchanged/pointer frames also grow with mounted content. This is process
allocation including the injected backend and harness, not exclusive owner or copied bytes.
The [measurement protocol v1 draft](evidence/U26_MEASUREMENT_PROTOCOL_V1.md) predeclares sampling,
accounting, reference-device latency, directory/byte, and live-storage targets. Its admission tuple,
complete counters/workloads and actual comparison runs remain open.
The [source-author protocol](evidence/U26_SOURCE_AUTHOR_PROTOCOL_V1.md) fixes tasks and evaluator
rules before trials. [S1 attempt one](evidence/u26-source-author-s1-2026-10-29/README.md) failed public
component/listener composition on independent replay; its 16.08-minute upper bound did not exceed
the budget. A separate lifecycle-only test passed and is not S1 completion. S2's required public
keyboard ingress remains unavailable. These are source-level feedback, not U24a or U29 passage.
The subsequent [public key-press implementation](U26_PROGRESS_2026-10-29_PUBLIC_KEYBOARD.md) supplies
that specific TestApp operation with owner proofs. It preserves the original preflight and does not
declare S2 admitted before a fresh public composition/evaluation confirms the complete task.
The [neutral public composition slice](U26_PROGRESS_2026-10-29_PUBLIC_NEUTRAL.md) directly exposes
the existing target primitives and executes maintainer counter/Dialog fixtures. It also refreshes
the public focus observation on republication. Initial zero-state observation and fresh cold authors
remain separate open requirements; the original failed S1 receipt is unchanged.
The subsequent [initial-observation slice](U26_PROGRESS_2026-10-30_INITIAL_OBSERVATION.md) obtains
startup IDs from the same accepted atomic batch, with no extra render. It retains the original
red characterization and failed disk-full diagnostics build; final diagnostics UI tests (1,595),
non-diagnostics startup tests (6), facade owner tests (73), public behavior tests (2) and strict
lint/facade gates pass. Review follow-ups are resolved; fresh independent authors remain a separate
requirement, with no change to the original task budgets or failed S1 result.
The fresh [S1 attempt two](evidence/u26-source-author-s1-2026-10-30-attempt2/README.md) then
passed the executed public 0→1→2 counter, close and final-exit journey on a new source baseline.
It remains source/path-dependency evidence: U24a repeats the applicable tasks with package
artifacts, S2/S3 are separate tasks, and this does not close U26 measurement or U29.
The first [fresh S2 source trial](evidence/u26-source-author-s2-2026-10-30/README.md) independently
replays its final dynamic-child/nested-Dialog sequence successfully but fails protocol completion
because the mandatory author report was not delivered. Its original Tab/compile failures and
coverage limits remain explicit; the final green test does not pass S2 or waive a fresh trial.
The [release startup correction](U26_PROGRESS_2026-10-30_RELEASE_STARTUP.md) moves initial-root
designation out of a debug assertion. A new release replay of the unchanged S1 consumer passes;
the original default-profile S1 evaluation is not reclassified. Owner tests also exercise release
root rejection and static-batch custody. This is a startup correctness repair, with complete U26
release workloads, allocation/live-set coverage and sampling still open.
The [public Keymap supply](U26_PROGRESS_2026-10-30_PUBLIC_KEYMAP.md) exposes `Binding` and canonical
App `KEYMAP` in the existing command module. A public-only consumer executes forward/reverse Tab,
Enter/Space publication, close and exit; its command rustdoc also compiles. This closes one
explicit-provision gap without adding defaults or passing a fresh S2 author/evaluator trial.
The [second S2 source trial](U26_PROGRESS_2026-10-30_S2_ATTEMPT2.md) independently replays the
explicit keymap, dynamic children and Dialog, but fails the required surviving-nonzero-state proof
and has incomplete final raw/monotonic records. Preserve it as failed evidence; a new trial is
required rather than repairing or reclassifying this one.
The first [S3 source trial](evidence/u26-source-author-s3-2026-10-30-attempt1/README.md) independently
replays its complete public contribution/managed-Subscription/conflict/prepared-uninstall/reinstall
regression once with `CARGO_TARGET_DIR=/Users/frankorz/codes/rust/fret/target CARGO_BUILD_JOBS=1 cargo +1.92 nextest run -j1
--offline --locked --manifest-path Cargo.toml` from its consumer directory. Its conservative
20m40s is within budget and all replay inputs stay unchanged. Missing original setup command clocks
fail the strict protocol; reconstructed setup raw-output provenance stays unverified. The archive
keeps both direct retained-visible-UI uninstall failures and the accepted public preparation
sequence. Neither source-level S3 nor U24a is passed by that green behavior result.
The [second S3 source trial](evidence/u26-source-author-s3-2026-10-30-attempt2/README.md) subsequently
passes the required source-level gates under the independent verdict `pass_with_disclosed_deviation`.
Its one exact offline/locked replay passes and all 313 original files remain unchanged. Complete
canonical command evidence includes the failed first read before the parent saved the prompt;
the individual provisioning promise is failed, without silently upgrading it to fulfilled. The
evaluator accepts the required behavior/public-only/no-guidance/record/time gates in 22.292481
minutes, with explicit public observation retirement and no U24a/native/GPU or U29 inference.
Existing commands below are historical evidence or reusable gates, never proof that the new probe has run.
Full workspace checks remain a final integration/release requirement; do not run them merely for this documentation change.

### U26 current-source native release attempt

The [optional fixed-font follow-up](U26_PROGRESS_2026-10-30_FIXED_FONTS.md) adds explicit bundled
source preparation. Set `FRET_TEXT_SYSTEM_FONTS=0`; diagnostics also require
`FRET_TEXT_FONT_TRACE_ALL=1`. Its opt-in actual-adapter test validates allowed probe characters and
a real missing-glyph rejection. Native fixed-font frame export and timing remain unverified; no
locked-state surface retry or historical baseline reclassification is inferred.

The separate [current-source native release attempt](evidence/u26-native-current-2026-10-30/README.md)
builds from clean `acaf6b25a4` but fails surface acquisition before any frame. Preparation observed
an unlocked console, while invocation observed it locked. That transition permits no successful
native/GPU or timing claim; the failure receipt is retained without a repeated locked-state run.

### U28 complete-frame cache ordering

The [cache-order receipt](U28_PROGRESS_2026-10-30_CACHE_ORDER.md) retains the old-order runtime
failure and the corrected real-adapter owner regression. The focused command is
`cargo +1.92 nextest run -j1 --locked --offline -p fret-render-wgpu --lib -E 'test(chunk_frame_cache_hit_precedes_assembly_and_failed_miss_preserves_cache)'`
with `CARGO_BUILD_JOBS=1`. The final 259-test renderer library suite and strict all-target Clippy
pass; nine existing FlatCompat conformance results remain distinct from chunk pixel and timing
evidence. This closes one redundant cache operation, not U28 or a performance budget.

### U28 adjacent text batches

The [text-batch receipt](U28_PROGRESS_2026-10-30_TEXT_BATCH.md) records an actual old-production
runtime failure, eight actual-adapter pixel cases in one test, two encoding/plan owner tests,
and a marker-guard mutation that fails at runtime before exact restoration. The final renderer
library reports 261 passes and selected conformance reports 21; older fixtures retain no-adapter
returns. Strict all-target renderer Clippy passes after the retained Copy/clone lint failure.
Formatting and document/layering checks pass. The [raw archive](evidence/u28-text-batch-2026-10-30/README.md)
retains final sources separately from historical preparatory patches. These are correctness and
structural batching observations, not net-performance or complete U28 acceptance.

### U27 initial custody and description experiment

The [historical allocation-stack intake](evidence/u27-historical-heap-attribution-2026-10-30/README.md)
only analyzes the existing multi-scale frame-heap archive; it runs no new workload. Disjoint
program-point totals distinguish actual allocation sites without assigning exclusive owner/copy
bytes or per-update proportions. A warmed, fixed-scale local-update profile remains the next
attribution step; this intake selects neither description layout nor mutable-kernel strategy.

The later [single local-update profile](U27_PROGRESS_2026-10-30_LOCAL_UPDATE_HEAP.md) isolates one
warmed 1,000-row enqueue-through-drive interval. All 577 program points sum exactly to the frame's
86,955,512 bytes / 77,129 events; 45 manually checked, disjoint sites distinguish shell buffers,
mixed record slots, new kernels and layout/scene work. Default/heap suites each pass 15 tests,
the separately selected ignored profile passes, and strict all-target/all-feature probe Clippy
passes. The [raw bundle](evidence/u27-local-update-heap-2026-10-30/README.md) retains commands,
source/lock, profile, independent review and fixed-point arithmetic. It is injected-backend
allocation evidence, not full live-set, copied-byte, timing or U27 completion evidence.

The [test-only U27 receipt](U27_PROGRESS_2026-10-30_STORAGE_EXPERIMENT.md) distinguishes current
partial-candidate failure safety from two offline description layouts. The actual selective source
still clones and remounts the preserved shell. The experiment reports explicit payload/reference/
directory operations with capture, mutable kernel and total-frame costs excluded; it selects no
production representation and removes no audit.

```text
CARGO_BUILD_JOBS=1 cargo nextest run -j 1 -p fret-ui --no-default-features --lib \
  --config profile.test.package.fret-ui.opt-level=0 --locked --offline --no-fail-fast
CARGO_BUILD_JOBS=1 cargo nextest run -j 1 -p fret-ui --no-default-features --lib \
  --config profile.test.package.fret-ui.opt-level=0 --locked --offline --run-ignored only \
  -E 'test(u27_description_storage_scaling_experiment)' --no-capture
```

The [raw bundle](evidence/u27-storage-experiment-2026-10-30/README.md) retains final ordinary and
diagnostic checks, the three-scale manual output, earlier fixture failures and independent review.
These test-profile observations establish neither U26 release campaign admission nor U27 completion.

### U27 first production description sharing

The [shared-description slice](U27_PROGRESS_2026-10-30_SHARED_DESCRIPTIONS.md) replaces the sole
record store, clean shell materialization and owned phase escape with exact-placement blocks and
borrowed pins, while retaining new UiTree/kernels and full audits. Six focused owner tests and
1,615 non-diagnostics UI library tests pass; probe default/heap suites each pass 15. One exact
prebuilt 1,000-row profile requests 71,085,504 bytes / 77,156 events with zero preserved clones,
4,007 shared payloads and two blocks. The corresponding older isolated profile is 86,955,512
bytes / 77,129 events. The [receipt](evidence/u27-shared-descriptions-2026-10-30/README.md) retains
all original compiler/import/fixture failures and records the stronger new binary/source custody.
Tracked-only peak/end exclude the preexisting shared root; no live-set or timing improvement is
inferred. The diagnostics suite adds 1,624 passes; both strict UI lint modes, strict probe lint
and document/layering/format checks pass. A separate three-scale full-cycle run preserves the
1,000-row all-dirty requested-byte/event increase alongside the local improvement; no budget is
retroactively admitted. Final source, raw archive and comparison identities belong to the receipt.

### U26 child-local Dialog first-overlay repair

The [bounded owner correction](U26_PROGRESS_2026-10-30_CHILD_DIALOG.md) consumes fresh overlays
from a validated single-hole nested patch through the existing mount/commit path. Public and
owner actual runtime reds become green; the current facade reports 91 passes, and neighboring
publication/Resource suites each report 63 without/with diagnostics. Strict owner/facade lint and
format/document/layering checks pass. The [raw receipt](evidence/u26-child-dialog-2026-10-30/README.md)
retains the old guard, concrete PlacementPlanMismatch runtime failure and exact repaired-source
restoration. Current-overlay fallback remains pre-authoring; S2 attempt five stays overall FAIL.

### U27 partial-publication kernel custody

The [kernel slice](U27_PROGRESS_2026-10-30_KERNEL_CUSTODY.md) now passes real same-Box/warm-blob
commit, fresh geometry, source abort/staleness, forged-plan rejection and actual postcommit-fence
owners. The initial 664,675,624-byte per-node attachment regression is preserved; the corrected
same-workload profile requests 67,793,456 bytes / 73,159 events with 611 PP sums closed and unchanged
48-file/executable custody. Three scales preserve local reductions and whole-update Node-growth
costs. Final corrected checks include 21 focused owners, 87 diagnostics neighbors, 106 facade/heap
probe tests and strict all-target owner/facade/probe lint. Earlier unfiltered UI 1,634 and selected
diagnostics 1,641 passes are explicitly distinguished from the final focused correction. New
UiTree/Node/layout/topology, extra batch attachment/Pending traversals and all phase inventories
remain; automatic backend cleanup/full live sets/actual-host release timing and complete U27 are
unproven. The [raw receipt](evidence/u27-kernel-custody-2026-10-31/README.md) retains negative and
corrected profiles, source/binary tuples, bounded mutation/restoration, reviews and failures.
A separate native/renderer intake identifies service-backed retirement of unselected dirty kernels
as the next repair; positive-refcount entries are outside the released-entry LRU's protection.

### U27 renderer-service retirement

The [resource slice](U27_PROGRESS_2026-10-31_RESOURCE_RETIREMENT.md) closes the demonstrated old
product release gap in ordinary partial/complete/full replacement and close owners. Actual dirty
release and two-Window retry reds are retained; 25 local/custody and nine close/custody owner cases
pass after correction. Selected all-target UI runs pass 1,716 without diagnostics and 1,725 with
it, and strict UI lint passes in both modes. Required-adapter tests balance duplicate/distinct
real Renderer references before destruction and through NativeLifecyclePort republication/close.
These are Apple M4 / Metal resource-service proofs with injected surface/render/present hooks,
not actual GPU submission/presentation. The wider consumer/native batch records 2,136 passes,
three unchanged README-policy failures and five manual skips; original inputs/failures remain.
The wasm host test target compiles; browser execution, complete resource/memory budgets and U27
physical locality/maintained-proof obligations remain open. The [receipt](evidence/u27-resource-retirement-2026-10-31/README.md)
records source/command/review boundaries and final check results.

The follow-up [physical-owner design intake](U27_PROGRESS_2026-10-31_PHYSICAL_OWNER_DESIGN.md)
records the next bounded admission: fixed topology and child sequence, independent dirty payload,
post-swap installation, and the existing post-publication layout gate. Its [read-only evidence](evidence/u27-physical-owner-design-2026-10-31/README.md)
confirms that same-tree preparation mutates SlotMap/frame/Taffy/interaction owners and cannot be
treated as rollback-safe. No implementation, layout-equivalence result, or locality budget is
claimed by that intake.

### Planning review and checks

Six native Codex review lenses covered coherence, feasibility, scope, product value, interaction design, and adversarial cost assumptions.
Cross-provider review was not used under the repository's Codex-only instruction.
The review resulted in these corrections:

- Removed remaining V1 patch-execution/publication branches; future patch enablement has its own package gate.
- Split U18a native and U18b browser receipts, preserving mandatory browser proof before final deletion/release.
- Kept full docking in U21/final validation instead of making it a circular early U29 prerequisite.
- Limited U22 and facade consumer retargeting to retained journey-backed roots after disposition, rather than porting the whole old catalog.
- Made U26 cold-author feedback a prerequisite for U15a's final freeze, while allowing API implementation to proceed first.
- Added directory/reference/retirement budgets, all-update accounting, predetermined paired sampling, and measured GPU-completion/host-presentation gates.
- Allowed negative U26 evidence to trigger early Simplify/Narrow, and made cold-author time budgets veto Continue.

All retained findings were resolved within the authorized planning scope; planned U26 measurement and U27 representation selection remain implementation work, not claims of completed evidence.
The alternative of implementing docking early was not selected because it would enlarge the pre-investment scope; the final V1 docking requirement remains.

Validation for this documentation/ADR-graph change used Python 3.13 where tomllib is needed:

- ADR supersession/amendment graph: passed.
- Existing ADR checker suite: 19 tests passed, including multiple explicit amenders.
- Workstream state: 5 manifests validated.
- Layering: 104 package roles checked.
- vNext topology: 105 packages classified, 22 app-only CI profiles checked.
- Skill anchors/symbols: 19 skills checked.
- Changed Markdown local links: no missing file targets.
- `git diff --check`: passed.

The system `python3` resolves to 3.9.6 and cannot import tomllib; rerunning the two affected graph checks with the installed `python3.13` succeeded without changing project dependencies.
No Rust production implementation, Cargo test, GPU benchmark, or public performance claim is part of this checkpoint.

### Dependency modernization and modularization gates

Apply the [execution rules](DESIGN.md#dependency-modernization-and-modularization) with U26 and the plan's [cost protocol and decision budgets](../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md#cost-protocol-and-decision-budgets).
These are acceptance requirements; this amendment records no U26 measurement or implementation completion.

Each dependency receipt records old/new pinned versions, the selection reason, affected APIs, transitive dependencies, features, targets, toolchain requirements, and exact commands/outcomes.
Compare the real U26 baseline and candidate before optimization using the fixed tuple/protocol; record both source/lockfile identities and any separately characterized toolchain change.
Archive work counters, diagnostics-off release timings, actual-GPU completion/presentation evidence, and limitations; pin the accepted graph before subsequent optimization comparisons.
Compilation alone is not behavior evidence.

| Dependency change | Required behavior evidence |
| --- | --- |
| wgpu patch first; larger upgrades remain allowed | Actual new-host frame/pixel/resource/surface/presentation behavior, device recovery, and close on affected native/web profiles. |
| winit beta in its own unit | Display-backed event scheduling, multi-Window lifecycle, IME/focus, and target release ordering. |
| taffy layout semantic change in its own unit | Constraint sizing, reflow, scroll/virtualization geometry, and preserved hit/focus regions. |
| parley text semantic change in its own unit | Shaping, fallback/bidi, wrapping, selection/IME geometry, clipping, and text pixels. |

Each module-split receipt identifies old/new owners, state/handoff contracts, cutover consumers, and deleted implementation paths.
Run focused owner behavior tests and the existing layering/topology gates; rerun affected real-host correctness/cost scenarios when the frame path changes.
The plan's proof boundary still applies: scripts orchestrate and validate artifacts, while Rust and compiler-backed tests prove semantics.
Missing required environments or measurements remain unverified.

## Historical implementation receipts

The dated entries below report their own source baselines and original acceptance scopes.
Current TODO/MILESTONES and implementation alignment determine what remains open today.
They must not be read as claims of measured whole-frame incrementality or final host completion.

### U13 native lifecycle rebind progress — 2026-09-03

[`U13_PROGRESS_2026-09-03_LIFECYCLE_REBIND.md`](U13_PROGRESS_2026-09-03_LIFECYCLE_REBIND.md) records
implementation baseline `cac8031bbe`. A renderer `RebindRequired` result now travels through a
distinct lifecycle outcome without setting sticky runtime recovery. The native composition starts
an exact `Rebind` release, waits for its acknowledgement, recreates the renderer binding for the
same logical Window and OS binding, and requests another redraw. A real hidden-window smoke with an
injected backend proves two surface creations, three render attempts, two committed presents, and
successful close/destruction after the rebind; a headless regression proves that a resize arriving
while release is pending is applied only to the fresh binding. Normal close and release-timeout
custody remain green. Real-wgpu device recreation and the remaining U13 product boundaries remain
open.

### U13 acknowledged rebind custody progress — 2026-09-03

[`U13_PROGRESS_2026-09-03_REBIND.md`](U13_PROGRESS_2026-09-03_REBIND.md) records implementation
baseline `73ffc26338`. `NativeRenderDriver::rebind` now requires an exact acknowledged
`SurfaceReleaseDisposition::Rebind`, preserves the logical target identity, advances the binding
generation, and rejects released coordinates. Reversible bind rejection aborts the new lease and
remains retryable; backend panic remains quarantined without resetting release state. The host
package passes 72/72 nextest tests, including 12 focused render-driver boundary tests, strict
clippy/rustdoc, formatting, and diff checks. This is a driver-level custody proof using an injected
backend; lifecycle/event-loop integration is recorded by the newer lifecycle-rebind shard below,
while real-wgpu surface/device recreation remains open.

### U13 native failure-custody progress — 2026-09-03 (historical baseline)

[`U13_PROGRESS_2026-09-03_FAILURE_CUSTODY.md`](U13_PROGRESS_2026-09-03_FAILURE_CUSTODY.md) records
the real-owner failure boundary through implementation baseline `13a13fe24d`. The same
process-main-thread hidden OS Window now runs explicit normal-close, release-timeout, and injected
`RebindRequired` modes. Timeout observes one pending backend release poll, then recovery while the
OS Window, exact native binding, and lifecycle Window remain retained; at this historical baseline,
device-loss classification recovered after one committed present without beginning release or
dropping the Window. The host
package passes 68/68 nextest tests, strict clippy/rustdoc, formatting, and workflow syntax. All
three display modes are sequential hard gates in the isolated `macos-latest` job; hosted execution
remains pending until CI runs the commit. This is historical failure-custody evidence at
`13a13fe24d`; the current device-loss behavior is recorded by the lifecycle-rebind shard above.
Real-wgpu composition, remaining native services, dynamic public Windows, and supervised restart
remain open. The preceding successful display journey is recorded
in [`U13_PROGRESS_2026-09-02_DISPLAY_SMOKE.md`](U13_PROGRESS_2026-09-02_DISPLAY_SMOKE.md).

### U13 display-backed native host progress — 2026-09-02

[`U13_PROGRESS_2026-09-02_DISPLAY_SMOKE.md`](U13_PROGRESS_2026-09-02_DISPLAY_SMOKE.md) records the
real hidden-Window journey through implementation baseline `4e123f4dde`. The process-main-thread
winit owner creates one invisible OS Window; the injected backend borrows and validates real window
and display handles, first and resized frames present through the shared lifecycle, and an
OS-delivered `480 × 320` physical resize produces one exact renderer metrics update. Close observes
the Window retained through one pending release poll, accepts destruction only after the ready
acknowledgement, and proves Closing/stale bindings cannot resize or touch renderer metrics. The
three affected packages pass 1,176/1,176 tests across 39 binaries plus workspace check, strict
clippy/rustdoc, formatting, layering, topology, workstream, ADR, retained-state, skill, and workflow
syntax gates. The display command passes locally and is wired as an isolated hard-gated
`macos-latest` job; hosted-runner execution remains pending until CI runs the commit. U13 remains
open for real-wgpu composition, rebind/device-loss/release-timeout custody, remaining native
event/service producers, dispatcher acknowledgement, dynamic public Windows, and supervised
restart. The preceding metrics checkpoint remains recorded in
[`U13_PROGRESS_2026-09-02.md`](U13_PROGRESS_2026-09-02.md).

### U12 completion audit — 2026-08-21

[`U12_COMPLETION_AUDIT_2026-08-21.md`](U12_COMPLETION_AUDIT_2026-08-21.md) records the six U12
scenarios against implementation baseline `eb194767c4`: 24/24 `fret-render` tests, 368/368
`fret-render-wgpu` tests, including the backend-neutral resource/service port and
lease-dominated surface-compatible bootstrap, wasm checks, strict package clippy,
topology/layering gates, and the zero-direct-`fret-render-core` dependency proof all pass. The
concrete adapter uses only the backend-neutral contract and does not import winit. The audit
explicitly records the independently reproducible untouched `fret-chart` slider failure
encountered by the full workspace nextest run; it is not attributed to U12.

### U9c completion audit — 2026-08-21

The goal-backward audit in
[`U9C_COMPLETION_AUDIT_2026-08-21.md`](U9C_COMPLETION_AUDIT_2026-08-21.md) maps all seven plan
scenarios to production paths and behavior evidence. U9c is complete. Ordinary placement rendering
is the only vNext row-construction authority; exact code-free products own active, bounded detached,
geometry, key, extent, command, and membership state; warm cache/index paths perform no retained
membership scan; and the ready-source queue performs no idle all-source walk.

The completion boundary remains fail-closed. Resource-bearing rows stay active-only until an exact
service-release receipt exists, and unsupported preserved-shell shapes choose the full-root path
before placement author code. The migration-only retained callback and mini-reconcile remain a
runtime-visible old-generation blocker whose physical consumer-zero deletion belongs to U9b.

### Nested preserved-sibling selective publication — 2026-08-21

The lifecycle now selects the smallest current placement closure covering one exact invalidation
batch. A nested closure may publish without rerunning the Window-root authoring route when the
current product has one code-free base layer, tree and frame topology agree, and the complete
physical source subtree occupies exactly one hole. The UI owner captures a sealed sibling shell
before taking the placement route, fills that hole with the fresh patch, and carries preserved
Handler, Subscription, interaction, canonical-key, and VirtualList products into the same detached
candidate. Runtime preparation, one head swap, route reanchoring, exact source retirement,
VirtualRow handoff, and post-retirement source activation reuse the complete-root transaction.

Focused regressions prove two consecutive nested frames render only the source placement, preserved
handlers still dispatch through current membership, VirtualList range/key/extent/command state stays
exact across publication identities, and an author rejection keeps the old head plus invalidation
retryable. A current overlay shape falls back before placement author code and reruns the complete
root, so unsupported topology cannot create a partially selective product. Broader shell shapes
retain that verified fallback. Resource-bearing rows remain active-only rather than entering
service-free detached custody. Physical deletion of the migration-only retained callback and
mini-reconcile belongs to U9b.

### Counted placement authoring-route custody — 2026-08-20

Every ordinary View placement now retains one counted typed authoring route outside its code-free
Window product. Runtime registration binds the exact Window, candidate publication, placement,
Entity, and Entity lifetime-domain origin; invocation requires a fresh admitted render attempt,
revalidates the live placement owner and Entity, and enters an active-execution lease. The route does
not retain the Entity itself. UI lowering and initial, ordinary, and reconstruction publication paths
own complete route sets. Healthy close and shutdown require exact route/product coverage, while
fail-closed recovery teardown validates every route still present and permits only exact routes that
were already released by an earlier cleanup step. Initial startup reserves destination route-map
capacity before the head commit, so postcommit installation performs no new allocation. At that
checkpoint this closed route custody and teardown, not selective placement authoring; the lifecycle
adapter still rebuilt the Window shell.

### ExtensionPoint decode hardening — 2026-08-19

The owner-crate retained-entry decoder and placement-scoped View observation now use one hardened
decode boundary rather than two safety levels. Both validate exact scope/provider/local identity,
hold one counted provider execution lease, catch custom `Deserialize` panic, preserve an outer
first-fault reservation, and release accounting before resuming the original payload. Without an
outer reservation, decoder panic publishes the exact provider and local key and poisons that owner.
Normal malformed JSON remains an ordinary typed author error. Second-validation failure and public
wrapper destruction isolate decoded-value Drop panic before releasing the lease, so neither path can
double-unwind or leave active-execution census residue.

### Current slice amendment — 2026-08-18

The diagnostics feature is now observational when no debug telemetry was retained. Compiling
`fret-ui/diagnostics` no longer makes an otherwise sealed product incomplete, while a tree that
actually enabled pointer-bearing debug recording remains a sticky `TreeField` blocker. CI runs
explicit diagnostics-off and diagnostics-on `fret-ui` profiles before the remaining workspace
packages, so dev-feature unification cannot silently choose the lifecycle semantics under test.

Dialog dismissal now shares the typed activation request boundary instead of committing its own
partial batch. Command availability, receiving-protocol/sink support, and exact focus membership are
preflighted together before the frozen command-then-focus drain. Outside press with a command plus
unsupported focus applies zero command effects and zero provenance; an Escape dismissal requesting
a disabled command is an ordinary `ActionFailed`; the existing injected post-acceptance drain fault
still preserves the exact command prefix and first recovery reason.

Window publication preparation now completes placement ranks, subscription indexing, handler
membership, dependency copies, and every cleanup-result allocation before it removes an omitted
candidate placement. An injected late subscription-index failure leaves both retained and omitted
candidate placements addressable until ordinary abort fences and reaps their exact owners; the
entity reverse index, Window head, and restart state retain no residue. Successful preparation still
reclaims an omitted candidate only after the complete preflight succeeds.

The landed U9c production sequence now includes the following slices. `ViewCx::virtual_list`
validates the complete key and extent specification before any row code, lowers one deterministic
bounded active window
through the exact placement render attempt, and retains only a code-free `VirtualWindowProduct`
bound to the publication, placement, and list element. That immutable product now owns the rendered
range, axis/measure/key-cache and extent policy, plus shared exact active-row membership. Published
prepaint resolves it by sealed element, item count, and data revision, ignores a deliberately stale
retained kernel range, and computes requested-range coverage from the committed membership. A window
shift queues only the current list placement; a stale or missing product fails closed, and the bound
vNext path cannot fall through to the retained callback/mini-reconcile or nearest-cache-root
fallback. Independent products for two placements of the same Entity, exact one-placement
retirement, row-panic old-head preservation, exact prepaint scheduling, and stale binding rejection
are proven. A warmed 10k-key regression performs one exact product lookup with zero misses, bounded
membership probes, zero retained-subtree scan roots/nodes, and only three active row renders. The
fifth slice captures a code-free render seed from the exact current product immediately before an
ordinary Window draft begins. The next normal View render consumes the latest prepaint-requested
range only when element, placement, item revision/count, keep-alive, and geometry policy still
match. Item-revision drift and replacement placement reject the seed before row construction, while
a seeded row panic leaves the old publication current under structured recovery. This closes the
prepaint-to-normal-render handoff through Window-level republication, not final isolated placement
rerender. The sixth slice makes measured extent authority explicit: `VirtualListMetrics` advances a
code-free extent revision only for geometry changes, indexed measurements use a shared copy-on-write
snapshot, and the current publication captures the exact measurement index together with the seed.
The next detached draft adopts that snapshot before row construction; a prepaint revision drift
rejects the stale requested range while preserving the newer measured index and revision for the
replacement. This closes the measured-extent handoff, not the complete mutation/keep-alive matrix
or final isolated placement rerender.
The seventh slice seals the complete explicit key array into the product and render seed, rebuilds
one exact key-to-index map, remaps a surviving requested Window after insert/remove/reorder,
preserves keyed measurements, and includes normalized pins in active membership. Same-revision key
drift, including `VisibleOnly` fixed/known configurations, rejects before row code. A warmed 10k
mutation regression proves bounded row construction, exact index lookup, measurement continuity,
zero retained-subtree scans, and no parent-pointer repair. The eighth slice separates typed
VirtualList command identity from shared base-handle telemetry. The thirteenth slice completes that
handoff with a non-reused `(handle namespace, sequence)` identity and an exact publication receiver
watermark. Candidate placements cannot consume a command before publication; registered placements
carry their watermark and last-consumed identity through ordinary republication even when
extent/spec state is not adopted; a replacement handle starts a fresh namespace; later placements
do not replay old commands; and every placement registered when a shared command is issued may
consume it once. Reissuing an identical item/offset request creates a fresh identity rather than
relying on payload equality or telemetry revision.
The ninth slice builds a code-free exact element-membership index per ordinary View placement during
lowering. Current published VirtualList lookup and cross-publication seed capture both require exact
`(placement, element)` membership. A malformed sibling-placement binding becomes one indexed miss
while the valid sibling remains usable, with no retained topology scan. This is prerequisite
evidence for final placement-local rerender, not detached subtree transfer or keep-alive.
The tenth slice adds the first real detached-row custody instead of a key-only cache. Before the
head swap it allocates and validates an exact handoff plan; after commit it moves only sealed,
resource-free Spacer leaves from the retired active/archive membership into the replacement
publication. The ordered bucket never exceeds the replacement budget. A second deep shift evicts
the deterministic oldest prefix exactly once, removing the list host destroys the remaining rows
exactly once, and later shutdown cannot destroy them again. A failed row candidate leaves the old
head, placement state, and already populated archive unchanged. This deliberately does not admit
Text, interactive, resource-bearing, or multi-node rows because those kinds still require an exact
`UiServices` release receipt.
The eleventh slice closes the first detached-to-active reuse loop for that same sealed Spacer-only
family. The current row builder still executes and owns the candidate props. Precommit requires the
exact active membership, complete key/spec compatibility, one code-free leaf, and identical Spacer
props; only after the Window head swap does a move-only transfer replace the candidate's fresh
kernel and measurement caches with the archived warm state. Candidate topology, frame membership,
invalidation, and current props remain authoritative. Prop drift performs a normal rebuild and
releases the old archive entry once, while row-code panic leaves the old head and archive untouched.
The twelfth slice generalizes that exact move-only custody to sealed resource-free Stack/Spacer
subtrees. Precommit traverses the complete child-edge shape, validates every node's code-free kernel,
resource-free phase state, exact frame metadata, element identity, children, and Stack/Spacer props,
preallocates every detachment and reattachment vector, and rejects overlapping subtree claims across
rows and lists. Only after the head swap does the transfer move each old kernel plus measurement
cache into the matching current candidate node; current topology, parent pointers, frame records,
props, invalidation, and element identity remain authoritative. A descendant prop drift rejects the
whole subtree, candidate panic leaves the old multi-node archive current, and budget eviction or
host removal still destroys each archived row exactly once. Text, interactive, and resource-bearing
subtrees remain active-only until they have exact release and transfer receipts.
Ordinary `ViewCache` hits now replay exact build-time element membership through seeded live-element
point lookups. The complete membership is validated before any observation, layout-query,
environment, action, retention, nested-cache, or scroll product is restored; missing or stale
membership rebuilds the exact root without a topology-scan fallback or partial-prefix mutation.
Ordinary nested, layout-query, and VirtualList cache-hit tests retain zero legacy membership-scan
counters. Explicit `view_cache_keep_alive` remains the migration-only path that revalidates and
prunes stale recorded members, while retained walks now report their real scan cost. The U9c
completion audit accepts the explicit safe boundaries: resource-bearing rows remain active-only,
broader preserved-shell shapes use the pre-authoring full-root fallback, and U9b owns physical
deletion of the migration-only retained callback/mini-reconcile path. Complete Window-root closure and one
bounded nested base-layer closure are no longer part of that gap: their exact invalidation batches
drive placement-local authoring through runtime planning, detached prepare, one committed head,
route reanchoring, source retirement, VirtualRow handoff, and post-retirement source activation.
Lifecycle regressions prove repeated complete-root route transfer and repeated nested source-only
rendering while preserved handlers and VirtualList products remain current. The existing
ready-source queue independently proves zero idle visits and exactly-once empty-to-ready enqueue
behavior.

The narrow provider-defined synchronous scoped Resource mutation contract is now closed. The
runtime evidence covers exact provider/child-generation resolution, sibling and foreign-origin
rejection before callback execution, value/revision preservation on provider rejection, panic
fencing, replacement rebind, and graph-fingerprint participation; the public TestApp covers an
exact-Window press. This is deliberately not a general scoped-operation API: asynchronous work,
multi-Resource transactions, and arbitrary payloads/results remain open. Per-scope migration is a
conditional product-driven follow-on, not an implicit requirement of this first operation slice.

U8a is complete. The completion audit maps all ten plan scenarios to production paths,
owner-crate behavior tests, and compiler-backed downstream fixtures. The current checkpoint proves
the sole dynamic Entity allocator, dual-axis async origin, typed activation, fixed/keyed/conditional
composition, exact Resource and provider-local Extension authority, root and child sessions,
current/future per-scope products, the hidden lifecycle, the heterogeneous public specification,
the bounded controller, and the first TestApp editor mechanism. Per-scope Resource migration and
additional scoped context remain conditional on a concrete product; native/web composition remains
owned by U15b/U15c.

U14a's implementation evidence now spans the design-system-neutral Container, Flex, Grid, Text,
Scroll, and Pressable structural families plus one complete Dialog vertical slice. A three-column
workspace shell and the Dialog recipe both lower through the sole `RenderOnce`/`IntoElement` path.
The pure controlled state machine lives in `fret-ui-headless`; publication-local overlay roots,
typed dismiss HandlerIds, modal barriers, and focus handoff live in `fret-ui`; neutral composition
lives in `fret-ui-primitives`; and visual policy lives only in `fret-ui-shadcn::vnext`. Nested tests
prove topmost-only Escape/outside dismissal, pointer/keyboard/focus/accessibility inertness, trigger
restore and deterministic fallback, semantics, stable selectors, exact census retirement, and stale
handler rejection. U8a now satisfies the declared dependency, so U14a is complete.

The current full-package gates are 1,058 `fret-runtime` tests and 1,636 `fret-ui` tests (2,694
total), with the diagnostics-on UI profile at 1,645/1,645, the default-feature `fret` facade at
124/124, and the defaults-disabled facade at 86/86. The default `desktop + app` profile no longer inherits `fret-ui/diagnostics` through
`fret-bootstrap/ui-app-driver`; the explicit `diagnostics` feature still forwards that dependency
feature. Merely compiling diagnostics no longer changes retained-product classification or
reconstruction behavior. A tree that actually records pointer-bearing debug telemetry remains
conservatively incomplete at `TreeField`, so diagnostics ownership/extraction is still a release
blocker rather than a hidden default-profile failure.

## Current checkpoint

| Area | Command | Observed result |
| --- | --- | --- |
| ADR 0344 prepare-before-mutate candidate cleanup | `cargo nextest run -j 1 -p fret-runtime -E 'test(failed_prepare_preserves_candidate_placements_until_abort_owns_their_cleanup) or test(prepare_reclaims_unretained_candidate_without_closing_the_published_placement)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime --no-fail-fast`; `cargo clippy -j 1 -p fret-runtime --all-targets -- -D warnings`; `python3 tools/check_layering.py` | Pass: 2 focused regressions, all 1,053 runtime tests, strict runtime lint, and the 104-package layering gate. The store preallocates and validates the complete prepared placement/subscription/handler product before entering a no-`Result` commit region. A fault at the previous post-removal subscription-index boundary preserves both candidate placement owners for the ordinary abort path, which removes their reverse indexes and reaps them without publishing a head or requesting restart. The successful path still removes only the omitted candidate and keeps the retained placement live. |
| U9c placement-owned virtual product and normal-render seed | `cargo nextest run -j 1 -p fret-ui -E 'test(placement_virtual_list_rejects_duplicate_keys_before_any_row_builder) or test(placement_virtual_list_rejects_invalid_extents_before_any_row_builder) or test(one_list_entity_has_independent_code_free_products_in_two_placements) or test(removing_one_list_placement_clears_only_its_virtual_window_product) or test(virtual_list_prepaint_shift_invalidates_the_exact_list_placement) or test(published_virtual_list_prepaint_uses_product_geometry_over_stale_kernel_range) or test(warmed_ten_thousand_item_prepaint_uses_bounded_product_membership_without_scans) or test(stale_virtual_list_binding_cannot_invalidate_a_replacement_publication) or test(placement_virtual_list_row_panic_preserves_the_previous_publication) or test(next_normal_render_consumes_the_exact_prepaint_requested_window) or test(changed_items_revision_rejects_a_prepaint_render_seed) or test(replacement_view_placement_cannot_consume_a_prepaint_render_seed) or test(seeded_virtual_list_row_panic_preserves_the_previous_publication)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui -E 'test(/virtual_list/)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast`; `cargo clippy -j 1 -p fret-ui --all-targets -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --features diagnostics -- -D warnings`; `python3 tools/test_vnext_authoring.py`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 13 focused placement-owned VirtualList tests, all 89 VirtualList-named tests, all 1,624 UI tests, all 2,672 runtime/UI tests (1,048 runtime, 1,624 UI), strict default/diagnostics lint, 4/4 authoring harness checks, and the facade-only downstream contract. Complete explicit keys plus fixed/known/measured extent inputs are validated before any row callback. The first frame lowers a bounded active window through the current View placement and records exact code-free publication/placement/list/row membership; neither the row callback nor key lookup enters the committed product. The immutable product owns the rendered range, axis/measure/key-cache and extent policy, plus shared exact active-row membership. Published prepaint resolves that product by element, item count, and revision, ignores a deliberately stale retained kernel range, and computes requested-range coverage from committed membership. Window shifts queue only the current placement, never the outer shell or legacy nearest-cache-root/mini-reconcile path; stale or missing products fail closed. The next normal Window republication captures only the exact current product and renders its latest prepaint-requested range when element, placement, revision/count, keep-alive, and geometry policy match. Revision drift and replacement placement fall back to the fresh bounded window before row construction; seeded row panic leaves the old head current under structured recovery. A warmed 10k-key second layout reports one exact product hit, zero misses, bounded membership probes, zero retained scan roots/nodes, and only three active row renders. This row proves the product-owned prepaint geometry/membership and prepaint-to-normal-render handoff; measured extent, keyed mutation, and placement-local command custody are proven by dedicated rows below. Bounded sealed custody is proven by the dedicated row below. Resource-bearing rows remain active-only, and physical callback/mini-reconcile deletion belongs to U9b after consumer zero. |
| U9c bounded detached row-subtree custody and sealed reattachment | `cargo nextest run -j 1 -p fret-ui -E 'test(/detached_virtual_row|retired_leaf_rows|panicking_reattach|resource_bearing_virtual_rows/)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --features diagnostics --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast`; `cargo clippy -j 1 -p fret-ui --all-targets -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --features diagnostics -- -D warnings`; `python3 tools/check_layering.py` | Pass: 7 focused custody/reuse/failure regressions, all 1,630 diagnostics-off UI tests, all 1,639 diagnostics-on UI tests, all 2,682 combined runtime/UI tests, both strict feature-profile lints, and the 104-package layering gate. Before the head swap the candidate allocates and validates an exact handoff plan without touching current custody. The first slice moves sealed resource-free Spacer leaves from retired active/archive membership; the current slice generalizes the same move-only receipt to complete Stack/Spacer subtrees. Precommit traverses every child edge, checks each node's code-free kernel and resource-free phase state, requires exact frame metadata, element identity, shape, and props, preallocates every transfer vector, and rejects overlapping row/list claims. After commit, each matching node receives only the old kernel and measurement caches; current topology, parent pointers, frame records, props, invalidation, and element identity remain authoritative. The ordered archive stays row-budgeted, eviction and list-host removal destroy each row once, descendant prop drift rejects the whole subtree, and candidate panic preserves the old archive. Text, interactive, resource-bearing, and broader row kinds remain active-only until an exact release/transfer receipt exists. |
| U9c exact ordinary ViewCache membership replay | `cargo nextest run -j 1 -p fret-ui -E 'test(view_cache_hit_replays_recorded_membership_without_retained_topology_scans) or test(missing_view_cache_membership_forces_a_rebuild_without_fallback_scan) or test(legacy_retained_subtree_walk_records_membership_scan_cost) or test(stale_recorded_view_cache_member_rejects_before_replaying_a_prefix) or test(cached_layout_query_region_replays_typed_membership_without_rebuilding) or test(virtual_list_triggers_visible_range_rerender_on_wheel_scroll_when_cached) or test(exact_view_cache_membership_rejects_a_missing_descendant_without_pruning) or test(view_cache_keep_alive_revalidates_recorded_membership_before_touching_stale_detached_elements)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast`; `cargo clippy -j 1 -p fret-ui --all-targets -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --features diagnostics -- -D warnings` | Pass: 8 focused regressions, all 1,624 UI tests, all 2,672 combined runtime/UI tests, and strict default/diagnostics lint. A normal cache hit requires the exact build-time element membership and re-resolves every element through the seeded live index before replaying any cached product. Nested cache, typed layout-query, and cached VirtualList wheel/steady frames report zero retained-membership scan roots and nodes. Missing membership or a stale later member rejects the complete ordinary replay without a fallback scan or an earlier valid-prefix mutation. Explicit `view_cache_keep_alive` alone may prune a stale recorded member while retaining live membership. The migration-only retained subtree helper increments explicit scan roots/nodes, so remaining debt is observable. This closes the U9c zero-scan cache-hit scenario. Resource-bearing rows remain active-only, and broader subtree reuse is an optional optimization rather than permission to scan. |
| U9c existing Window-source ready queue | `cargo nextest run -j 1 -p fret-runtime -E 'test(idle_window_subscription_drain_visits_zero_source_records) or test(sparse_window_subscription_drain_visits_only_the_ready_source_once) or test(concurrent_empty_to_ready_transition_enqueues_one_window_source)' --no-fail-fast` | Pass: 3 focused tests. An idle drain visits zero source records, a sparse drain visits only the ready source once, and concurrent empty-to-ready transitions enqueue the current source once. This closes the ready-queue scenario independently; the completion audit joins it with the VirtualList membership and scan evidence recorded in the adjacent rows. |
| U14a host-neutral primitives and Dialog vertical slice | `cargo nextest run -j 1 -p fret-ui-headless --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui -p fret-ui-primitives --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui-shadcn --test dialog_vnext_publication`; `cargo nextest run -j 1 -p fret-ui-shadcn 'dialog_vnext::tests'`; `cargo clippy -j 1 -p fret-ui-headless -p fret-ui -p fret-ui-primitives -p fret-ui-shadcn --all-targets -- -D warnings`; `RUSTDOCFLAGS='-D warnings -A rustdoc::broken-intra-doc-links' cargo doc -j 1 -p fret-ui-headless -p fret-ui -p fret-ui-primitives -p fret-ui-shadcn --no-deps`; `python3 tools/check_layering.py`; `python3 tools/check_vnext_topology.py` | Pass: all 350 headless tests, all 1,642 combined UI/primitive tests, the shadcn publication test, both shadcn Dialog module tests, warnings-as-errors lint, rustdoc apart from the repository's pre-existing broken-link allowance, 104-package layering validation, and the 105-package vNext topology ledger. The structural shell keeps `ElementKind` and child lowering internal. Dialog retains only typed HandlerIds in the publication, mounts detached backdrop/content roots in paint order, dispatches Escape and outside press only to the topmost eligible layer, rejects background pointer/keyboard/focus/accessibility ingress behind the modal barrier, restores nested triggers with an active-scope fallback, and retires stale handlers and their census entries on republication. Dismiss semantic requests use the same full-batch preflight as activation: unsupported focus and disabled commands apply no prefix and do not start recovery, while an accepted drain fault preserves only the frozen command prefix. Headless and primitives have no recipe or host dependency; the new shadcn recipe imports neither `fret-ui-kit` nor kernel/host authority. U8a satisfies the dependency, so U14a is complete. |
| U8a completion audit | `python3 tools/test_vnext_authoring.py`; `python3 tools/test_vnext_facade_authoring.py`; `cargo nextest run -j 1 -p fret-runtime --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-fail-fast`; `cargo nextest run -j 1 -p fret --no-default-features --no-fail-fast`; `cargo clippy -j 1 -p fret-runtime -p fret-ui -p fret --all-targets -- -D warnings`; workstream boundary gates | Pass: 4/4 authoring harness tests, the facade-only downstream contract, all 1,048 runtime tests, all 1,624 UI tests, all 86 defaults-disabled facade tests, strict lint, and every layering/topology/workstream/ADR/skill/retained-debt/legacy-surface gate. The ten-scenario mapping is recorded in `U8A_COMPLETION_AUDIT_2026-08-17.md`. U8a is complete; product-triggered per-scope migration and further narrow scoped context do not reopen it. |
| U8a runtime initial multi-Window head batch foundation | `cargo nextest run -p fret-runtime -E 'test(/window_publication::tests::lifecycle::.*initial_window_batch/) or test(/window_publication::tests::lifecycle::postcommit_owner_reaper_fault/)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-runtime -E 'test(/(one_extension_across_two_windows_requires_one_sealed_exact_batch|duplicate_reconstruction_publication_fails_closed|complete_multi_extension_product_requires_reconstruction_before_admission_reopens)/)' --test-threads=1 --no-fail-fast` | Pass: 17 focused batch tests and 3 existing reconstruction regressions. Independent runtime-only startup typestates hold multiple homogeneous root Entities without a long-lived mutable `Application` borrow, reject source-bearing candidates before transfer, and preserve a complete code-free root/Entity/Resource/scope freshness inventory. Reservation rechecks ordinary runtime admission, exact UI authority, root exclusivity, unique fresh-head membership, and every freshness coordinate before one store-exclusive commit; a released Entity dependency kept alive only by its render pin is rejected. Clean abort returns every root in input order with zero visible heads. Stale state, escaped roots, or closed admission reject the whole batch without publishing a prefix. Dropping an unpublished or reserved batch forgets author roots, cleans every candidate, and requests recovery while every head remains absent. The synchronous commit keeps owner reaping deferred until all heads are visible; a clean final checkpoint returns accepted custody, while a destructor-triggered restart returns post-commit recovery custody with every head preserved. The shared store kernel still passes the existing Extension reconstruction batch regressions, but the startup types do not carry Extension reconstruction admission. This row isolates the lower-level runtime foundation; the lifecycle-owned integration is proven separately below. |
| U8a lifecycle-owned atomic initial multi-Window startup | `cargo nextest run -p fret-runtime -p fret-ui -E 'test(/initial_window_batch/) or test(/initial_startup/) or test(/lifecycle_ui_batch_/) or test(/lifecycle_initial_window_ui_static_batch_/) or test(lifecycle_source_batch_keeps_products_and_targets_until_driver_acknowledges_close) or test(lifecycle_source_activation_failure_names_the_exact_committed_member)' --test-threads=1 --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast` | Pass: 42 focused startup tests and all 2,672 runtime/UI tests (1,048 runtime, 1,624 UI). One lifecycle and one UI authority stage every host target, scope, platform binding, detached UI sibling, source port, and executor permit before visibility. Homogeneous roots and one sealed recursive static family allocate each stateful value as its real typed Entity; `fret-ui` completes typed initial-root lowering before flattening only the handle family into one shared root-neutral batch kernel. The store-exclusive runtime transition revalidates admission plus exact root, Entity, Resource, scope, source, and fresh-head coordinates, then publishes zero or all heads while owner reaping remains deferred. Lifecycle records are installed before exact source membership is minted and activation begins. Clean rejection destroys every unpublished sibling through its exact cleanup proof, returns every typed root/value in input order, and reverses targets, scopes, and bindings. Three concrete View types commit together; a third-root lowering failure returns all original typed values; foreign Window/root coordinates reject before lowering; protocol tag drift forgets every unconsumed transfer; mapper panic records recovery before any author destructor can run; and post-commit UI-store loss retains all records plus the exact failing publication. Post-commit cleanup or activation failure preserves heads, products, targets, and records under `RecoveryRequired`; activation failure retains its exact committed member and publication classification. Pending close keeps products and targets alive until the source driver acknowledges unregister, then retires UI products before root and target release. The public specification and TestApp now consume this kernel as recorded below; renderer acknowledgement, real host scheduling, and native/web adapters remain open. |
| U8a public application/root specification | `cargo nextest run -j 1 -p fret --no-default-features --no-fail-fast`; `python3 tools/test_vnext_facade_authoring.py` | Pass: all 86 defaults-disabled `fret` tests and the facade-only downstream contract. `fret::application::new` owns one move-only root factory, Runtime-owned App Resource values, and an ordered startup Extension batch. `StartupCx` constructs unowned typed Windows identified by stable author `WindowKey`s; the sealed result accepts one Window or a flat heterogeneous tuple of two through eight. `Spec::resource` and `Window::resource` attach Runtime-owned typed values without exposing Application or scope identity. The private adapter preserves every concrete `View` type while mapping that syntax into the existing recursive lifecycle/UI static family. Owner-crate evidence installs the complete App-Resource/Extension startup batch before invoking the factory once, publishes two distinct roots through one lifecycle authority, obtains the Extension controller from that same lifecycle, uninstalls the startup Extension, and reaches final exit. An Extension-issued code-free startup owner token binds one Window to the exact active Extension root session before any Window side effect and allocates its root Entity in that lifetime domain. Downstream fixtures compile the one-Window, heterogeneous two-Window, frozen eight-Window, Runtime-owned App Resource, Runtime-owned Window Resource, and Extension-owned startup Window forms and reject empty, `Vec`, nine-Window, direct `StartupCx` construction, prebuilt-Entity roots, and downstream implementations of the sealed result family. The public Test adapter evidence is recorded separately below; native/web presentation remains open. |
| U8a Extension-owned startup Window roots | `cargo nextest run -j 1 -p fret-runtime -E 'test(extension_startup_window_root_uses_exact_active_session_lifetime_domain) or test(missing_extension_startup_window_root_rejects_before_any_window_side_effect)' --no-fail-fast`; `cargo nextest run -j 1 -p fret --no-default-features -E 'test(extension_owned_startup_window_blocks_in_process_uninstall_until_recovery) or test(missing_extension_startup_window_returns_the_exact_public_window_value)' --no-fail-fast`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 2 focused runtime tests, 2 defaults-disabled public lifecycle tests, and the facade-only downstream contract. `Extension::startup_window_owner` issues a code-free token with no public constructor; `StartupCx::extension_window` consumes it without exposing `ExtensionId`, Application, scope, or owner authority. Before target, scope, Resource, or Entity mutation, the lifecycle resolves the declaration to its exact active root session and allocates the typed root Entity in that lifetime domain. A missing Extension cleanly rejects the complete Window value before any host side effect. A committed Extension-owned Window carries the exact product attribution, so in-process uninstall cannot cross retained UI and returns `RecoveryRequired`. Downstream code compiles the focused owner path while compiler diagnostics reject direct token construction and raw-ID substitution. Native/web startup adapters and production in-process Window reconstruction remain open. |
| U15a facade diagnostics opt-in boundary | `cargo nextest run -j 1 -p fret --no-fail-fast`; `cargo nextest run -j 1 -p fret --no-default-features --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --features diagnostics -E 'test(retained_field_inventory_completes_only_for_sealed_product_fields) or test(debug_enabled_tree_keeps_the_retained_field_inventory_incomplete)' --no-fail-fast`; `cargo check -j 1 -p fret-bootstrap --features ui-app-driver`; `cargo check -j 1 -p fret-bootstrap --features ui-app-driver,diagnostics` | Pass: all 124 default-feature `fret` tests, all 86 defaults-disabled tests, both explicit-diagnostics retained-inventory tests, and both bootstrap feature combinations. `ui-app-driver` provides the app driver without silently enabling diagnostics; `fret-bootstrap/diagnostics` weakly forwards `fret-ui/diagnostics` only when the UI driver is also selected. The default facade therefore completes the lifecycle/Extension-controller journey without inheriting diagnostic callsite pointers. Explicit diagnostics still reports `TreeField` as incomplete after debug use, preserving the ADR 0336 fail-closed boundary. This closes the accidental feature coupling only; diagnostics ownership/extraction and the final public-default cohort remain open. |
| U8a Runtime-owned initial App/Window Resource intake | `cargo nextest run -j 1 -p fret-runtime -E 'test(initial_window_resource_admission_contention_returns_the_value_without_residue) or test(bootstrap_app_resource_survives_extension_rejection_and_commits_on_retry)' --no-fail-fast`; `cargo nextest run -j 1 -p fret --no-default-features -E 'test(initial_window_resources_survive_clean_batch_rejection_and_commit_at_exact_scopes) or test(real_press_mutates_only_the_exact_window_scoped_resource) or test(real_press_mutates_the_shared_application_resource_for_every_window)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast`; `cargo nextest run -j 1 -p fret --no-default-features --no-fail-fast`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 2 focused runtime custody tests, 3 public application/TestApp tests, all 2,672 runtime/UI tests, all 86 defaults-disabled `fret` tests, and the facade-only downstream contract. `Spec::resource` and `Window::resource` move Runtime-declared typed values through startup-only opaque intakes. App Resources install unannounced before the ordered Extension batch; a clean Extension rejection reclaims every exact slot/carrier and returns the complete intake for retry, while committed or uncertain graph state retains runtime custody under recovery. Window Resources preflight each exact Window generation, install before root allocation, and commit only after publication acceptance. A two-Window pre-commit lowering rejection reclaims every exact slot and carrier in reverse order, returns both non-`Clone` values inside their complete Windows with zero Drop, and retries the same batch at the same logical keys before final exit drops each value once. Resource-store or carrier-ledger contention returns only authenticated caller-owned values, publishes structured recovery, and leaves no false clean disposition. One real TestApp press updates only the addressed Window Resource and republishes only that Window; another updates one shared App Resource and republishes both observing Windows. `UpdateCx` execution/provider provenance is unchanged for direct Resource access: App code still cannot mutate an Extension-owned Resource. The narrow provider-defined synchronous scoped mutation is proven by six exact-generation, replacement, rejection, panic, and graph-fingerprint tests plus the public TestApp press; async/multi-resource operations remain open. |
| U15a public TestApp lifecycle slice | `cargo nextest run -j 1 -p fret --no-default-features --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -E 'test(healthy_bootstrap_can_be_explicitly_cancelled_without_acquiring_ui_authority) or test(ui_managed_window_shutdown_retires_its_exact_extension_child_session)' --no-fail-fast`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 86 defaults-disabled `fret` tests, all 2,672 runtime/UI tests, the two focused runtime lifecycle tests, and the facade-only downstream contract. `fret::testing::TestApp` consumes the public application specification through the same hidden lifecycle used by future target adapters. A deterministic cooperative executor and fail-safe target/UI port publish two typed Windows, expose stable opaque `TestWindow` handles, resume exact pending close, and reach consuming final exit. Clean App-Resource/Extension rejection returns the complete retryable `Spec` before root-factory invocation; empty/duplicate Window keys reject before Window intake and return every key/title/root/Resource value intact. A healthy bootstrap cancellation exits without fabricating recovery. A real managed root Task starts only at an explicit test poll boundary, a byte-channel Subscription delivers one payload through runtime ingress, and final exit cancels/releases the pending Task and closes the source before reporting clean exit. Lifecycle-owned event ingress validates the exact current target and publication, layouts before Pointer Down, and routes Pointer Down/Up through the shared UI store. Accepted invalidations drain at one deterministic frame boundary and each affected Window rebuilds once through its counted typed-root route. Real presses visibly create, insert, reorder, and release exact child Entities; observe an exact EachWindow Extension Resource; mutate one exact Runtime-owned Window Resource before one-Window republication; mutate one shared Runtime-owned App Resource before both observing Windows republish; and invoke a provider-defined synchronous scoped mutation only on the exact addressed Window. One accepted typed outcome mutates View state, emits one exact `CommandId`, and focuses its receiving control; the adapter exposes only stable focused/published `test_id`s, never raw element identity. Reversible frame rejection preserves the old head and restores the exact invalidation for retry, while a failing rebuild that already changed its head or panicked enters structured recovery. A conflicting command pair returns `Rejected` after preserving the state mutation while committing neither command nor focus, whereas handler panic enters distinct structured recovery. After runtime head retirement, the UI adapter releases the counted root route and exact sibling product, then resumes the same child-session close claim, avoiding a retention cycle. Downstream code can start, poll, frame, press, take observed commands, inspect focused/published `test_id`, look up, close, and exit through `fret` alone; rustc rejects TestApp/TestExit cloning and TestWindow construction. This is not U15a completion: Dialog/U14a, the standalone public corpus, defaults, diagnostics extraction, vNext-only facade cut, release-root ledger, native/web adapters, and packaged cold-author proof remain open. |
| U15a lifecycle Window republication | `cargo nextest run -j 1 -p fret-runtime -E 'test(lifecycle_frame_)' --no-fail-fast`; `cargo nextest run -j 1 -p fret --no-default-features -E 'test(real_press_creates_reorders_and_releases_dynamic_child_entities) or test(rejected_frame_keeps_the_same_invalidation_retryable)' --no-fail-fast` | Pass: 4 runtime lifecycle tests and 2 public TestApp tests. Runtime invalidation drain discards stale placements, deduplicates each current Window, orders work by stable platform identity, and re-reads the authoritative head after every port return or panic. A reversible pre-commit authoring error restores the exact drained entries; a failed rebuild that changed its own head, a head-query failure, runtime first fault, or author panic returns `RecoveryRequired` without false rollback. `fret-ui` retains one `WindowRootAuthoringRoute` as a counted root-origin carrier outside the code-free product, enters a separate active-execution lease per rebuild, restores the route across return or unwind, and releases it before root-owner retirement. The public proof observes visible child `test_id` orders `1`, `1,2`, `2,1`, and `2`; a nested-child plus root invalidation still publishes that Window once. A second proof rejects one render, retries the same invalidation successfully, then reports `Idle`. |
| U8a atomic startup Extension batch | `cargo nextest run -p fret-runtime -E 'test(/bootstrap_/)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-runtime --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-ui --test-threads=1 --no-fail-fast` | Pass: 13 focused bootstrap tests, all 1,048 runtime tests, and all 1,624 UI tests. The hidden lifecycle preflights every member of the complete ordered builder-artifact set before graph mutation, then calls the bottom `Application::install_extensions` transaction exactly once. A member that did not come from the managed builder rejects the whole set before any prefix can install. Runtime contribution conflicts return the complete exact batch in input order with the graph revision and fingerprint unchanged. A committed failure while activating a later member returns no false rollback values, retains every installed owner under recovery, and prepares no Window target. The legacy one-item bootstrap method delegates to this batch as a one-member adapter. This is owner-crate startup substrate; the public application specification and TestApp consumption are proven above, while native/web adapters remain open. |
| U8a managed Extension root Task | `cargo nextest run -j 2 -p fret-runtime -E 'test(/managed_task_/) or test(extension_session_close_preserves_a_completion_that_already_won_exit) or test(extension_session_close_rejects_a_late_completion_acknowledgement)' --no-fail-fast`; `cargo nextest run -j 2 -p fret-runtime --no-fail-fast`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 15 focused managed-Task tests, all 1,048 runtime tests, and the facade-only downstream contract. `Extension::builder::task` returns a move-only provider-local slot whose inert `task::run` recipe receives only `TaskCancellation`. Runtime activation reserves the send executor before registering code-bearing state, revalidates the exact opening generation, binds root-session retention before submitting the driver, and exposes no ticket, dispatcher, spawner, or raw Application. Dropping the internal observation does not cancel the session-owned operation. Natural completion removes the Task record and capability retention without rewriting completion as cancellation, including the completion-won/acknowledgement-pending uninstall race. A completion that already won still owes exact driver acknowledgement by the session-close deadline; a late acknowledgement preserves `Completed` while producing quiescence timeout instead of a false clean proof. Uninstall remains pending until the exact driver acknowledges termination. Executor rejection drops the recipe once with zero Task/capability residue; an accepted driver disappearing without runtime cancellation and a future panic enter structured recovery. Synchronous Task failures crossing the activation deadline cannot replace the runtime-owned `ActivationDeadlineExceeded` disposition. Primary Task failure, Task panic, and activation deadline disposition are fixed before any queued owner reaper runs, so secondary destructor/reaper faults cannot replace them. The defaults-disabled facade compiles a Resource + Subscription + Task + Handler Extension definition while compiler diagnostics reject the raw Task ticket/permit/dispatcher/spawner names. Typed per-scope Resource, Task, and Subscription authoring now consume the exact child-session and scope-close kernel; focused dependency authoring is proven separately below; focused App Resource migration is proven below; per-scope Resource migration and further scoped context remain conditional product-driven follow-ons. |
| U8a managed Extension root Handler | `cargo nextest run -j 2 -p fret-runtime -E 'test(/(managed_handler_|handler_activation_rejects_|later_managed_recipe_failure_removes_an_earlier_handler)/)' --no-fail-fast`; `cargo nextest run -j 2 -p fret-runtime --no-fail-fast`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 9 focused managed-Handler tests, all 1,048 runtime tests, and the facade-only downstream contract. `Extension::builder::handler` returns a move-only provider-local slot and commits an Application-targeted, unit-protocol `Event | Action | Command` descriptor in the exact graph fingerprint; callback implementation and captures remain counted code, not snapshot data. Activation validates category, target, protocol, graph revision, and opening owner before registry mutation while ordinary dispatch remains closed. Failed activation removes the exact reservation/carrier before dispatch can reopen. Invocation resolves the current `(ExtensionId, LocalContributionKey)` generation at the call boundary, so replacement stales old raw IDs and uninstall removes the binding. `ExtensionSessionCx` exposes exact-provider App Resource access but no raw Handler, Application, Task, dispatcher, or publication authority. Returned `ExtensionFailure` is owned author data and leaves the Handler active; panic commits the exact Extension/local-key restart reason before resuming. Two providers may reuse one local key independently. The defaults-disabled facade compiles the focused recipe while compiler diagnostics reject raw `HandlerCx`, `HandlerId`, `HandlerRoute`, and nested Task creation from the Handler context. Typed per-scope Resource, Task, and Subscription authoring now consume the exact child-session and scope-close kernel; focused dependency authoring is proven separately below; focused App Resource migration is proven below; per-scope Resource migration and further scoped context remain conditional product-driven follow-ons. |
| U8a focused Extension dependency authoring | `cargo nextest run -p fret-runtime -j1 --no-fail-fast -E 'test(managed_builder_freezes_focused_dependencies_in_canonical_order) or test(managed_builder_rejects_invalid_dependencies_without_poisoning_the_definition) or test(managed_builder_dependencies_enter_atomic_graph_validation) or test(managed_builder_optional_dependency_allows_absence_but_validates_a_present_provider) or test(managed_builder_dependency_descriptor_is_canonical_graph_identity)'`; `python3 tools/test_vnext_facade_authoring.py`; `cargo nextest run -p fret-runtime -j1 --no-fail-fast`; `cargo nextest run -p fret-runtime -p fret-ui -j1 --no-fail-fast`; `cargo clippy -p fret-runtime -p fret-ui -p fret --all-targets -j1 -- -D warnings` | Pass: 5 focused dependency-authoring tests, the defaults-disabled facade fixture, all 1,027 runtime tests, all 2,612 runtime/UI tests, and runtime/UI/facade all-target lint. `ExtensionBuilder` exposes required and optional graph edges with `Any`, `Exact`, `AtLeast`, and caret-compatible requirements through the focused `VersionRequirement` vocabulary. Nil, self, and duplicate declarations validate against a candidate manifest, return structured errors, and leave the builder plus earlier move-only slots usable. Canonical dependency order and target/mode/requirement all contribute to graph identity. Missing required providers and incompatible present providers return every exact artifact with graph revision and fingerprint unchanged; optional absence is accepted, while an incompatible present optional provider is still rejected. The facade exposes neither raw `ExtensionDependency` nor `ExtensionVersionReq`, and a dependency edge grants no Resource, contribution, or execution authority. |
| U8a placement-scoped ExtensionPoint observation and retained-entry decode | `cargo nextest run -p fret-ui --test extension_point_observation --test-threads=1 --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -E 'test(initial_window_batch_revalidates_extension_point_dependencies_before_reserving_heads) or test(extension_point_decode_panic_without_frame_reservation_requests_runtime_recovery) or test(extension_point_decode_panic_preserves_an_outer_first_fault_reservation) or test(public_extension_point_decode_panic_poisons_the_exact_provider_and_releases_execution) or test(public_decoded_extension_point_drop_panic_is_isolated_and_releases_execution) or test(second_validation_failure_isolates_decoded_value_drop_panic) or test(malformed_payload_remains_an_author_error_without_starting_recovery)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast`; `cargo clippy -j 1 -p fret-runtime -p fret-ui --all-targets -- -D warnings`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 6 focused UI observations, 7 focused runtime freshness/decode/panic regressions, all 1,052 runtime tests, all 2,676 runtime/UI tests, strict runtime/UI all-target lint, and the facade-only downstream contract. View and View-nested Component authoring resolve typed ExtensionPoints through Window -> attached Workspace -> App. Multi-provider visibility concatenates nearer scopes first while preserving deterministic provider/priority/local-key order inside each scope; exclusive visibility selects the nearest non-empty scope. Published placements retain only code-free stamps covering request scope/resolution, exact provider generation, provider-local key, ordered payload digest, and declaration. Known-empty visibility invalidates when a provider appears; graph replacement and attachment drift invalidate only current-head consumers whose exact stamp changes. Initial multi-Window publication revalidates every point dependency before reserving any head. Placement observation and the lower-level retained-entry decoder share one exact pre/post validation and execution-lease boundary. Decoder panic preserves an outer first-fault reservation or records exact provider/local-key recovery and poisons that owner before resuming; malformed JSON remains a non-recovery author error. Second-validation and wrapper destructor panic are isolated before lease release with zero active-execution residue. Root stateless components cannot forge placement identity, and the ordinary facade exposes no owning decoded value. |
| U10a mode-neutral recovery coordination | `cargo nextest run -j 1 -p fret-runtime -E 'test(recovery) | test(final_exit)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime --no-fail-fast`; `cargo nextest run -j 1 -p fret-host-winit --no-fail-fast`; `cargo check -j 1 -p fret-host-web --target wasm32-unknown-unknown`; `cargo clippy -j 1 -p fret-runtime -p fret-host-winit --all-targets -- -D warnings`; `cargo clippy -j 1 -p fret-host-web --target wasm32-unknown-unknown -- -D warnings`; `python3 tools/check_layering.py`; `python3 tools/check_vnext_topology.py`; `python3 tools/check_workstream_state.py`; `python3 tools/check_adr_supersession.py`; `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass: 85/85 focused recovery/final-exit tests, 1,076/1,076 runtime tests, 5/5 native host tests, wasm32 web compile and strict clippy, runtime/native strict clippy, and all listed topology/layering/workstream/ADR/skill gates. `RecoveryCoordinator` records one code-free runtime/session-bound request, closes ordinary admission, and coalesces repeats. Dispatch, inbox drain, Render, Paint, and Present activity guards feed one safe-point observation; checkpoint capture retains only R34 Resource/Window attachment data. Consuming final exit preserves named Window/runtime blockers, carries the original first reason, and reports a separate first secondary teardown failure. Native and web adapters translate the same `RecoveryOutcome` into supervised restart or full reload without patch/artifact/reconstruction/Subsecond types. Timeout remains retained at the process boundary and never reopens dispatch. Real renderer acknowledgement, host scheduling, first-frame delivery, and browser/native journeys remain U12/U13/U19/U11a work. |
| Format | `cargo fmt --all -- --check` | Pass |
| Runtime View publication | `cargo nextest run -p fret-runtime --test view_publication` | Pass: 46 tests |
| Runtime handler publication | `cargo nextest run -p fret-runtime --test window_handler_publication --no-fail-fast` | Pass: 16 tests |
| Window UI publication and shutdown | `cargo nextest run -p fret-ui --test window_ui_publication` | Pass: 28 tests |
| U8a first-publication enrollment and teardown disposition | `cargo nextest run -p fret-runtime -p fret-ui -E 'test(failed_first_publication_rolls_back_window_enrollment_at_attempt_boundary) or test(frame_cleanup_fault_retains_failed_first_window_enrollment_for_recovery) or test(publication_frame_rejects_another_window_without_consuming_its_scope) or test(concurrent_first_publication_aborts_wait_for_last_candidate_and_attempt_boundary) or test(exact_cleanup_lifetime_blocks_same_window_attempt_release_after_frame_finish) or test(attempt_release_borrow_contention_retains_enrollment_and_requests_recovery) or test(pending_reason_borrow_contention_retains_exact_attempt_for_recovery) or test(frame_settlement_gate_contention_preserves_first_window_recovery) or test(frame_reservation_drop_contention_preserves_frame_recovery) or test(frame_fail_closed_contention_preserves_the_frame_first_fault) or test(frame_settlement_returns_an_existing_enrollment_first_fault) or test(frame_settlement_returns_a_sticky_gate_fault_during_gate_contention) or test(ordinary_publication_cannot_mint_reconstruction_cleanup_authority) or test(stale_ordinary_draft_cannot_retain_a_new_frame_attempt) or test(bound_frame_cannot_transfer_cleanup_after_its_draft_is_removed) or test(failed_first_publication_rolls_back_while_an_extension_close_is_in_progress) or test(successful_first_publication_keeps_enrollment_after_sibling_abort) or test(established_window_enrollment_survives_a_headless_reconstruction_gap) or test(dropping_the_authority_after_managing_a_window_poisons_the_root_owner) or test(candidate_abort_isolates_placement_carrier_drop_panic) or test(failed_first_window_lowering_releases_the_outer_frame_carrier) or test(early_root_drop_panic_keeps_the_outer_frame_scope_counted) or test(first_render_panic_retains_window_enrollment_for_recovery_shutdown) or test(ui_managed_window_must_close_through_window_ui_runtime) or test(close_window_finishes_ui_and_runtime_cleanup_after_a_window_resource_destructor_panics) or test(shutdown_continues_after_a_window_resource_destructor_panics) or test(typed_state_retirement_panic_keeps_publication_blocker_and_continues_cleanup)' --test-threads=1 --no-fail-fast` | Pass: 27 tests. All candidates before the first committed head share one provisional UI enrollment. A two-stage move-only frame starts before fallible root intake and then binds to one runtime-issued publication attempt. The frame, cleanup barrier, and prepared candidate retain that exact lease, so a foreign frame, same-Window sibling, removed or consumed draft, stale attempt, or early candidate destruction cannot release or revive another attempt's membership. Only the last exact lease after clean frame settlement rolls back an uncommitted enrollment, including during an unrelated Extension close. A successful head establishes the enrollment permanently, and a later headless reconstruction gap cannot make it provisional again. Early root Drop panic, candidate cleanup/reaper failure, release-time gate/pending-reason/publication-store contention, reservation settlement contention, and an ordinary raw-authority bypass attempt retain the exact enrollment for recovery shutdown; clean first-window lowering releases managed membership and leaves only the externally assembled raw scope. Clean close leaves the Application recovery-free; runtime Resource teardown and external UI product teardown leave it recovery-required without hiding completed retirement. This lower-level enrollment substrate is consumed by the hidden lifecycle transaction and its deterministic multi-Window final-exit driver below; the root-neutral atomic startup transaction below now serves homogeneous and sealed recursive static heterogeneous families. |
| U8a hidden Application lifecycle transaction | `cargo nextest run -p fret-runtime -E 'test(lifecycle::tests::) or test(managed_builder_freezes_the_explicit_replacement_policy) or test(/preclose_(carrier_accounting|opening_owner_cleanup)_fault_does_not_return_or_drop_the_extension/) or test(runtime_shutdown_drops_settled_staged_extension_shells)' --test-threads=1 --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast` | Pass: 101 focused lifecycle/builder-policy/custody tests, all 1,048 runtime tests, and all 2,672 combined runtime/UI tests. One runtime-owned `ApplicationLifecycle` holds the private Application, singleton UI authority, host targets, exact logical/platform Window identities, initial root Entities, and startup-only Runtime App/Window Resource custody. Before root creation it installs App Resources unannounced, submits the complete builder-owned Extension set through one transaction, reclaims both exact inputs on clean rejection, and commits the Resources only after the graph disposition is authenticated. The same owner serializes one builder-complete install/replace/uninstall operation, retains its opaque runtime transaction across normal `Pending`, returns the exact replacement artifact only after carrier and opening-owner cleanup are fully authenticated, blocks concurrent Window/graph mutation, and enters retained-UI recovery before owner `Closing`. The focused builder exposes `Reject`, destructive `Reset`, or typed App Resource `Migrate`, defaulting to `Reject`; exact route and codec authoring is proven separately below. Runtime-owned fail-closed custody prevents unexpected install/replace preflight panics or uncertain reversible cleanup from exposing or dropping transferred, uncounted author values; authenticated deadline/shutdown teardown removes every carrier before destroying the settled code-free Extension shells. Clean pre-commit rejection returns authenticated App Resource, root, and Window Resource values only after exact Resource slot/carrier, Entity carrier/owner/census, enrollment, binding/scope, target, and UI cleanup; escaped ownership or cleanup uncertainty enters structured recovery without a false value return. Commit requires a sealed initial-root placement proof plus a linear receipt bound to the exact Application, Window, first publication, and root Entity under exclusive strong/weak custody. Pending close retains one runtime-defined code-free retirement token, verifies exact retirement before root/target release, and never retries an outcome-unknown release. Consuming final exit installs a permanent admission latch, resumes exact pending work, and processes Windows plus quarantined targets deterministically. Before releasing UI authority it proves products, publications, placements, heads, both binding indexes, Window source/reverse/ready/retained-activator state, and pending UI shutdown empty while the local authority matches the runtime bit; it then drops the lease and repeats the proof with authority detached. Whole-graph Extension shutdown validates graph/topology/owner/session/reverse/capability consistency, captures the complete departing owner subtrees, and waits for Task, Subscription, and managed unregister acknowledgement. Delayed acknowledgement stays `Pending`; timeout, driver failure, orphan ledger/owner state, source residue, or authority mismatch retains the connected lifecycle at the process boundary. Activation panic after driver submission likewise waits for the exact driver acknowledgement before `ExitedWithFailure`; lifecycle-owned activation panic resumes the original payload while preserving the runtime's canonical first reason, transaction deadline keeps that recovery canonical, and final exit consumes the exact pending operation before whole-graph shutdown. The final runtime snapshot requires all departing owners stale and census, Task, Subscription, Window source, owner-reap, and transaction state empty before port/Application destruction. This closes U8a's fake-port lifecycle-core prerequisite for AE21: lifecycle-owned homogeneous and sealed recursive heterogeneous UI/source startup plus exact target/Resource rollback are present, and the public application specification plus first TestApp adapter consume them. Full host AE21 remains with renderer acknowledgement, real scheduling, native/web adapters, and removal of the manual raw fixture. Per-scope Resource migration and further scoped context are conditional product-driven follow-ons. |
| U8a focused lifecycle Extension controller | `cargo nextest run -p fret-runtime -E 'test(/lifecycle::tests::(focused_extension|forgotten_extension_operation)/)' --test-threads=1 --no-fail-fast`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 8 focused controller tests plus the defaults-disabled facade-only downstream contract. `fret::extension::Controller<'_>` is a host-generic-erased bounded borrow of the one `ApplicationLifecycle`; it has no public constructor and is not a thirteenth root noun. Fresh install is synchronous, while operation-specific replace and uninstall outcomes exclude invalid cross-operation states. Replace/uninstall return an exact move-only `Operation` containing no runtime reference, transaction, deadline, callback, or author value. `poll` consumes one handle and returns a new move-only handle carrying the same transaction identity only while that transaction remains pending; a foreign, stale, or owner-driven-completed identity is non-mutating and returned as `InvalidOperation`. Reversible replacement rejection returns the exact builder artifact, retained UI maps to `RecoveryRequired` before owner `Closing`, an authenticated preserved Extension can be taken without consuming the supervisor notification, sticky recovery dominates ordinary Busy, and forgetting the handle does not cancel final-exit teardown. Facade fixtures prove the public outcome vocabulary while compiler diagnostics reject controller construction or cloning, acquisition from `ViewCx`/`UpdateCx`, operation cloning, scheduler deadline access, root-level promotion, raw lifecycle/transaction/restart types, and the existing raw authoring escapes. The public TestApp acquires this same bounded controller from the final heterogeneous application specification; native/web acquisition remains open. |
| Stateful/stateless listener publication | `cargo nextest run -p fret-ui --test stateless_listener_publication --test view_listener_publication --test render_once_into_element --test-threads=1 --no-fail-fast` | Pass: 24 tests |
| U8a event-time Entity allocation and lifetime domains | `cargo nextest run -p fret-runtime -E 'test(/application::entity_allocation_tests::/) or test(/lifetime_domain_resolution/) or test(handler_scope_preserves_the_executing_extension_lifetime_domain) or test(/view_nested_window_root_handler_/)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-ui --test view_listener_publication --test-threads=1 --no-fail-fast`; `python3 tools/test_vnext_authoring.py` | Pass: 17 runtime domain/propagation tests, 2 real Window-listener tests, and 4 compiler-backed authoring fixture tests. Covered sibling allocation, nested/Handler/View-nested stateless execution-origin propagation, foreign-attempt and missing-sealed-attempt rejection without carrier residue, most-restrictive comparable domains, value-preserving unrelated-domain rejection with zero residue, gate/pending-reason/origin-resolution/EntityStore/OwnerArena/CarrierLedger contention before transfer, reclaim preflight returning the exact owned Entity, domain-close fencing/one-time destruction, post-allocation panic, real event-time create/release, and direct-allocation rejection outside `UpdateCx`. |
| U8a Entity async execution-origin fencing | `cargo nextest run -p fret-runtime -E 'test(/(entity_task_completion_keeps_the_executable_origin_when_target_is_app_owned|entity_local_task_completion_keeps_the_executable_origin_when_target_is_app_owned|closing_the_target_entity_cancels_cross_origin_task_work|closing_the_execution_owner_cancels_cross_origin_task_work_but_keeps_target_live|unrelated_execution_and_target_domains_reject_entity_task_without_residue|queued_entity_task_completion_cannot_cross_execution_owner_close)/)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-runtime --test entity_task_authoring -E 'test(/extension_handler_entity_(task_queued_completion_cannot_cross_uninstall|local_task_completion_keeps_execution_domain)/)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-runtime --test entity_subscription_authoring -E 'test(/(extension_handler_entity_subscriptions_keep_execution_origin_and_both_close_fences|unrelated_extension_domains_reject_entity_subscription_before_source_publication)/)' --test-threads=1 --no-fail-fast` | Pass: 6 focused Task/TaskLocal tests plus 2 production Extension-handler Task tests and 2 production Extension-handler Subscription tests. Registration retains a sealed target Entity binding separately from the executable origin; code carriers, ingress, callback execution, restart attribution, and nested allocation use the executable origin, while Entity admission and target-close cancellation use the target binding. Separate execution-owner and target-owner indexes fence work when either axis closes. The real `ExtensionActivationCx -> HandlerCx::update -> UpdateCx` path proves Extension-to-App TaskLocal callback re-entry keeps Extension-domain allocation and a queued Task completion cannot cross uninstall. Unrelated Extension domains reject before source publication with zero work residue; queued source ingress cannot cross execution-owner close. |
| U8a typed activation outcome and narrow stateless authority | `cargo nextest run -p fret-runtime -p fret-ui -E 'test(/(handler_recovery_reporter_is_runtime_bound_and_one_shot|duplicate_requests_coalesce|equivalent_source_and_target_focus_requests_coalesce|distinct_source_and_target_focus_requests_conflict|typed_activation_accessibility_focus_request_obeys_active_focus_barrier|conflicting_context_and_returned_requests_fail_before_acceptance|public_entity_error_conversion_is_diagnostic_only|public_resource_error_conversion_is_diagnostic_only|public_task_error_conversion_is_diagnostic_only|public_subscription_error_conversion_is_diagnostic_only|current_head_stateless_typed_outcome_uses_published_product_and_root_effect_queue|drain_failure_preserves_command_prefix_and_exact_first_fault|recovery_grade_action_failure_is_not_reported_as_an_author_failure|stateless_runtime_failure_wins_before_a_later_callback_panic|handler_sealing_uses_listener_identity_instead_of_vector_position|published_typed_outcome_requests_are_independent_of_the_legacy_element_runtime_lease|author_failure_discards_context_built_requests_without_runtime_recovery|author_failure_keeps_state_and_revision_but_discards_semantic_requests|stateful_listener_merges_pointer_focus_with_returned_outcome_and_updates_scoped_state|stateful_runtime_failure_survives_author_swallow_and_discards_requests|stateful_runtime_failure_survives_author_rewrap|stateful_runtime_failure_wins_before_a_later_callback_panic|stateful_subscription_recovery_survives_author_swallow_and_discards_requests|replayed_foreign_resource_error_has_no_runtime_recovery_authority)/)' --test-threads=1 --no-fail-fast`; `python3 tools/test_vnext_authoring.py` | Pass: 25 focused behavior/recovery tests plus 9 positive and 68 negative compiler-backed authoring cases. Stateful and stateless Pressable share fixed `Result<ActivateOutcome, ActionFailure>` handlers; exact pre/post target admission rejects stale ingress before author code. Receiving-control and returned command/focus requests merge after exact target resolution, so equivalent focus requests coalesce and distinct targets fail before acceptance. Pointer and accessibility activation apply accepted focus requests through the same active focus-layer and trap policy. Author failure preserves mutation/revision with zero semantic requests. Public Entity/Resource/Task/Subscription conversions retain diagnostics only. A runtime-issued proof records the first actual recovery-grade operation failure and is bound one-shot to the exact runtime, Window, publication, and handler binding. Checked Task/Subscription operations observe whether the operation itself started recovery; a deliberately wrong Subscription receipt proves that author swallowing cannot downgrade that transition. Rewrap, cross-runtime replay, or a later panic likewise cannot forge or replace the proof. Drain failure preserves an already consumed command prefix and exact first restart reason. The opaque sibling runtime/UI invocation context exposes no raw Application. Downstream positive cases exercise owner-bound Task admission, stateful Resource propagation, stateless Resource read, captured-Entity update, command, and focus; negative cases reject broad stateless authority, direct stateless Task/Subscription creation, Application deref, thread transfer, and invocation-borrow escape. |
| U8a fixed/keyed/conditional child contracts | `cargo nextest run -p fret-ui -E 'test(/publication::authoring_composition_tests::/) or test(/element_key::tests::/) or test(fixed_array_children_preserve_positional_focus) or test(view_placement_and_fixed_children_preserve_focus) or test(canonical_key_preserves_focus_across_republication)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-ui --test-threads=1 --no-fail-fast`; `python3 tools/test_vnext_authoring.py`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 17 focused identity/composition/retirement tests and the complete 1,624-test UI suite. Fixed arrays/tuples preserve positional structure; runtime-sized unkeyed collections are excluded. Canonical exact keys retain code-free equality data independently of the stable diagnostic fingerprint, reject duplicate and colliding keys before child lowering, preserve the current head on failure, and keep surviving Entity element/placement plus eligible focus across keyed insertion/reorder. Reorder-time dispatch resolves the exact canonical interaction path and invokes only the sealed Handler owned by the corresponding keyed Entity. Removal retires the exact placement; reinsertion keeps the logical element coordinate with a fresh placement. `optional_child(None)` creates no placement and does not shift a later sibling; sealed Left/Right branches have distinct identities and exact retirement. The authoring fixture now passes 9 positive and 68 negative rustc cases, including Vec/mapped-iterator, Hash-only key, sealed-trait implementation, `Option<T>: IntoElement` rejection, and direct lifecycle startup-capability decomposition. The defaults-disabled facade fixture constructs `ElementKey`, fixed/keyed children, `optional_child`, and `EitherElement` without an owner-crate import. |
| Current-head platform text input | `cargo nextest run -p fret-ui -E 'test(/current_head_.*platform_text_input/) or test(/platform_phase_unavailable_models/)' --test-threads=1 --no-fail-fast` | Pass: 4 tests. Query and both edit paths use the exact publication product while the legacy runtime is borrowed; bound queries synchronize current model revisions, and leased or stale model cleanup removes only publication-local timer targets; same-ID replacement cannot reach retired hook state; panic preserves the primary payload and records the exact Window/publication/platform-text-input phase |
| Current-head paint and action state | `cargo nextest run -p fret-ui -E 'test(/current_head_.*paint/) or test(/action_state_writes/) or test(/current_head_stateless_action/)' --test-threads=1 --no-fail-fast` | Pass: 4 tests. Paint reads only the current product and appends to the caller-owned Scene; same-ID replacement cannot reach retired paint or action state. Paint panic records the exact Window/publication/paint phase and resumes the primary payload. Stateless Window-root handlers mutate timer/transient state through the admitting phase even while the legacy `ElementRuntime` is borrowed |
| Exact current-head phase matrix | `cargo nextest run -p fret-ui --lib -E 'test(/current_head_/) or test(stale_published_typed_state_drop_panic_fences_window_execution) or test(published_managed_surface_and_debug_virtual_list_do_not_reenter_legacy_state) or test(nested_render_root_during_layout_defers_window_snapshot_publish_until_post_layout)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-ui --test stateless_listener_publication --test-threads=1 --no-fail-fast` | Pass: 13 library tests and 14 publication-listener tests. One exact borrowed current-product phase covers recursive layout/Scroll measurement, ManagedSurface/debug-virtual-list state, post-layout runtime-snapshot refinement and command availability, paint, pointer/keyboard/timer dispatch, accessibility/semantics publication and dispatch, typed stateless outcomes, action state, and platform text-input query/edit. Holding the legacy `ElementRuntime` lease cannot redirect those paths. Layout, paint, dispatch, platform-text-input, and stale typed-state destructor panics preserve the primary payload, record the exact Window/publication/phase fault, close ordinary admission, and leave authority shutdown available. |
| Ordinary interaction snapshot/patch | `cargo nextest run -p fret-ui -E 'test(/(probe_render_restores_interaction_catalog_and_callsite_identity|duplicate_or_unstable_registration_permanently_rejects_the_identity|focus_only_patch_excludes_text_targets_until_selection_and_ime_are_closed|ime_preedit_disposition_is_closed_and_payload_free|traversal_and_layer_hook_gates_do_not_create_programmatic_focus_barriers|interaction_patch_focus_target_must_belong_to_an_active_visible_layer|fixed_array_children_preserve_positional_focus|candidate_panic_leaves_current_focus_and_head_unchanged|disabled_candidate_target_clears_focus_instead_of_forcing_it|focus_patch_does_not_transfer_pointer_capture|inert_candidate_ancestor_blocks_focus_restore|ordinary_republication_restores_exact_structural_focus_before_head_swap|roving_pressable_remains_eligible_for_programmatic_focus_restore|same_structural_identity_with_a_different_kind_does_not_inherit_focus|stable_view_placement_restores_focus_without_an_author_key|traversal_only_gate_does_not_block_programmatic_focus_restore|view_placement_and_fixed_children_preserve_focus|canonical_key_preserves_focus_across_republication|view_placement_preserves_outer_provenance_under_element_id_collision)/)' --test-threads=1 --no-fail-fast` | Pass: 19 tests. The snapshot carries only private code-free provenance plus a closed `Idle | Active` IME disposition; fixed structural and exact canonical-key descendants transfer eligible identity, while arbitrary Hash-only keys and runtime-sized unkeyed collections are excluded from ordinary authoring. View placement appends to rather than erases the exact outer occurrence, probe catalogs roll back, prepare validates active-layer/inert/kind/uniqueness gates, and a move-only candidate-bound patch restores eligible fixed-structure, canonical-key, or View-placement focus once while pointer capture resets. Text-input-region transfer remains intentionally deferred until caret/selection and host IME coordination are implemented together |
| Publication-owned ordinary Scroll patch | `cargo nextest run -p fret-ui -E 'test(/(scroll_snapshot_rejects_non_finite_offsets|ordinary_republication_restores_publication_owned_scroll_and_clamps_to_new_geometry|incompatible_publication_owned_scroll_keeps_the_candidate_baseline|ordinary_republication_preserves_distinct_external_scroll_handle_baselines|publication_owned_scroll_alias_classification_fails_closed|reconstruction_rebases_publication_owned_scroll_to_the_fresh_view_placement)/)' --test-threads=1 --no-fail-fast` | Pass: 6 tests. Detached mounting creates the private `Scroll(None)` state slot and classifies owner/accessory bindings. One publication owner plus accessories remains eligible, while an external owner, VirtualList owner, or duplicate publication owner sharing the handle fails closed. The code-free snapshot retains exact provenance, exact axis, and a finite non-negative offset; the complete-product-bound single-use patch writes only a fresh internal slot, preserves baseline on axis/provenance rejection, permits target geometry to clamp, rebases one unique same-Entity placement, and preserves distinct external/shared handle baselines. VirtualList raw pixel transfer remains excluded for ADR 0343's anchor product |
| Exact Window attachment coordinate | `cargo nextest run -p fret-runtime window_attachment_coordinate --no-fail-fast --test-threads=1`; `cargo nextest run -p fret-ui window_attachment --no-fail-fast --test-threads=1` | Pass: 2 runtime tests and 4 UI tests. The code-free, non-serializable coordinate retains exact generational Window/Workspace scopes, both stable keys, and the Window resolution stamp. Runtime validation rejects detached-to-attached drift and Workspace A -> B -> A ABA. The UI participant carries the exact current coordinate for every managed Window, rejects stale target and preserved-Window coordinates before the first retirement mutation, revalidates the complete preserved set before candidate construction without consuming a reconstruction target, and checks again immediately before source activation. A pre-activation mismatch runs no author activator, releases the reserved executor permit, and leaves the already committed head visible under fail-closed recovery. Tests use pre-transaction `reattach_window_scope` only to manufacture stale coordinates; no rejection/transaction path reattaches a Window or claims cross-process restoration. |
| Extension all-Window epoch participant | `cargo nextest run -p fret-ui -E 'test(/epoch_participant/)' --test-threads=1 --no-fail-fast` | Pass: 43 tests. Reversible preparation validates every managed runtime/UI/platform/attachment coordinate before mutation. Destructive retirement consumes the exact subset in stable order, preserves Window enrollment/binding, retains only code-free descriptors, and binds its unique participant to the originating reconstruction request. Before any retirement target is consumed, complete structural validation runs; stale attachment coordinates and exact targets with active IME preedit fail closed, while preserved Windows remain part of the structural/attachment barrier without making unrelated active preedit a blocker. Post-apply targets build owned inactive UI/runtime sibling pairs, rebase only one unique same-`GlobalElementId`, same-`EntityId` occurrence onto a fresh placement, validate the complete attachment set around candidate construction, and require the complete candidate set. Admission reserves every source permit before code runs; one exclusive store reservation publishes every sibling UI product and Window head atomically while disjoint Windows remain unchanged. Attachment is checked again before any committed source enters author activation code. Successful activation starts every managed source in stable order and retains its armed exact-source witness. The kernel-ready/no-proof transition releases all render pins under one final reaper, revalidates the complete runtime/source/barrier/UI product and attachment sets, then checks fresh placements, live placement owners, and independent owner/dependency Entity leases at exact revisions; primitive-only empty placement membership is valid. Reconstruction acknowledgement then transfers exact source/barrier authority and affected/preserved finalization pins into the ledger with the complete affected/preserved/absent Window identity. The private UI finalizer retains its store borrow through one atomic runtime completion call. That call releases pins under one reaper deferral, re-enumerates managed Windows, revalidates attachments, heads, replacement and preserved Entity/source liveness, commits, and only then reopens dispatch. Kernel-ready reaper fault, attachment/UI drift, source-owner closure, lost replacement or preserved Entity liveness, handoff abandonment, or safe-code proof bypass all fail closed. This fake handoff does not claim renderer submission or presentation. |
| Reconstruction managed-source activation | `cargo nextest run -p fret-runtime -p fret-ui -E 'test(/(reconstruction_batch_enters_kernel_ready_state_without_producing_proof|middle_reconstruction_activation_failure_cancels_started_source_and_aborts_tail|source_free_reconstruction_activation_does_not_require_execution_ports|reconstruction_source_activation_rechecks_the_exact_gate_after_the_final_reaper|missing_later_reconstruction_activation_releases_its_permit_before_final_reaping)/)' --test-threads=1 --no-fail-fast` | Pass: 5 tests. A sealed source-bound token ties managed registration to the exact source metadata, original activator carrier, reserved permit, and reverse-index capability. Stable multi-Window success consumes every permit without producing proof and retains the active-source witness. Middle failure closes the started prefix and removes the tail. A missing later prepared source abandons its permit before the one final activation reaper. After that reaper, any ordinary gate transition or member/source identity mismatch cancels all started sources instead of returning a false Activated state. Source-free activation touches no execution ports. |
| Reconstruction kernel-ready/no-proof gate | `cargo nextest run -p fret-runtime -p fret-ui --test-threads=1 --no-fail-fast -E 'test(disarmed_reconstruction_transfers_do_not_enter_a_second_owner_reaper) | test(consuming_owner_reap_flush_releases_its_depth_after_one_checkpoint) | test(consuming_owner_reap_flush_rejects_a_nested_guard_created_by_user_drop) | test(reconstruction_batch_enters_kernel_ready_state_without_producing_proof) | test(source_free_reconstruction_activation_does_not_require_execution_ports) | test(kernel_ready_no_proof_rejects_ui_product_drift_without_consuming_target) | test(kernel_ready_no_proof_rejects_owner_reap_fault_after_releasing_pins) | test(kernel_ready_no_proof_revalidates_active_source_owner_after_pin_reap) | test(kernel_ready_no_proof_requires_replacement_entity_liveness_at_checkpoint) | test(kernel_ready_no_proof_requires_entity_dependency_liveness_at_checkpoint) | test(kernel_ready_no_proof_accepts_primitive_only_replacement_membership)'` | Pass: 11 tests. The consuming deferral runs one final owner-reap checkpoint and releases its own depth without a second Drop checkpoint; a nested deferral retained by user Drop rejects success. Successful typestate transfers disarm the moved-from Activated, KernelReady, and accepted pending-guard Drops, so a pending owner remains unreaped until an explicit later checkpoint. The reconstruction transition checks runtime/UI/source/barrier state before pin release and again after the final reaper, then validates fresh placements, live placement owners, and exact owner/dependency Entity leases at the recorded revisions. Root-only and dependency-only lost leases fail closed, while primitive-only empty placement membership succeeds. UI drift consumes no target, owner-reaper panic preserves `AsyncWorkAccounting`, and a source owner entering `Closing` cannot pass. Success exposes only the kernel-ready/no-proof typestate; dropping it retires sources and fails reconstruction closed. The liveness result is a point-in-time checkpoint, not durable proof or a lifetime anchor for later acknowledgement. |
| Conditional U10b substrate acknowledgement/finalization | `cargo nextest run -p fret-runtime -p fret-ui -E 'test(/post_ack/) or test(multi_window_reconstruction_proof_completes_through_production_path) or test(reconstruction_proof_revalidates_entity_liveness_before_acknowledgement) or test(acknowledgement_time_ui_drift_uses_kernel_ready_recovery_classification) or test(dropped_reconstruction_proof_fails_closed_without_reopening_dispatch)' --test-threads=1 --no-fail-fast` | Pass: 9 tests. The production-shaped private substrate validates the entire replacement-plus-preserved UI/attachment set before acknowledgement, then retains exact all-Window authority through final pin release, one reaper, runtime revalidation, and atomic commit. Two affected Windows plus one preserved Window complete together; affected and preserved sources remain active until Window shutdown and unregister exactly once. Replacement or preserved Entity loss, final UI-product drift, handoff Drop, and unaccepted proof loss fail closed without reopening dispatch or panicking. This does not prove the ordinary V1 retained-UI departure path, renderer/surface presentation acknowledgement, or final epoch advancement, and it cannot count as U9a exit or U10b production-enablement evidence. |
| Component Resource publication | `cargo nextest run -p fret-ui --test component_resource_observation --no-fail-fast` | Pass: 7 tests. Direct and nested components observe App, Workspace, and Window scopes, and each committed scoped update invalidates only the exact publication placement |
| Stateless listener Entity-update scope | `cargo nextest run -p fret-runtime -E 'test(handler_scope_rejects_a_foreign_application_before_entity_update)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-ui --test stateless_listener_publication --no-fail-fast --test-threads=1` | Pass: 1 runtime test and 14 UI tests. The UI regressions prove that a stateless component listener updating an explicitly captured Entity resolves a Window override and a Workspace fallback from the exact admitted handler scope. The lifetime-bound sibling-runtime token is opaque, non-cloneable, and non-author-constructible; the runtime rejects a foreign Application before entering the update callback. Ordinary authors receive neither `ScopeId` nor mutable `Application` from this fix |
| Required Resource retry | `cargo nextest run -p fret-runtime -E 'binary(view_publication) or test(required_missing_retry_waits_for_extension_resource_commit)' --test-threads=1 --no-fail-fast` | Pass: 47 tests. A failed current-placement lookup leaves the Window head unchanged and retains only code-free coordinates. Unrelated scopes and a rejected Extension batch schedule nothing; an eligible direct or committed Extension provider schedules once. Newer failure rearms, successful lookup or committed omission clears, and prepared abort, rebind, detach, and retirement preserve the declared boundary |
| Extension replacement disposition | `cargo nextest run -p fret-runtime -E 'binary(extension_replacement) or test(/extension::manifest/) or test(/extension::transaction/)' --test-threads=1 --no-fail-fast` | Pass: 96 tests. The manifest records `Reject`, `Reset`, or `Migrate` under contract version 3 and defaults to `Reject`. Version 3 makes provider-local contribution identity an explicit wire break; both obsolete contract 2 and unknown contract 4 manifests are rejected. `Reject`, missing migration support, and clean encoder failure preserve the installed generation before destructive close; `Reset` transfers no old state. `Migrate` seals one exact transaction-bound batch before owner close, decodes only after old-owner zero, and publishes the migrated Resource with the new graph. Reconstruction activation additionally proves final gate revalidation and permit-before-reaper ordering. |
| Resource migration batch substrate | `cargo nextest run -p fret-runtime -E 'test(/resource::migration::tests::(migration_|erased_capture|sealed_batch)/)' --test-threads=1 --no-fail-fast` | Pass: 5 tests. Exact erased capture restores every source slot without revision or change publication. Capturing/sealed batches and decoder inputs are move-only; duplicate, missing, extra, foreign-transaction, replay, and unconsumed-token paths fail closed |
| Operational Extension Resource migration | `cargo nextest run -p fret-runtime -E 'test(/migrate_/) or test(/abandoning_a_sealed_migration/)' --test-threads=1 --no-fail-fast` | Pass: 14 tests. Departing encoders run while the old owner is Open and restore exact source/codec carriers before seal; opening decoders run only after old typed state and codec census reach zero. Missing support and clean multi-source encode failure preserve the installed generation. Encoder-side restart and decoder errors preserve the sticky first fault, restart-only outcomes return no admitted opening Extension, partial decode cleanup destroys every opening carrier, and normal abandonment uses one deferred-reaper batch with transaction-level attribution |
| Runtime-owned Extension transaction lifetime | `cargo nextest run -p fret-runtime -E 'test(/(public_transaction_handle|preclose_replacement_rejection|pending_transaction_deadline|unrepresentable_extension_timeout|forgotten_reset_handle|never_polled_handle|explicit_poll_cannot|late_poll_teardown_panic|existing_restart_prevents|forgotten_handle_does|forgotten_extension_uninstall_deadline)/)' --test-threads=1 --no-fail-fast` | Pass: 11 tests. The public handle is an opaque no-Drop identity. Pre-close rejection allocates no slot; pending replace/uninstall exposes one independently finite host deadline even when owner quiescence is unbounded. Drop, `mem::forget`, never-poll, late-poll teardown unwind, sticky-restart, and runtime-shutdown paths remove ledger-owned state and opening carriers without retaining the runtime or leaving a Busy slot. Deadline expiry polls owner quiescence first, so the exact Subscription blocker remains the sticky first fault instead of a generic transaction abandonment reason |
| Runtime-owned Extension root session | `cargo nextest run -p fret-runtime -E 'test(/extension::transaction::tests::(pure_data_extension_opens_an_active_session_without_an_activation_ticket|forgotten_required_activation_blocks_graph_mutation_and_expires_to_restart|expired_activation_ticket_never_invokes_author_code|activation_completion_cannot_cross_its_deadline|author_error_cannot_forge_the_runtime_activation_deadline|activation_error_crossing_the_deadline_uses_runtime_disposition|activation_panic_crossing_the_deadline_uses_runtime_disposition|runtime_shutdown_destroys_extension_root_session_retention)/) or test(/extension_session_retains_a_dropped_(task|subscription)_handle_until_uninstall/) or test(/extension_subscription_(decode_failure|decode_panic|callback_panic)/)' --test-threads=1 --no-fail-fast` | Pass: 13 tests. Every committed generation owns a runtime root session. Pure-data generations require no ticket; required executable generations remain admission-closed until complete activation. Runtime time owns entry and terminal deadline classification for success, error, and panic, so author errors cannot forge the restart reason. Exact Task and Subscription work outlives dropped public observation handles, preserves natural Task completion, and is cancelled by replacement, uninstall, or shutdown. Production Extension Subscription activation uses a code-free inbox and counted route; ordinary decode failure retires with exact attribution, while decoder and callback panics record distinct exact Extension/contribution phases and retain both route and execution blockers |
| Extension transaction host deadline | `cargo nextest run -p fret-launch --test-threads=1 --no-fail-fast`; `cargo clippy -p fret-launch --all-targets -- -D warnings`; `cargo check -p fret-launch --target wasm32-unknown-unknown` | Pass: 112 native host tests, native lint, and wasm check. Desktop normal and suspended paths merge the runtime deadline into event-loop `ControlFlow`; web waits until the deadline, executes one bounded runtime poll when due, and opens a new host turn if the current turn already spent its poll budget |
| Staged Extension Resource and migration codec carriers | `cargo nextest run -p fret-runtime -E 'test(/(workspace_close_destroys_the_scope_codec|registered_migration_codec_exactly_once|staged_resource_and_codec|preclose_guard_rejection_returns_unadmitted_resource_and_codec|codec_registry_rejects|typed_codec_erases|rejected_migratable_resource_returns)/)' --test-threads=1 --no-fail-fast` | Pass: 8 tests. Typed codecs validate exact type and source routes before user decode; rejected runtime/origin admission returns the intact value-plus-lease carrier. After opening-owner reservation, staged Resource values and codecs remain counted as `TypedState` and `CodeRegistry` across pending quiescence. Clean pre-close rejection returns both without residue; commit transfers the same carriers into `ResourceStore` and the codec registry. Reset invokes neither codec, while exact scope close, uninstall, and runtime shutdown destroy a registered codec exactly once |
| U8a exact Resource provider authority | `cargo nextest run -p fret-runtime -E 'test(resource_staging_requires_the_exact_declaring_extension_and_returns_rejected_values) or test(runtime_provider_rejects_an_extension_declaration_without_taking_the_value) or test(unrelated_extension_cannot_shadow_an_active_resource_declaration) or test(restore_rejects_tampered_provider_authority_before_decode) or test(migration_batch_rejects_source_provider_mismatch_before_capture) or test(restore_revalidates_origin_after_decode_before_publishing) or test(restore_revalidates_duplicate_provider_after_decode_before_publishing)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-runtime --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-runtime -p fret-ui --test-threads=1 --no-fail-fast` | Pass: 7 focused authority tests, all 1,048 runtime tests, and all 2,672 runtime/UI tests. `Resource::new`/`transient`/`snapshot_bytes` declare Runtime-root authority; an Extension declaration binds one exact stable `ExtensionId`. Runtime provision rejects Extension declarations without taking or dropping the caller value. Registrar staging accepts only the declaring Extension and returns unrelated or Runtime-declaration values intact. An unrelated Extension cannot shadow the same Resource ID/schema at another scope; graph fingerprint/revision, live value, and invalidation state remain unchanged. Snapshot format v2 carries code-free provider metadata and rejects tampering before decode. Move-only migration capture validates the exact provider independently of the cloneable durable snapshot. Restore repeats the full provider, target scope/generation, schema/migration, and duplicate preflight after author decode and drops an unpublishable decoded value without replacing the exact failure. |
| U8a focused typed App Resource migration authoring | `cargo nextest run -p fret-runtime -j1 --no-fail-fast -E 'test(managed_builder_freezes_the_explicit_replacement_policy) or test(managed_builder_freezes_typed_app_resource_migration_routes) or test(rejected_focused_migration_returns_value_and_codec_for_exact_retry) or test(focused_builder_migrate_reconstructs_the_old_app_resource_value) or test(focused_builder_missing_migration_route_is_a_clean_preclose_rejection)'`; `python3 tools/test_vnext_facade_authoring.py`; `cargo nextest run -p fret-runtime -j1 --no-fail-fast`; `cargo nextest run -p fret-runtime -p fret-ui -j1 --no-fail-fast`; `cargo clippy -p fret-runtime -p fret-ui -p fret --all-targets -j1 -- -D warnings` | Pass: 5 focused migration tests, the defaults-disabled facade-only contract, all 1,048 runtime tests, all 2,672 runtime/UI tests, and runtime/UI/facade strict lint. `fret::resource::{Migration, CodecError, ResourceSchema}` plus `ExtensionBuilder::provide_migratable_app_resource` expose exact typed App Resource routes without raw codec-registry or migration-batch authority. `Migration<T>` is move-only; the target schema is accepted implicitly, accepted source schemas are code-free, and every generation that can later be a source supplies an encoder. Invalid declaration or finished-builder rejection returns the exact value and recipe for retry. A real v1-to-v2 replace decodes old bytes instead of publishing the staged default; a missing route rejects before owner close with the live graph, value, admission, and restart state unchanged. The facade fixture compiles the definition, rejects recipe cloning, and rejects raw migration internals. Per-scope Resource migration remains conditional on a concrete product; packaged lifecycle-owned live replacement belongs to U24a. |
| U8a provider-local contribution identity | `cargo nextest run -p fret-runtime -E 'test(/(local_contribution_keys_use_the_canonical_stable_id_wire_form|contribution_declaration_wire_uses_a_provider_local_key|local_contribution_keys_are_namespaced_by_extension|duplicate_local_contribution_key_is_rejected_with_exact_provider|same_local_resource_key_keeps_exact_provider_scope_and_uninstall_path|same_local_capability_key_activates_independently_per_extension|typed_multi_provider_point_order_is_independent_of_batch_input_order|retained_extension_point_entries_revalidate_their_provider_origin_on_decode|exclusive_point_override_replaces_visibility_and_uninstall_restores_provider)/)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-runtime --test-threads=1 --no-fail-fast` | Pass: 9 focused tests and all 1,048 runtime tests. `LocalContributionKey` uses the canonical 32-hex wire value, the declaration field is `local_key`, and the old `id` form is rejected under runtime contract version 3. Graph-global state uses `(ExtensionId, LocalContributionKey)`: two providers may reuse one key for independent commands, differently scoped Resources, Handler capabilities, and deterministic multi-provider point entries. Uninstall removes only the exact provider contribution; retained point-entry rejection keeps the exact point, provider, and local key. A duplicate key within one Extension fails staging with its exact provider and key, while exclusive semantic identity checks remain independent. |
| U8a managed Extension definition and root session | `cargo nextest run -p fret-runtime -E 'test(/extension::authoring::tests::(managed_|handler_activation_rejects_|later_managed_recipe_failure)/) or test(/extension::transaction::tests::(preclose_guard_rejection_returns_unadmitted_managed_recipe_for_exact_retry|runtime_shutdown_drops_admitted_prepared_managed_program_steps_individually|transaction_ledger_shutdown_drops_pending_commit_managed_program_steps_individually|pending_commit_drop_batches_managed_programs_under_one_owner_reap_deferral|managed_carrier_accounting_fault_cannot_replace_transaction_deadline|existing_restart_reaps_opening_owner_after_managed_carrier_cleanup)/) or (binary(entity_subscription_authoring) and test(/managed_/)) or test(managed_extension_builder_installs_pure_data_resource_without_activation_ceremony)' --test-threads=1 --no-fail-fast`; `python3 tools/test_vnext_facade_authoring.py`; `cargo nextest run -p fret-runtime --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-runtime -p fret-ui --test-threads=1 --no-fail-fast` | Pass: 45 focused managed-author tests, the defaults-disabled facade-only fixture, all 1,048 runtime tests, and all 2,672 runtime/UI tests. `Extension::builder` can stage an exact-provider App Resource plus required root Handler, Task, and Subscription recipes without a live Application. Move-only declaration receipts store inert recipes only in their originating builder; commit creates runtime-private exact-generation slots and transfers the complete program into one counted carrier. Managed activation keeps ordinary dispatch closed through every recipe and Window finalization, while runtime time owns deadline/error/panic disposition. Rejected pre-close admission returns the same inactive recipe for retry. Root-session retention, uninstall, and shutdown own exact Task and Subscription lifetimes; natural Task completion, unexpected executor exit, future panic, and driver acknowledgement preserve their distinct dispositions. The managed Handler commits its App/unit/category descriptor, resolves only the current provider-local generation, keeps ordinary author errors as data, and records an exact panic first fault. Prepared, pending-commit, Handler, source, callback, future, and sibling Drop failures are isolated with sticky first-fault arbitration. `ExtensionSessionCx` exposes only exact-provider App Resource access, and Task recipes receive only cancellation observation. The fixture rejects slot clone/reuse and raw manifest/registrar/commit/transaction/activation/Handler/ticket/dispatcher/spawner/Source/codec access. This row proves the definition slice; lifecycle-owned installation and first Window are proven by the startup, specification, and TestApp rows above. |
| U8a exact Extension child-session kernel | `cargo nextest run -p fret-runtime -j1 --no-fail-fast -E 'test(/child_session|current_child|batch_child_close|final_exit_can_recover|future_scope|scope_close_retains|detaching_windows_closes|ui_managed_window_shutdown_retires/) or test(detach_plan_rejects_resolution_overflow_without_mutating_scope_graph) or test(detach_overflow_rejects_before_closing_the_workspace_subscription_child) or test(workspace_close_policy_is_sticky_until_the_closing_generation_retires) or test(pending_close_windows_rejects_a_detach_windows_retry) or test(pending_detach_windows_rejects_a_close_windows_retry)'`; `cargo nextest run -p fret-runtime -j1 --no-fail-fast`; `cargo nextest run -p fret-runtime -p fret-ui -j1 --no-fail-fast`; `cargo clippy -p fret-runtime --tests -j1 -- -D warnings` | Pass: the focused child-session/transaction/scope-close matrix, all 1,030 runtime tests, all 2,615 runtime/UI tests, and runtime test-target lint. Every child has the exact `(ExtensionId, LocalContributionKey, ScopeId)` identity and a runtime-created direct descendant owner under the exact pending root generation. Admission validates the live scope kind/generation before owner creation; duplicate, foreign, wrong-kind, stale-root, and unknown Extension owners fail closed without residue. Root activation cannot complete until the entire runtime-declared cohort is active. Ordinary and UI-managed scope close retain one Application-owned move-only close cohort across `Pending`, reject competing Extension transactions, wait for exact owner-subtree retirement, and remove every reverse index before scope publication/retirement completes. Stable scope-key reuse creates a fresh generation and cannot consume the retired child. The first Workspace close policy is encoded in its Closing state across `Pending`; an opposite-policy retry returns an exact non-mutating mismatch, while the original policy continues the same child-close claim. `DetachWindows` prepares every attached Window resolution-stamp transition before the first child-close claim; overflow leaves attachment, child admission, queued ingress, pending-close state, and restart state unchanged, while success closes only the Workspace child. FinalExit resumes the same exact pending claim, and terminal proof requires all child-session maps empty. Typed per-scope Resource, Task, and Subscription recipes now consume this kernel; focused dependency authoring is proven separately above; focused App Resource migration is proven separately below; per-scope Resource migration and any further narrow scoped context remain conditional on a concrete product. |
| U8a typed per-scope Resource authoring, current/future activation, and exact scope close | `cargo nextest run -p fret-runtime -j1 --no-fail-fast -E 'test(/(scoped_resource|current_scoped_resource|future_scoped_resource|managed_scope_factor)/) or test(bootstrap_scope_factory_failure_retires_the_partial_child_cohort_during_final_exit) or test(scope_close_retains_the_exact_child_claim_until_owner_retirement_finishes) or test(detaching_windows_closes_only_the_workspace_child_session) or test(ui_managed_window_shutdown_retires_its_exact_extension_child_session)'`; `cargo nextest run -p fret-runtime -j1 --no-fail-fast`; `cargo nextest run -p fret-runtime -p fret-ui -j1 --no-fail-fast`; `cargo clippy -p fret-runtime -p fret-ui -p fret --all-targets -j1 -- -D warnings`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 19 focused descriptor/current/future/mutation/replacement/retirement tests, all 995 runtime tests, all 2,580 runtime/UI tests, runtime/UI/facade all-target lint, and the defaults-disabled facade fixture. `ExtensionBuilder::{each_workspace_resource, each_window_resource}` returns a move-only typed slot consumed by `scoped_resource::provide`; ordinary authors cannot name the raw selector, factory ID/context, or scope identity. A code-free selector plus exact Resource descriptor changes the graph fingerprint, while callback code and captures remain in a counted root-owned `FnMut` carrier. Current and future values install under the exact child origin; future values remain unannounced until scope commit, then publish one change and invalidate exact missing/observed dependencies. Provider and execution origins remain distinct during mutation, so unrelated or sibling Extension code is rejected before its callback can enter the provider carrier. Ordinary and scoped declarations share preflight even with zero matching scopes; replacement requires stable descriptor/type/selector/target contracts before destructive close. Scope close, replacement, uninstall, and FinalExit retire exact child values and factory carriers. Exact child Task and Subscription authoring are proven separately below; focused dependency authoring is proven separately above; focused App Resource migration is proven separately below; per-scope Resource migration remains a conditional product-driven follow-on; the application-spec controller path is proven above. |
| U8a typed per-scope Task authoring and exact child acknowledgement | `cargo nextest run -p fret-runtime -j1 scoped_task --no-fail-fast`; `cargo nextest run -p fret-runtime -j1 --no-fail-fast`; `cargo nextest run -p fret-runtime -p fret-ui -j1 --no-fail-fast`; `cargo clippy -p fret-runtime -p fret-ui -p fret --all-targets -j1 -- -D warnings`; `python3 tools/test_vnext_facade_authoring.py` | Pass: 11 focused scoped-Task tests, all 1,006 runtime tests, all 2,591 runtime/UI tests, runtime/UI/facade all-target lint, and the defaults-disabled facade fixture. `ExtensionBuilder::{each_workspace_task, each_window_task}` returns one move-only `ScopeTaskSlot` consumed by `scoped_task::run`; the recipe receives only `TaskCancellation`, while raw scope, Task ticket, executor permit, dispatcher, spawner, Application, and owner identity stay hidden. The code-free selector/output descriptor changes the graph fingerprint while recipe code remains in the counted factory carrier. Executor capacity is reserved before Task carrier registration, retention binds to the exact child generation, and every current or future factory output is staged before any driver submission. Future scope publication and atomic child activation complete before submission. If a later factory cleanly rejects, each already-staged unsubmitted Task is intentionally cancelled, synchronously acknowledged, exactly reaped, and removed from child retention before the unpublished scope rolls back; the same stable key can retry with zero driver, Task, carrier, or child residue. Driver loss and panic name the exact child owner. Natural completion releases child retention without cancellation, closing one scope leaves sibling/root work live, and replacement, uninstall, and FinalExit wait for every exact driver acknowledgement. Exact child Subscription authoring is proven separately below; focused dependency authoring is proven separately above; focused App Resource migration is proven separately below; per-scope Resource migration and further scoped context remain conditional product-driven follow-ons; the application-spec controller path is proven above. |
| U8a typed per-scope Subscription authoring and exact child source acknowledgement | `cargo nextest run -p fret-runtime -j1 --no-fail-fast -E 'test(/scoped_subscription/) or test(current_scope_factory_rejection_precedes_staged_subscription_drop_panic) or test(final_exit_waits_for_every_scoped_subscription_unregister_acknowledgement) or test(detach_plan_rejects_resolution_overflow_without_mutating_scope_graph) or test(detach_overflow_rejects_before_closing_the_workspace_subscription_child)'`; `cargo nextest run -p fret-runtime -j1 --no-fail-fast`; `cargo nextest run -p fret-runtime -p fret-ui -j1 --no-fail-fast`; `cargo clippy -p fret-runtime -p fret-ui -p fret --all-targets -j1 -- -D warnings`; `python3 tools/test_vnext_authoring.py`; `python3 tools/test_vnext_facade_authoring.py`; `python3 tools/check_layering.py`; `python3 tools/check_vnext_topology.py` | Pass: 16 focused scoped-Subscription/scope-detach tests, all 1,022 runtime tests, all 2,607 runtime/UI tests, runtime/UI/facade all-target lint, both compiler-backed authoring gates, and both workspace boundary gates. `ExtensionBuilder::{each_workspace_subscription, each_window_subscription}` returns one move-only `ScopeSubscriptionSlot` consumed by `scoped_subscription::listen`; each recipe constructs a source plus event-only callback while raw scope, source/driver permits, dispatcher, Application, and owner identity remain hidden. The code-free selector/output descriptor changes the graph fingerprint while source/callback code remains counted. Every current or future source, route, callback, and exact child retention is registered before any source activates. A later clean factory rejection aborts every prepared source and registration before unpublished-scope rollback, preserving stable-key retry with zero source, Subscription, carrier, or child residue. Descriptor/admission panic keeps source and callback Drop isolated; runtime-clock deadlines and exact future-scope failure dispositions are fixed before cleanup faults can publish a competing restart reason. Exact ingress revalidates the full `(ExtensionId, LocalContributionKey, ScopeId, SubscriptionId, CodeOrigin)` child identity. Activation error and callback panic name the exact child owner and scope. Closing one scope fences queued callbacks and leaves sibling/root sources live. A reversible `DetachWindows` planning failure occurs before child closure and leaves the installed callback reachable; replacement and uninstall retire the old generation before activating the new cohort, and FinalExit waits for every scoped unregister acknowledgement. Focused dependency authoring is proven separately above; focused App Resource migration is proven separately below; per-scope Resource migration and further scoped context remain conditional product-driven follow-ons; the application-spec controller path is proven above. |
| Retained virtual list | `cargo nextest run -p fret-ui --lib -E 'test(/virtual_list/)' --no-fail-fast` | Pass: 69 tests |
| Frame-local provider | `cargo nextest run -p fret-ui --lib -E 'test(/provider/)' --no-fail-fast` | Pass: 8 tests |
| Runtime frame carrier | `cargo nextest run -p fret-runtime --lib -E 'test(/frame_carrier/) or test(/frame_value/)' --no-fail-fast` | Pass: 10 tests |
| Runtime carrier teardown arbitration | `cargo nextest run -p fret-runtime application::panic_tests::` | Pass: 22 tests. Clean release unregisters the main carrier before optional owner reaping; value panic, accounting fault, reaper panic, actual Rust unwind, compound outer-lease accounting, and relative depth restoration when user Drop retains a nested deferral remain distinct and fail closed. Extension close-guard Drop isolates restart and owner-poison borrow panics rather than replacing an active unwind |
| Pending Window declaration carrier | `cargo nextest run -p fret-runtime --lib -E 'test(/census::tests::/) or test(/handler_binding::tests::/) or test(/subscription_binding::declaration::tests::/)' --no-fail-fast` | Pass: 10 tests. Pending Handler and source activator values move with their exact lease, terminal cleanup uses the original ledger, and a source destructor panic keeps its blocker plus exact restart reason. Reversible transferable release returns the still-live value only after no-reap unregister and poisons the exact owner on accounting uncertainty |
| External Window publication census | `cargo nextest run -p fret-ui --test window_ui_publication`; `cargo nextest run -p fret-ui publication::tests::`; `cargo nextest run -p fret-runtime window_publication --test-threads=1 --no-fail-fast`; `python3 tools/test_vnext_authoring.py` | Safe publication requires the retention-registered prepared typestate. Preparation derives Entity, resolved Resource-provider, Handler, and Subscription origins and binds the move-only inventory to one runtime/Window/publication coordinate. `fret-ui` marks only its exhaustively audited sealed product complete; the product now also retains code-free platform Window, last-successful bounds, and root-name reconstruction coordinates. Legacy typed/model/global state, static SVG pointers, diagnostics callsite pointers, and test behavior remain incomplete. Replacement still requires one exact old-product proof before activation. Partial multi-origin cleanup and index-removal panic keep named blockers, poison admission, and run no new activator |
| Application/UI lifetime and Extension departure | `cargo nextest run -p fret-runtime -E 'test(/extension::transaction::tests/) or test(/window_publication::authority::tests/)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-ui -E 'test(/publication::tests::/) or binary(window_ui_publication)' --test-threads=1 --no-fail-fast` | Pass: 62 runtime and 60 UI tests at the retained-inventory checkpoint; the dedicated participant row records the newer conditional substrate. One strong anchor keeps accounting alive through Application-first drop and UI abandonment. Per-publication inventories validate exact runtime coordinates, Extension ancestors, and generations before registration. A sealed production product is complete and does not block a disjoint departure; known legacy/static/diagnostics products remain incomplete. Ordinary V1 exact retained-UI intersections now request recovery before `Closing`; reversible all-Window preflight, destructive retirement, reconstruction, atomic visibility/source activation, and ledger-owned finalization through commit remain conditional U10b substrate reachable only through an explicit unsafe, runtime-bound owner-crate test authority. Complete interaction transfer, renderer/surface presentation, and final epoch coordination are conditional U10b work rather than U9a blockers. |
| Ordinary V1 retained-UI Extension disposition | `cargo nextest run -p fret-runtime -E 'test(replacement_with_exact_retained_window_ui_is_restart_only_before_close) or test(uninstall_with_exact_retained_window_ui_is_restart_only_before_close) or test(cascade_with_exact_retained_window_ui_is_restart_only_before_close) or test(replacement_with_multi_extension_window_ui_is_restart_only_before_close) or test(uninstall_with_one_extension_across_two_windows_is_restart_only_before_close) or test(retained_window_ui_does_not_block_fresh_install_or_disjoint_uninstall) or test(disjoint_complete_window_ui_product_does_not_block_replacement)' --test-threads=1 --no-fail-fast` | Pass: 7 tests. Exact retained-UI intersection on replace, uninstall, dependent cascade, two-Extension attribution, and one-Extension/two-Window attribution returns `RestartRequired(WindowUiReconstructionUnavailable)` before a transaction exists or any departing owner leaves `Open`; graph fingerprint/revision, current heads, and retained products remain unchanged. Fresh install plus complete-disjoint replace/uninstall still finish in-process. The conditional all-Window route is reachable only through an explicit `#[doc(hidden)] unsafe` runtime-bound owner-crate regression seam and is not part of ordinary safe V1 replace/uninstall. |
| U9a mandatory retained-path blocker matrix | `cargo nextest run -p fret-runtime -p fret-ui -p fret-launch -E 'test(legacy_typed_values_detach_both_frame_buffers_for_isolated_teardown) or test(ordinary_window_state_drop_isolates_every_legacy_typed_value) or test(legacy_model_bound_window_product_remains_restart_only_until_model_provenance_closes) or test(static_svg_window_product_remains_restart_only_until_pointer_provenance_closes) or test(task_candidate_waker_drop_panic_quarantines_without_false_zero) or test(typed_output_drop_panic_poisoning_prevents_false_zero) or test(synchronously_dropped_unregister_driver_rejects_activation_and_retains_a_restart_blocker) or test(uncancellable_platform_completion_rejects_stale_origin_before_reused_token_dispatch) or test(publication_is_a_named_epoch_blocker_until_replaced_and_closed) or test(dropping_a_nonempty_window_ui_runtime_retires_products_and_fails_closed) or test(owned_owner_reap_deferral_unwind_balances_without_running_user_drop) or test(frame_carrier_unwind_unregisters_without_running_pending_owner_reaper) or test(caught_frame_scope_panic_preserves_blocker_without_reaping_pending_owner) or test(sibling_cleanup_guard_rejects_a_foreign_frame_scope_without_consuming_it) or test(first_window_render_once_and_advanced_lowering_share_one_outer_frame_carrier) or test(failed_first_window_lowering_releases_the_outer_frame_carrier) or test(early_root_drop_panic_keeps_the_outer_frame_scope_counted) or test(candidate_panic_leaves_current_focus_and_head_unchanged) or test(isolated_candidate_cleanup_panic_keeps_outer_attempt_counted) or test(legacy_runner_keeps_process_code_blocked_after_runner_and_driver_escape)' --test-threads=1 --no-fail-fast` | Pass: 20 tests. The matrix covers legacy generic typed state, explicitly incomplete model/static-pointer products, queued Task/Subscription/completion work, named external Window publications, unwind-safe owner-reap accounting, the complete first-Window lowering extent, and escaped desktop runner/driver state. A foreign runtime cannot consume the frame scope's cleanup deferral, and rejection leaves the original carrier cleanly releasable. Clean frame/publication teardown returns to baseline; destructor, accounting, candidate, or isolated-cleanup failure preserves a named blocker and the first mode-neutral recovery reason instead of reporting false old-epoch zero. The desktop test also proves the process gate blocks a later runtime after the runner, Application, and driver escape. Web construction is compiler-wired to the same process gate and is checked by the separate wasm build row; no browser lifetime behavior is inferred from compilation. |
| Resource provider install/replacement/removal and snapshot replay | `cargo nextest run -p fret-runtime -E 'test(required_missing_retry_waits_for_extension_resource_commit) or test(extension_resource_replace_and_remove_retry_only_the_exact_current_placement) or test(duplicate_snapshot_restore_rejects_before_decode_and_preserves_existing_target)' --test-threads=1 --no-fail-fast` | Pass: 3 tests. Fresh Extension provider install, provider replacement, and removal invalidate only the exact current placement; an unaffected current control placement remains present in every republished head and is never invalidated. Candidate preparation and abandoned retries preserve the old head until a successful publish, and missing-provider retry remains fail-closed. Replaying the same durable snapshot rejects as `DuplicateProvider` before a second decoder call and preserves slot identity, revision, value, and invalidation state. |
| All-Window Extension epoch preparation | `cargo nextest run -p fret-ui -E 'test(prepare_collects_every_managed_window_without_retiring_any_product) | test(missing_ui_product_fails_preparation_without_retiring_runtime_heads) | test(partially_consumed_retirement_request_cannot_prepare_the_window_batch)' --test-threads=1 --no-fail-fast` | Pass: 3 tests. A real Extension Resource origin marks one product as the exact retirement subset while a disjoint product still joins the complete managed-Window batch. Stable scope-key ordering, platform/scope/publication identity, last-successful bounds, root name, and code-free interaction snapshots are captured before mutation. Missing UI products and requests whose first target was already taken retire no runtime head; batch drop and every mismatch request `WindowUiRetirementIncomplete`, preserve the installed graph, and leave shutdown authority usable |
| Diagnostics feature-neutral retained-field audit | `cargo nextest run -j 1 -p fret-ui --no-default-features --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --no-fail-fast`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features --features diagnostics -- -D warnings` | Pass: 1,635/1,635 diagnostics-off tests and 1,644/1,644 diagnostics-on tests. An unused diagnostics store completes the sealed retained-field inventory and exact retirement/reconstruction succeeds in both profiles; actually enabling debug recording remains incomplete. Both strict lint profiles pass. |
| Legacy observation inventory fail-closed audit | `cargo nextest run -p fret-ui -E 'test(legacy_observation_edges_keep_retained_inventory_incomplete)' --test-threads=1 --no-fail-fast` | Pass: 1 test. Empty Model/Global observation indexes are code-free; any retained observation edge makes the inventory incomplete; clearing the edge restores the empty proof |
| Exact Extension Window pre-close retirement | `cargo nextest run -p fret-runtime -E 'test(/(complete_multi_extension_product_requires_reconstruction_before_admission_reopens|one_extension_across_two_windows_requires_one_sealed_exact_batch|partial_exact_window_ui_retirement_batch_fails_closed_before_owner_close|duplicate_exact_window_ui_retirement_target_fails_closed_before_owner_close|foreign_exact_window_ui_retirement_proof_fails_closed_before_owner_close|extension_window_ui_cleanup_failure_cannot_forge_proof_or_replace_first_fault|missing_exact_window_ui_retirement_proof_never_closes_the_departing_owner|disjoint_complete_window_ui_product_does_not_block_replacement|replacement_with_unattributed_window_ui_products_is_restart_only_before_close|uninstall_with_unattributed_window_ui_products_is_restart_only_before_close|incomplete_product_with_known_origin_still_blocks_a_disjoint_departure)/)' --test-threads=1 --no-fail-fast` | Pass: 11 tests. Exact complete products retire only through move-only runtime target, receipt acknowledgement, batch seal, and transaction proof acceptance. Owner state remains `Open` before proof/poll; any incomplete product stays globally conservative. The runtime removes exact heads and publication-local products while preserving UI-managed Window enrollment and platform binding; receipt cleanup failure cannot forge a proof or replace `UiPublicationRetirementFailed` as first fault |
| Runtime Extension Window reconstruction barrier | `cargo nextest run -p fret-runtime -E 'test(/(complete_multi_extension_product_requires_reconstruction_before_admission_reopens|one_retirement_request_issues_only_one_window_ui_participant|one_extension_across_two_windows_requires_one_sealed_exact_batch|duplicate_reconstruction_publication_fails_closed|opening_activation_deadline_starts_only_after_reconstruction_proof|dropped_reconstruction_request_fails_closed_without_reopening_dispatch|forgotten_reconstruction_request_reaches_runtime_owned_deadline|dropped_reconstruction_proof_fails_closed_without_reopening_dispatch|accepted_reconstruction_proof_still_obeys_the_transaction_deadline|foreign_reconstruction_proof_cannot_replace_the_first_fault|runtime_shutdown_releases_a_pending_reconstruction_transaction)/)' --test-threads=1 --no-fail-fast` | Pass: 11 tests. Retirement proof permits owner close and graph apply but leaves `ExtensionClosing`, the close guard, and a code-free pending commit in the runtime ledger. One pristine retirement request issues at most one participant; that participant consumes the exact reconstruction request into a bound batch, and only that bound batch can acknowledge every retired Window. Acknowledgement installs source/barrier/pin authority in `AwaitingFinalization`; only the unsafe UI attestation plus atomic runtime completion releases final pins, begins opening sessions/deadlines, returns `ExtensionCommit`, and reopens admission. Duplicate participant preparation, duplicate replacement publication IDs, reconstruction request/batch drop, forgotten handles plus the bounded deadline, foreign reconstruction proof, first-fault arbitration, and runtime shutdown all fail closed. The UI participant row covers finalization-handoff abandonment; direct unsafe finalization-proof drop/foreign/replay and commit-time reaper-fault matrices remain open. The raw reconstruction seal remains test-only and the finalization seal is unsafe because the runtime cannot validate sibling UI storage. Remaining interaction, renderer presentation, and final-epoch gaps still prohibit production in-process replacement. |
| Runtime Extension Window inactive reconstruction candidates | `cargo nextest run -p fret-runtime -E 'test(/(exact_reconstruction_candidate_reads_the_post_apply_resource_without_reopening_dispatch|multiple_reconstruction_candidates_can_coexist_without_publishing_any_head|foreign_application_rejects_the_linear_reconstruction_target_and_fails_its_origin|pending_handler_cleanup_fault_precedes_generic_reconstruction_failure|prepared_handler_cleanup_fault_precedes_generic_reconstruction_failure|inactive_reconstruction_ui_retention|abandoned_inactive_reconstruction_ui_retention|later_unpublished_ui_retention|unpublished_candidate|unpublished_cleanup_request_drop)/)' --test-threads=1 --no-fail-fast` | Pass: 16 tests. A move-only target yields only exact transaction/revision/Window/source-publication admission; ordinary publication and pre-close ordinary rendering remain blocked under `ExtensionClosing`, while the admitted attempt reads the post-apply Resource graph. Multiple owned candidates coexist with no installed head, source activation, acknowledgement, or proof. Each candidate owns one exact sibling retention and cleanup request; clean release returns an identity-bound proof, while request/receipt/wrapper loss stays counted or fails closed. Pending restart bookkeeping preserves precise Drop-time, carrier, Handler, and Subscription cleanup faults before generic reconstruction failure. The following evidence rows cover paired sibling ownership, atomic visibility, managed source activation, and their remaining no-proof boundary. |
| Reconstruction declaration cleanup lifetime | `cargo nextest run -p fret-runtime -E 'test(/(loose_pending|closed_reconstruction_attempt|clean_pending_handler|later_candidate_cleanup|raw_reconstruction_target_drop|failed_reconstruction_batch|forgotten_checked_out_target|multiple_reconstruction_candidates|rejected_handler_cleanup|rejected_subscription_cleanup)/)' --test-threads=1 --no-fail-fast` | Pass: 13 tests. Draft, render attempt, pending Handler/Subscription declarations, and prepared runtime candidate share one exact cleanup barrier. Closing the draft rejects late declarations before carrier registration and returns their original values. The infallible assertion path releases rejected Handler/Subscription siblings under one owner-reap deferral, runs one final reaper only after all sibling values finish, preserves callback-before-source destructor faults, and does not replace a final owner-reaper first fault. Bound participant/request abandonment and an earlier clean candidate wait for all checked-out targets, preserving a later precise cleanup fault; a poisoned batch cannot accept or seal success. Raw target Drop remains panic-isolated and its restart reason survives gate-borrow contention; a forgotten checked-out holder reaches the bounded transaction deadline rather than reopening dispatch |
| Inactive Window sibling ownership and owner-reap checkpoints | `cargo nextest run -p fret-runtime -p fret-ui -E 'test(/(handler_seal_failure_destroys_sibling_ui_before_runtime_candidate|prepare_failure_destroys_view_sibling_before_pending_handler_and_subscription|registration_rejection_destroys_inactive_view_sibling_before_runtime_code|owner_reap_checkpoint_rejects_candidate_before_head_publication|reconstruction_owns_a_complete_inactive_sibling_until_clean_abort|reconstruction_owner_render_can_read_an_admitted_entity_dependency|inactive_sibling_cleanup_preserves_later_precise_fault_and_finishes_the_batch|reconstruction_error_reaps_sibling_released_entity_before_generic_failure|registration_fault_after_root_carrier_drops_sibling_before_rollback|registration_fault_after_product_insert_drops_sibling_before_rollback|reused_source_cleans_unused_activator_only_after_commit_and_reports_reaper_failure|owner_reap_flush_preserves_a_nested_guard_created_by_user_drop)/)' --test-threads=1 --no-fail-fast` | Pass: 12 tests. Detached UI builds and runtime preparations share one exact cleanup guard. Handler sealing, preparation, registration rejection, and faults after root-carrier or product-index mutation all destroy UI first and leave no double-unregister residue. Explicit checkpoints reject owner-reaper failure before reachability, preserve a nested deferral created by user Drop, and allow `ExtensionClosing` only through the exact reconstruction guard. Reconstruction abort destroys UI fields before retention/runtime cleanup and continues later candidates after a precise fault. Equal-descriptor source reuse retains its unused activator through commit and returns committed restart-required if final cleanup/reaping fails |
| Compound callback teardown | `cargo nextest run -p fret-runtime --test resource_epoch_migration --test resource_observation --test entity_lifecycle --test task_lifecycle --test entity_task_authoring --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-runtime application::panic_tests::compound_execution_accounting_fault_preserves_primary_and_skips_reaper --test-threads=1` | Pass: 84 integration tests plus the focused accounting test. Entity and Resource preserve callback panic across a final reaper fault; Task and Entity-Task no-reap unregister their outer lease, retain incomplete Task records, skip reaping, and keep the precise callback restart reason |
| U9c keyed mutation continuity | `cargo nextest run -j 1 -p fret-ui --no-fail-fast -E 'test(placement_virtual_list_rejects_out_of_range_pins_before_any_row_builder) or test(placement_virtual_list_normalizes_and_renders_pinned_membership) or test(changed_items_revision_remaps_a_prepaint_render_seed_by_stable_key) or test(unchanged_items_revision_rejects_key_drift_before_any_row_builder) or test(unchanged_items_revision_rejects_key_count_change_before_any_row_builder) or test(visible_only_key_cache_rejects_unchanged_revision_key_drift_before_row_code) or test(warmed_ten_thousand_keyed_mutation_preserves_anchor_measurement_and_pins_without_scans)'`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast` | Pass: 7 focused regressions and all 2,672 runtime/UI tests. The product and seed retain the complete exact key array independently of cache mode. Same-revision drift rejects before row code for `AllKeys` and `VisibleOnly`; changed revisions rebuild the key-to-index map, remap only through surviving Window membership, preserve keyed measurements, normalize pins, and use a fresh bounded fallback when no prior member survives. The warmed 10k mutation performs bounded row construction and exact lookup with zero retained-subtree scans or parent-pointer repair. |
| U9c placement-local command handoff | `cargo nextest run -j 1 -p fret-ui --no-fail-fast -E 'test(virtual_list_base_handle_offset_is_telemetry_not_a_typed_command) or test(virtual_list_typed_command_survives_unrelated_base_telemetry_revision) or test(virtual_list_scroll_to_item_reissue_mints_a_fresh_command_identity) or test(initial_virtual_list_placement_does_not_consume_a_prepublication_command) or test(replacement_scroll_handle_registers_a_fresh_command_namespace) or test(initial_window_ui_batch_registers_virtual_list_receivers_after_build) or test(pending_virtual_list_command_targets_only_the_preexisting_placement) or test(pending_virtual_list_scroll_command_survives_ordinary_republication) or test(pending_virtual_list_command_survives_extent_spec_drift_for_the_same_placement) or test(consumed_virtual_list_scroll_command_is_not_replayed_into_a_later_placement) or test(one_list_entity_republishes_independent_windows_after_one_placement_moves) or test(shared_scroll_to_item_command_is_consumed_by_every_virtual_list_placement) or test(prepaint_marks_scroll_to_item_window_updates_with_distinct_invalidation_detail)'`; `cargo nextest run -j 1 -p fret-ui --no-default-features --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features --features diagnostics -- -D warnings` | Pass: 13 focused regressions, all 1,635 diagnostics-off UI tests, all 1,644 diagnostics-on UI tests, all 2,687 combined runtime/UI tests, and both strict feature-profile lints. Every explicit item/offset request mints a fresh non-reused `(handle namespace, sequence)` identity independently of base telemetry. A bound placement remains in unpublished receiver state during detached construction, then records the handle's current command identity as its watermark after all author code for the frame settles and before visibility. Prepublication commands therefore reach neither ordinary first publication nor an atomic initial multi-Window batch. An exact placement carries its watermark and last-consumed identity through ordinary republication even when extent/spec state cannot be adopted. Replacing the handle registers a fresh namespace without aliasing its sequence against retired history. A new or later placement does not replay an older command, while one shared command is consumed once by every placement already registered when it was issued. The initial batch, detached publication, ordinary republication, handle replacement, spec-drift, multi-placement, repeated-identical-command, and prepaint invalidation paths all use the same typed identity instead of shared revision inference. |
| U9c measured extent authority | `cargo nextest run -j 1 -p fret-ui -E 'test(measured_prepaint_seed_requires_the_exact_extent_revision) or test(virtual_list_extent_revision_advances_only_for_geometry_changes) or test(virtual_list_extent_snapshot_shares_until_the_candidate_mutates) or test(virtual_list_state_adopts_a_stable_extent_snapshot_before_rendering)' --no-fail-fast` | Pass: 4 focused tests. `VirtualListMetrics` advances a code-free extent revision only when geometry changes. Indexed measurements are shared by detached candidates and copy-on-write on mutation. The current publication captures the exact extent snapshot; the next normal render adopts it before row construction. A prepaint/current-state revision mismatch rejects the stale requested range, while the replacement retains the newer measured heights and revision. |
| U9c exact View-placement element membership | `cargo nextest run -j 1 -p fret-ui -E 'test(virtual_window_seed_requires_exact_view_placement_element_membership)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-default-features --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --no-fail-fast`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features --features diagnostics -- -D warnings` | Pass: 1 focused regression, all 1,624 default and diagnostics-off UI tests, all 1,633 diagnostics-on UI tests, all 2,672 combined runtime/UI tests, and both strict feature-profile lints. Lowering builds one code-free exact element-membership index per ordinary View placement. Current published VirtualList lookup and cross-publication seed capture require exact `(placement, element)` membership; a malformed sibling-placement binding becomes one indexed miss while the valid sibling remains usable, with no retained topology scan. This is prerequisite evidence for final placement-local rerender, not detached subtree transfer or keep-alive. |
| U9c exact invalidation batch handoff | `cargo nextest run -j 1 -p fret-runtime --no-fail-fast -E 'test(ui_republication_batch_requires_exact_unique_current_membership) or test(lifecycle_frame_rejection_restores_exact_invalidation_for_retry)'`; `cargo nextest run -j 1 -p fret -E 'test(real_press_creates_reorders_and_releases_dynamic_child_entities) or test(rejected_frame_keeps_the_same_invalidation_retryable) or test(real_press_mutates_only_the_exact_window_scoped_resource)' --no-fail-fast` | Pass: 5 focused tests. The lifecycle groups one current publication's invalidations without losing exact placement IDs, filters detached coordinates before the port call, preserves the same batch across reversible retry, and the runtime rejects duplicate, stale-publication, or stale-placement coordinates before UI authoring. The public TestApp path confirms dynamic child creation/removal and scoped Resource republication remain valid; the current adapter intentionally still consumes the exact batch through a Window-level rebuild. |
| U9c runtime placement carry-forward substrate | `cargo nextest run -j 1 -p fret-runtime -E 'test(placement_carry_forward)' --no-fail-fast`; `cargo clippy -j 1 -p fret-runtime --all-targets -- -D warnings`; `python3 tools/check_layering.py` | Pass: 2 focused placement carry-forward regressions, all 1,056 `fret-runtime` tests, strict runtime clippy, and the package-layering gate. The sealed plan validates invalidated/preserved/retired membership and freshness before prepare; a preserved sibling keeps its attempt, dependency, physical HandlerId, and source identity while the candidate receives publication-local handler membership. Candidate abort leaves the old head and source reachable; one committed swap makes the rebound membership reachable, retires old-only bindings, and preserves source/attempt identity. This is runtime substrate only: the UI adapter still performs a Window-level rebuild, and resource-bearing/final placement-local authoring remains open. |
| U9c counted placement authoring-route custody | `cargo nextest run -j 1 -p fret-runtime -p fret-ui -E 'test(placement_authoring_route_is_counted_and_requires_exact_attempt) or test(placement_authoring_route_registration_panic_forgets_unowned_author_value) or test(placement_authoring_routes_swap_only_after_head_commit) or test(initial_window_ui_batch_reports_precommit_cleanup_failure_without_unwinding) or test(initial_window_ui_batch_postcommit_recovery_keeps_every_sibling_product) or test(reconstruction_owns_a_complete_inactive_sibling_until_clean_abort) or test(admitted_reconstruction_batch_publishes_all_heads_and_ui_products_together) or test(a_current_placement_does_not_keep_an_entity_alive) or test(parent_two_child_tearout_preserves_identity_scope_and_last_owner_release)'`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-default-features --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --no-fail-fast`; `cargo clippy -j 1 -p fret-runtime -p fret-ui --all-targets -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features --features diagnostics -- -D warnings`; `python3 tools/test_vnext_authoring.py`; `python3 tools/test_vnext_facade_authoring.py`; `python3 tools/check_layering.py` | Pass: 2 focused runtime route tests, 7 focused UI custody/reconstruction/retirement tests, all 2,694 runtime/UI tests, all 1,636 diagnostics-off UI tests, all 1,645 diagnostics-on UI tests, both strict lint profiles, the 4/4 authoring harness, the facade-only downstream contract, and the package-layering gate. Runtime registration binds one counted typed route to the exact Window, candidate publication, placement, Entity, and Entity lifetime-domain origin. Invocation requires a fresh admitted render attempt, revalidates the live placement owner and Entity, and enters a separate active-execution lease; retaining the route does not retain the Entity. UI lowering keeps routes outside code-free products. Initial batches reserve destination capacity before the head commit, ordinary replacement swaps complete current/candidate route sets before returning, and reconstruction candidates own inactive routes until atomic publication or clean abort. Healthy retirement requires exact route/product coverage; recovery teardown validates every remaining route while tolerating only a route already released by an earlier fail-closed step. This closes route custody, not final selective placement authoring or resource-bearing detached reuse. |
| U9c placement-local authoring patch prerequisite | `cargo nextest run -j 1 -p fret-ui -E 'test(placement_patch_) or test(one_list_entity_has_independent_code_free_products_in_two_placements)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-default-features --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --no-fail-fast`; `cargo clippy -j 1 -p fret-runtime -p fret-ui --all-targets -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features --features diagnostics -- -D warnings`; `python3 tools/test_vnext_authoring.py`; `python3 tools/test_vnext_facade_authoring.py`; `python3 tools/check_layering.py`; `python3 tools/check_workstream_state.py` | Pass: 8 focused placement-patch/catalog/VirtualList regressions, all 2,701 runtime/UI tests (1,058 runtime, 1,643 UI), all 1,643 diagnostics-off UI tests, all 1,652 diagnostics-on UI tests, both strict lint profiles, the 4/4 authoring harness, the facade-only downstream contract, the 104-package layering gate, and all 5 registered workstream states. Each current placement product retains one exact code-free seed containing its authored element, Entity/placement binding, and outer interaction placement/lineage. Only the current publication can mint the sealed snapshot that joins the complete seed catalog, canonical-key identities, and exact VirtualList render seeds. Runtime admission rejects a stale target draft before author code by validating the current source head, target expected head, exact attempt, placement, Entity, and Window membership together. The private move-only patch holds the current route and target draft, owns fresh detached state, freezes the exact source descendant closure, and reports deterministic rebuilt, new, and retired placement membership. Seed/catalog tampering, coordinate rejection, author error, panic, Drop, and retry preserve the current route and head; panic also releases active execution without changing the route census. VirtualList patching preserves the exact offset, viewport, items and extent revisions, key cache, last-consumed command watermark, and requested render range without fabricating a post-layout visible range. This is detached authoring evidence only: no complete UI candidate is composed, no runtime placement plan is consumed, no route is reanchored, and no prepare/publish operation is exposed. |
| U9c complete root-placement candidate composition | `cargo nextest run -j 1 -p fret-ui -E 'test(placement_patch_) or test(complete_placement_patch_) or test(complete_root_placement_patch_) or test(nested_placement_patch_) or test(one_list_entity_has_independent_code_free_products_in_two_placements)' --no-fail-fast`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast --status-level fail --final-status-level fail`; `cargo nextest run -j 1 -p fret-ui --no-default-features --no-fail-fast --status-level fail --final-status-level fail`; `cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --no-fail-fast --status-level fail --final-status-level fail`; `cargo clippy -j 1 -p fret-runtime -p fret-ui --all-targets -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features --features diagnostics -- -D warnings`; `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols`; `python3 tools/test_vnext_authoring.py`; `python3 tools/test_vnext_facade_authoring.py`; `python3 tools/check_layering.py`; `python3 tools/check_workstream_state.py`; `python3 tools/check_adr_supersession.py`; `python3 tools/check_vnext_topology.py` | Pass: 11 focused placement-patch/composition/VirtualList regressions, all 2,704 runtime/UI tests (1,058 runtime, 1,646 UI), all 1,646 diagnostics-off UI tests, all 1,655 diagnostics-on UI tests, both strict lint profiles, 19 skill contracts, the 4/4 authoring harness, the facade-only downstream contract, the 104-package layering gate, all 5 registered workstream states, the ADR graph, and the 105-package topology gate. Only a Window-root patch whose source closure covers every current placement can mount one complete detached product. The product receives the patch's replacement bounds; its reused root route remains source-anchored outside the candidate, while nested routes belong to the target. Cleanup authority is derived inside the composer from the exact target publication frame, so a foreign frame or nested patch rejects before mounting and leaves both frames usable. Success and rejection keep the current head and source route unchanged. Runtime placement-plan consumption, preserved-sibling composition, route reanchoring, handler sealing, retention registration, prepare/publish, and source activation remain open. |
| U9c complete root-placement selective publication | `cargo nextest run -j 1 -p fret-runtime -p fret-ui -E 'test(placement_patch_) or test(complete_placement_patch_) or test(complete_root_placement_patch_) or test(nested_placement_patch_) or test(committed_swap_reanchors_) or test(rejected_committed_route_reanchor_) or test(lifecycle_complete_root_placement_) or test(one_list_entity_has_independent_code_free_products_in_two_placements)' --no-fail-fast --status-level fail --final-status-level fail`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui --no-fail-fast --status-level fail --final-status-level fail`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui -p fret --no-fail-fast --status-level fail --final-status-level fail`; `cargo nextest run -j 1 -p fret-ui --no-default-features --no-fail-fast --status-level fail --final-status-level fail`; `cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --no-fail-fast --status-level fail --final-status-level fail`; `cargo clippy -j 1 -p fret-runtime -p fret-ui -p fret --all-targets -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features --features diagnostics -- -D warnings`; `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols`; `python3 tools/test_vnext_authoring.py`; `python3 tools/test_vnext_facade_authoring.py`; `python3 tools/check_layering.py`; `python3 tools/check_workstream_state.py`; `python3 tools/check_adr_supersession.py`; `python3 tools/check_vnext_topology.py`; `python3 tools/check_u9_retained_state_debt.py`; `python3 tools/gate_default_teaching_surfaces.py`; `python3 tools/test_legacy_surface_policy.py`; `python3 tools/check_surface_policy.py --compare-ref 7c9c5362d2e275badd59a57f64657204a60c0638` | Pass: 14 focused patch/composition/reanchor/lifecycle regressions, all 2,707 runtime/UI tests, all 2,831 runtime/UI/facade tests, all 1,647 diagnostics-off UI tests, all 1,656 diagnostics-on UI tests, both strict lint profiles, 19 skill contracts, the 4/4 authoring harness, the facade-only downstream contract, the 104-package layering gate, all 5 registered workstream states, the ADR graph, the 105-package topology gate, the 9/9 retained-state debt budget, the default teaching-surface gate, all 22 legacy-delta tests, and legacy-surface monotonicity. A complete Window-root invalidation no longer reruns the outer typed-root route: the current placement route authors the exact detached closure, the runtime validates and consumes the exact placement plan, Handler and Subscription membership is prepared and sealed, external retention is registered, and one head becomes current. Only that committed exact target can reanchor the reused root route; fresh nested routes replace source-only routes before exact source retirement, VirtualRow handoff, and post-retirement source activation. Reanchor rejection preserves the route value and requests recovery, while precommit rejection leaves the old head authoritative. The lifecycle proof suspends the outer root route for two consecutive press-driven frames, so the second publication demonstrates that the first route transfer remained usable. The later nested slice closes preserved-sibling composition. Resource-bearing rows remain active-only, and physical retained-callback deletion belongs to U9b. |
| U9c nested preserved-sibling selective publication | `cargo nextest run -j 1 -p fret-runtime -p fret-ui -E 'test(placement_patch_) or test(complete_placement_patch_) or test(complete_root_placement_patch_) or test(nested_placement_patch_) or test(placement_carry_forward_) or test(committed_swap_reanchors_) or test(rejected_committed_route_reanchor_) or test(lifecycle_complete_root_placement_) or test(lifecycle_nested_placement_) or test(lifecycle_nested_overlay_) or test(one_list_entity_has_independent_code_free_products_in_two_placements)'`; `cargo nextest run -j 1 -p fret-runtime -p fret-ui -p fret --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-default-features --no-fail-fast`; `cargo nextest run -j 1 -p fret-ui --no-default-features --features diagnostics --no-fail-fast`; `cargo clippy -j 1 -p fret-runtime -p fret-ui --all-targets -- -D warnings`; `cargo clippy -j 1 -p fret-ui --all-targets --no-default-features --features diagnostics -- -D warnings`; `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols`; `python3 tools/test_vnext_authoring.py`; `python3 tools/test_vnext_facade_authoring.py`; `python3 tools/check_layering.py`; `python3 tools/check_workstream_state.py`; `python3 tools/check_adr_supersession.py`; `python3 tools/check_vnext_topology.py`; `python3 tools/check_u9_retained_state_debt.py`; `python3 tools/gate_default_teaching_surfaces.py`; `python3 tools/test_legacy_surface_policy.py`; `python3 tools/check_surface_policy.py --compare-ref 7c9c5362d2e275badd59a57f64657204a60c0638` | Pass: 19 focused selective-publication regressions, all 2,835 runtime/UI/facade tests, all 1,651 diagnostics-off UI tests, all 1,660 diagnostics-on UI tests, both strict lint profiles, 19 skill contracts, the 4/4 authoring harness, the facade-only downstream contract, the 104-package layering gate, all 5 registered workstream states, the ADR graph, the 105-package topology gate, the 9/9 retained-state debt budget, the default teaching-surface gate, all 22 legacy-delta tests, and legacy-surface monotonicity. The smallest eligible nested closure produces one sealed base-layer shell with one exact physical hole. Only the source placement renders; preserved Handler and Subscription identities, interaction/key state, and VirtualList product state enter the target publication without author rerender. Reversible rejection preserves the old head and exact retry. Overlay, multi-hole, unsupported-kind, or tree/frame-drift shapes fall back before placement code. This is the selective-publication completion boundary; resource-bearing rows remain active-only and physical retained-path deletion belongs to U9b. |
| U9c completion audit | `CARGO_INCREMENTAL=0 cargo nextest run -j 1 -p fret-runtime -p fret-ui -E 'test(placement_virtual_list_rejects_duplicate_keys_before_any_row_builder) or test(placement_virtual_list_rejects_invalid_extents_before_any_row_builder) or test(placement_virtual_list_row_panic_preserves_the_previous_publication) or test(one_list_entity_has_independent_code_free_products_in_two_placements) or test(removing_one_list_placement_clears_only_its_virtual_window_product) or test(resource_bearing_virtual_rows_do_not_enter_service_free_detached_custody) or test(warmed_ten_thousand_item_prepaint_uses_bounded_product_membership_without_scans) or test(warmed_ten_thousand_keyed_mutation_preserves_anchor_measurement_and_pins_without_scans) or test(view_cache_hit_replays_recorded_membership_without_retained_topology_scans) or test(missing_view_cache_membership_forces_a_rebuild_without_fallback_scan) or test(cached_layout_query_region_replays_typed_membership_without_rebuilding) or test(idle_window_subscription_drain_visits_zero_source_records) or test(concurrent_empty_to_ready_transition_enqueues_one_window_source) or test(ready_window_sources_drain_in_current_placement_then_key_order)' --status-level fail --final-status-level pass` | Pass: 14/14 focused regressions. Together with the current checkpoint rows above, the completion audit maps every U9c scenario to exact production ownership and observed behavior. The warmed vNext path additionally asserts zero retained reconciliation calls, no registration of `RetainedVirtualListHostCallbacks`, and no retained mini-reconcile host state. |
| Runtime, UI, and facade all tests | `cargo nextest run -j 1 -p fret-runtime -p fret-ui -p fret --no-fail-fast` | Pass: 2,835 tests |
| Frozen legacy launch blocker | `cargo nextest run -p fret-launch --test-threads=1 --no-fail-fast`; `cargo check -p fret-launch --target wasm32-unknown-unknown` | Pass: 115 native tests plus the wasm32 build at the current checkpoint. The desktop behavior test proves escaped Application/driver state and every later runtime remain process-blocked once the old runner is constructed. The wasm build proves the web constructor compiles with the same pre-reachability registration call; it is compiler-wiring evidence, not a browser lifetime test. |
| Runtime, UI, and facade lint | `cargo clippy -p fret-runtime -p fret-ui -p fret --all-targets -- -D warnings` | Pass |
| Facade without defaults | `cargo check -p fret --no-default-features` | Pass |
| Node policy cleanup | `cargo nextest run -p fret-node --lib -E 'test(/surface_policy/)'` | Pass: 24 tests |
| Known U9b retained-state debt | `python3 tools/check_u9_retained_state_debt.py` | Pass: `LegacyTypedValue` remains at or below its current occurrence budget in `runtime.rs` and is absent from other `fret-ui` source files; this proves neither ownership nor safety |
| Legacy delta tests | `python3 tools/test_legacy_surface_policy.py` | Pass: 22 tests |
| Legacy surface monotonicity | `python3 tools/check_surface_policy.py --compare-ref 7c9c5362d2e275badd59a57f64657204a60c0638` | Pass |
| Package layering | `python3 tools/check_layering.py` | Pass: all declared edges for 104 package roles |
| Module-size drift | `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Observed: the lifecycle state-machine/test module is 12,121 lines, the test-heavy `extension/transaction.rs` is 10,990 lines, and the private `epoch_participant.rs` is 6,389 lines. The exact child-session and current-scope factory substrate remains private and test-heavy. Test-module extraction remains maintainability debt rather than a safety prerequisite for this author-contract boundary. |
| vNext topology | `python3 tools/check_vnext_topology.py` | Pass: 105 classified packages and 22 explicit app-only CI profiles |
| Workstream metadata | `python3 tools/check_workstream_state.py` | Pass |
| ADR ownership graph | `python3 tools/check_adr_supersession.py` | Pass |
| vNext authoring fixtures | `python3 tools/test_vnext_authoring.py` | Pass: package identity; one downstream publication containing a primitive, direct advanced `IntoElement`, and `.child`/fixed `.children` `RenderOnce` values; exactly-once lowering; 9 positive capability/composition cases; and 68 representative rustc compile-fail contracts. Positive cases include fixed arrays/tuples, canonical dynamic keys, explicit optional/either composition, typed outcomes, event-time Entity allocation, and owned Task/Subscription entry. Negative cases reject Vec/mapped unkeyed children, arbitrary Hash-only keys, downstream implementations of the sealed key/static-child traits, blanket Option roots, broad stateless authority, direct Task/Subscription creation, raw lifecycle startup Application/authority access, raw Application recovery through the sibling integration context, Application deref, thread transfer, and invocation-borrow escape. Existing publication, attribution, retirement-proof, and explicit unsafe code-free exclusions remain covered. |
| Facade-only downstream fixture | `python3 tools/test_vnext_facade_authoring.py` | Pass for the existing U8 base and focused U8a support names through a sole direct `fret` dependency with defaults disabled, including stateless/stateful authoring, Resource, owned work, typed activation, `ElementKey`, fixed/keyed children, `optional_child`, `EitherElement`, a managed Extension definition with exact-provider App Resource, root Handler/Task/Subscription recipes, focused required/optional dependencies using `VersionRequirement`, typed `each_workspace_resource`/`each_window_resource`, `each_workspace_task`/`each_window_task`, and `each_workspace_subscription`/`each_window_subscription` recipes, typed ExtensionPoint declaration/App contribution, placement observation from `ViewCx`, operation-specific typed install/replace/uninstall/poll helpers accepting only `&mut fret::extension::Controller<'_>`, and the public application specification with Runtime-owned App Resources plus two heterogeneous or eight homogeneous initial Windows and Runtime-owned exact Window Resources mutated through admitted `UpdateCx`. Rustc rejects `DeclaredSlot` clone/reuse plus root/scoped Task and Subscription slot mismatch; controller construction or cloning, acquisition from `StartupCx`/`ViewCx`/`UpdateCx`, operation cloning or scheduler deadline access, root-level controller/outcome imports; empty, dynamic-`Vec`, nine-Window, directly constructed startup-context, and prebuilt-Entity root specifications; and ordinary-facade access to `Element`, raw decoded ExtensionPoint ownership, raw source/codec internals, `ElementContext`, `WeakEntity`, `WindowUiRuntime`, raw Extension dependency descriptors, manifest, registrar, commit, transaction, raw activation machinery, raw Handler types, Task ticket/permit, dispatcher/spawner authority, raw scope-factory context/identity/selector/scope IDs, nested Task creation from `ExtensionSessionCx`, lifecycle internals, and restart reasons. It still does not prove native/web startup or richer scoped context; the typed mutation surface and runtime journey are covered in the Resource rows above. |
| Historical supervised-restart proxy | `tools/vnext/live_code_latency_baseline.toml` plus archived `u2-live-code-campaign-2026-07-13.tar.gz` | Valid historical pre-vNext campaign: 120 accepted samples, 0 censored across four corpora; U11a owns the replacement supervisor/harness, U24a records the early packaged-public restart regression baseline, and U11b owns the final paired R33 disposition campaign |
| Headless threshold failure semantics | `python3 tools/perf/test_headless_stress_thresholds.py` | Pass: missing metrics and invalid threshold types fail closed for quad-material and SVG-atlas gates |
| Skills release version semantics | `python3 tools/test_skills_release_version.py` | Pass: first release, no-op, increase, decrease, malformed version, and safe GitHub output behavior |
| RenderDoc response propagation | `cargo nextest run -p fret-renderdoc && cargo clippy -p fret-renderdoc --all-targets -- -D warnings` | Pass: explicit script failure is fatal without summary output, the fresh error envelope wins over runner failure, and output directories are exclusive per invocation |
| Changed workflow syntax | `actionlint .github/workflows/skills-auto-release.yml .github/workflows/consistency-checks.yml .github/workflows/vnext-research-evidence.yml` | Pass |
| Skill anchors and symbols | `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass: 19 skills |
| Default teaching surfaces | `python3 tools/gate_default_teaching_surfaces.py` | Pass: no removed scaffold or frozen authoring API is taught |
| Whitespace | `git diff --check` | Pass |

The retained virtual-list slice moves `RetainedVirtualListHostState` from generic `Any` storage to
the sealed two-frame kernel store. The tests cover cross-frame cache replay, retained window updates
without rerendering the owning cache root, detached-row reuse, expiry, layout, paint, semantics,
scrolling, and prepaint behavior.

`ElementContext::provide` no longer writes `ProvidedState<T>` into either generic Window state map.
Provider values are lexical `FrameLocal` carriers: normal and callback-panic exits destroy them
before census unregister, while a destructor panic is isolated and leaves a restart-visible
blocker rather than producing false zero. The runtime completion hook is a `#[doc(hidden)]`
sibling-crate bridge and never a `fret` facade API. One `FrameCodeCarrier<T>` owns the value and
lease, so completion cannot substitute another payload or `Application`. It does not strongly own
the full runtime, avoiding retained cycles and shutdown from an arbitrary carrier drop. Live-runtime
value destruction, carrier unregister, and owner reaping are separately isolated; a
value-destructor panic keeps the carrier registered, while accounting faults request supervised
restart instead of reporting successful cleanup. Runtime-terminated completion uses only the
original ledger and never claims cleanup after a destructor panic. The original callback panic
remains primary when provider cleanup also fails.

Live-runtime direct carrier cleanup now uses the same no-reap execution unregister and typed
teardown outcome. Handler/Resource batches and shutdown defer owner closure; a single pending Window
handler/source cleanup may reap only after complete carrier release. A `CodeLease` dropped during
Rust unwind unregisters but does not start the owner reaper, and a reaper panic retains its
already-attributed owner instead of poisoning the unrelated carrier that triggered the sweep.
Pending Handler and source declarations now carry the weak runtime identity, ledger registration,
and user value as one transferable carrier. Registry and activation boundaries separate them only at
the immediate consuming operation; abandoned declarations destroy the value before unregistering,
including against the original terminal ledger after runtime teardown. Compound Entity, Resource,
Task, and Entity-Task callback paths now keep owner reaping deferred through callback cleanup,
no-reap unregister the outer execution lease, and arbitrate callback, cleanup, accounting, and final
reaper failures at one boundary. Incomplete Task cleanup skips that final reaper and leaves the Task
carrier fenced for runtime recovery.

Every externally retained `WindowUiPublication` now registers one root-owned
`ExternalRegistration` before the product enters the sibling UI store or becomes the Window head.
Its owned diagnostic label contains the exact Window scope and publication ID; ordinary static
carrier labels remain borrowed. Replacement, close, and shutdown unregister only after every UI
field has been destroyed. A typed-state destructor panic, duplicate-unregister/accounting fault, or
non-empty `WindowUiRuntime` abandonment poisons the runtime root, retains a ledger blocker or poison,
requests sticky runtime recovery, and continues independent cleanup. The carrier is deliberately
not attributed to Window or placement owners because their preflight teardown would self-block, and
legacy typed state has no honest placement provenance.

`ComponentCx::listener` now produces a publication-owned stateless handler rather than a retained
callback. Runtime membership is exhaustively `WindowRoot | Placement`; both variants share exact
candidate-local site joining, inactive preparation, current-head reachability, stale-binding
rejection, census accounting, and panic-isolated retirement. Window-root membership is independent
of code origin: root-only `RenderOnce` uses explicit runtime-root authorship, while a View-nested
component revalidates and retains the exact enclosing Entity origin. Typed activation invocation is
proven for root and View-nested `RenderOnce` components. Current publication layout and paint—including
recursive measurement, ManagedSurface/debug-virtual-list state, and post-layout runtime-snapshot
refinement—pointer/keyboard/timer dispatch, accessibility ingress, semantics, command snapshots,
and platform text-input query/edit use one borrowed exact-product phase. Holding the legacy
`ElementRuntime` lease cannot redirect those paths. Same-ID replacement cannot reach retired
paint/action/text state, and bound-model rejection clears only publication-local timers. Published
frame preparation
isolates every stale typed-state destructor, preserves its first panic payload, and fences execution
instead of reporting a healthy frame. Pointer, keyboard, and accessibility typed activation resolve
only the current handler; old semantics requests are rejected after head replacement. Stateless
Window-root handlers receive only the admitting phase's stack-borrowed action-state port. A layout,
paint, dispatch, platform text-input, or stale-state destructor panic records the first exact
Window/publication/phase fault, closes ordinary admission, resumes the original payload, and leaves
authority-driven shutdown available. Paint appends to the caller-owned Scene; actual renderer
submission/presentation remains target-host work in U12/U13/U19. The remaining legacy callback
generation is quarantined U9b deletion debt.

Tooling evidence now follows the same boundary. The authoring and facade harnesses delegate
language semantics to rustc through compact positive and compile-fail crates; they do not parse Rust
source, infer receiver types, or reconstruct call graphs. Frozen source snapshots, source-string
pseudo-proofs, a hand-written brace parser, and the automated GPUI ceremony parser are deleted. The
facade fixture owns the real downstream Fret journeys, while GPUI/cold-author comparison plus a packaged native
startup/restart executable remain open U24a human and external-consumer evaluation. U24b later
freezes the exact release-root closure and proves the final post-deletion package graph before
release authority exists. Obsolete examples/IMUI source snapshots and unowned
one-shot gates are also deleted rather than preserved as historical release policy.

## Open contract gaps

- U8's base lowering unit is complete. The sole View/RenderOnce/IntoElement path,
  primitive/direct-advanced/stateless coexistence, scoped component Resource observation,
  publication products, event-time Entity allocation, typed Pressable outcomes, fixed-versus-keyed
  child identity, explicit optional/either composition, and compiler-backed vNext
  capability/raw-integration boundaries, exact Resource provider authority, and dual-axis
  Entity Task/TaskLocal/Subscription execution-origin fencing have reproducible evidence. The first
  managed Extension definition/root-session slice also has reproducible evidence: ordinary facade
  code can build an exact App Resource plus required root Handler, Task, and Subscription through
  move-only typed receipts, and runtime commit owns activation, retention, deadline, and cleanup.
  U8a is complete: the heterogeneous application specification, bounded lifecycle controller, and
  first TestApp editor mechanism now consume the same hidden lifecycle.
  The exact child-session kernel is connected to code-free per-scope descriptors, a counted
  persistent factory registry, and deterministic activation for every current and future matching
  Open scope. Focused `each_workspace_resource`/`each_window_resource` authoring now proves exact
  provider-child Resource installation, publication-time announcement/invalidation, mutation
  execution-origin fencing, replacement/uninstall, and scope close through the facade. Focused
  `each_workspace_task`/`each_window_task` authoring now proves all-before-submit cohort staging,
  exact child retention, clean unpublished rollback, natural completion, one-scope cancellation,
  replacement/uninstall, and FinalExit acknowledgement. Focused
  `each_workspace_subscription`/`each_window_subscription` authoring proves all-before-activation
  source registration, exact child retention and diagnostics, clean unpublished rollback,
  one-scope cancellation, replacement/uninstall, and FinalExit unregister acknowledgement.
  Focused required/optional dependency authoring now proves canonical graph identity plus atomic
  missing/version validation through the ordinary facade. Per-scope Resource migration and any
  further scoped context are conditional product-driven follow-ons. The focused controller and its
  install/replace/uninstall outcomes are consumed by the public TestApp through the same bounded
  lifecycle borrow. The
  hidden fake-port Application lifecycle now owns fresh Extension install, atomic multi-Window
  UI/source startup with homogeneous and sealed recursive heterogeneous root families, exact Window
  close, and terminal final exit. The public application/root specification and TestApp consume it;
  native/web adapters remain assigned to U15b/U15c.
  First-publication UI management remains provisional until one head commits; the final eligible
  clean abort rolls it back, while established Windows survive headless reconstruction gaps.
  U8a follows the U9a mandatory safety floor, not conditional all-Window reconstruction. Its
  completion satisfies U14a's dependency; U15a still owns final facade/defaults/diagnostics and
  public-corpus freeze. Exact removal of the frozen 0.1 root aliases belongs to U15a. Required-missing Resource
  recovery belongs solely to U9a under R9. Final consumer migration, U24a's packaged ceremony
  judgment, U24b's final native/web AE14 judgment, and old-facade deletion belong to later units.
- U9a's mandatory safety floor is complete. Current publication layout and paint, recursive measurement,
  ManagedSurface/virtual-list state, pointer/keyboard/timer and accessibility dispatch, semantics,
  command snapshots, and platform text-input query/edit use exact borrowed phase authority.
  Stateless action-state mutation, hook state, and bound-model timer cleanup use the same
  current-head boundary. Stale typed-state destructor panic now fails closed
  at the current-head boundary, and external Window publications now block old-epoch zero until complete
  teardown. Replacement requires one exact single-use old-product proof, retires old runtime products,
  and only then exposes new source activation. Paint appends to a caller-owned Scene; host
  submission/presentation remains U12/U13/U19 work rather than an open UI-head authority. The maps
  and legacy `UiTree` action hooks remain U9b deletion debt.
  Every remaining generic state, callback, and frozen Window must block
  old-epoch zero. General value-carrier teardown now has the frame path's no-reap unregister and
  first-fault arbitration, and pending Handler/source declarations now transfer one value-plus-lease
  carrier. Entity, Resource, Task, and Entity-Task compound callback leases now use the same boundary;
  one strong Application/UI lifetime anchor now keeps accounting alive through product retirement.
  A validated complete/incomplete per-publication index and exact Extension-generation carriers now
  distinguish disjoint products from exact blockers. Runtime preparation derives the exact Entity,
  resolved Resource-provider, Handler, and Subscription origins for one publication-bound inventory;
  the UI product completes only after an exhaustive detached-field audit. Sealed production products
  can therefore prove disjointness, while legacy typed/model/global state, static SVG pointers,
  diagnostics callsites and test behavior remain recovery-only. An exact retained-UI intersection
  now returns runtime `RestartRequired` before `Closing`; the ordinary-V1 reachability gate is closed by the
  disposition matrix above. The conditional all-Window participant now validates all managed runtime/UI coordinates before mutation,
  destructively retires the exact subset in stable order, continues cleanup after the first fault,
  and retains only code-free reconstruction data across owner close and graph apply. It accepts only
  the originating reconstruction request. The consuming kernel-ready transition now provides the
  production acknowledgement authority only after complete UI and runtime liveness revalidation. The
  runtime now derives a private admission from each exact reconstruction target, revalidates the
  live transaction/revision/Window/source publication plus draft/render attempt, and admits only
  that attempt to the post-apply Resource graph while ordinary dispatch stays closed. Successful
  preparation yields one owned detached UI/runtime pair with no `Application` borrow; candidates for
  multiple Windows coexist without installing heads or activating sources. Their exact cleanup guard
  owns UI-first rollback through Handler sealing, runtime preparation, and mutation-after retention
  registration. Owner-reap checkpoints after both stages prevent reachability on cleanup failure,
  preserve nested deferrals created by user Drop, and bind `ExtensionClosing` admission to the exact
  reconstruction target. Abort destroys every UI field before the request/receipt removes root and
  Extension carriers plus the product index, then clean-aborts runtime products. Cleanup continues
  through later candidates. Pre-cleanup handle loss or accounting faults remain fail-closed;
  post-cleanup proof loss cannot recreate the blocker and falls back to generic reconstruction
  failure. Runtime-owned first-fault staging survives gate-borrow contention, while shared target
  coordination preserves a later precise UI, carrier, or reaper fault over the generic batch fallback.
  Required-missing current-placement retry now schedules once after an eligible
  direct or committed Extension provider without publishing the failed candidate; unrelated,
  rejected, rebound, detached, and retired cases schedule nothing. The Resource migration substrate
  now proves exact erased take/unchanged-restore, no revision or change publication on capture abort,
  move-only capturing/sealed batches, transaction mismatch rejection, single token consumption, and
  terminal rejection of unconsumed tokens. Staged incoming Resource values and migration codecs are
  counted under the opening owner before pending quiescence, returned intact only after no-reap
  unregister on pre-close rejection, and transferred with the same carriers at commit. The graph
  retains only code-free codec route metadata; owner preflight, scope teardown, uninstall, and
  shutdown remove the executable registry entries through one serialized drop batch. Operational
  `Migrate` now runs departing encode while the old owner is Open, restores exact source and codec
  slots, seals one transaction-bound batch, waits for old-owner zero, decodes into the opening
  counted carrier, and atomically publishes the Resource with the graph. Reversible failures retain
  the installed generation; destructive failure returns no opening state, records code-free decoder
  evidence, and preserves sticky first-fault arbitration. Pending replace/uninstall state, opening
  carriers, close authority, and an independently finite host-visible deadline now live in the
  runtime ledger behind an opaque no-Drop identity. Unbounded owner quiescence cannot disable that
  deadline, and native/web event loops consume it directly. Drop, `mem::forget`, never-poll,
  late-poll teardown unwind, sticky-restart, and runtime-shutdown paths converge on runtime-owned
  cleanup without leaving a Busy slot, while exact owner quiescence remains the first fault. Every
  committed Extension generation now owns a runtime root session. Required executable activation is
  admission-closed behind a ledger-owned finite deadline, exact Task/Subscription generations are
  retained independently of public observation handles and drained by runtime shutdown, and the
  production Extension Subscription path carries only code-free inbox state across turns while its
  callback route remains counted and exactly attributed. The production retained-field/provenance
  inventory now selectively completes the sealed code-free class without weakening known blockers.
  Stable reconstruction placement rebasing now requires one exact source/candidate occurrence and
  Entity match, allocates a fresh placement, and fails focus closed across Entity changes without
  publishing the inactive candidate. The first ordinary-Scroll interaction subset is now
  publication-owned: detached mounting creates the private `Scroll(None)` state slot and classifies
  owner/accessory bindings; the code-free snapshot retains exact provenance, exact axis, and one
  finite non-negative offset. The move-only patch exclusively borrows the complete detached product,
  restores only a matching fresh internal slot, preserves the candidate baseline on rejection,
  permits later geometry to clamp, rebases a unique same-Entity placement, and never writes an
  external/shared handle or VirtualList raw offset. The consuming precommit transition now requires
  every exact target to have both its code-free descriptor and paired inactive candidate; partial
  preparation aborts the whole batch. Exact batch admission reserves every source permit before any activator,
  and one exclusive runtime-store reservation publishes the complete UI-product/head set without a
  mixed Window generation. The published typestate now revalidates each exact committed source,
  consumes a sealed source-bound registration token, registers its managed Subscription, and uses
  the original activator plus reserved permit in stable order while ordinary dispatch remains
  closed. Middle failure makes started sources cancellation-reachable, removes the unstarted tail,
  releases unused permits before one final reaper, preserves precise cleanup faults, returns the
  failing committed publication, and never rolls heads back. After the final reaper, the runtime
  revalidates every committed member and exact active source; a normal gate transition or identity
  mismatch cancels all started sources instead of producing Activated. Complete activation reaches
  a distinct no-proof typestate with its exact-source witness armed; source-free batches need neither
  execution ports nor platform-source lookup. The kernel-ready/no-proof transition validates exact
  runtime/source/barrier and UI-product sets, releases all render-attempt pins under one consuming
  final owner-reap checkpoint, then repeats validation after user Drop. Reaper panic, a nested
  deferral retained by user Drop, UI drift, or source-owner closure fails closed without consuming a
  target. Success retains the sources, barriers, targets, and pending request and exposes no detached
  proof or acknowledgement value. Its consuming production acknowledgement transfers exact
  all-Window identity, affected/preserved finalization pins, source witnesses, and barriers into the
  ledger. The private UI typestate retains its product-store borrow while one runtime call releases
  pins, reaps once, re-enumerates and revalidates the full set, then commits and reopens dispatch.
  This all-Window path is conditional U10b substrate. Ordered focus fallback,
  caret/selection/IME transfer, external/shared Scroll mounted-state isolation, VirtualList anchor
  transfer, renderer/surface presentation, and final epoch coordination no longer block U9a or U8a;
  they remain owned by U14b, U9c, target hosts, and U10b. The dedicated mandatory-floor exit audit,
  recursive retained-product inventory, and final evidence gates pass; the ordinary-V1 disposition
  and recovery-before-`Closing` reachability test are closed. Pending Handler/Subscription values
  move atomically with their original carrier leases and now share the exact sealed draft cleanup
  barrier; this is runtime-enforced ownership rather than a Rust borrow, so forgotten holders still
  rely on the bounded deadline. U8a's accepted third-party path is complete. Per-scope Resource
  migration and any further narrow scoped context are conditional product-driven follow-ons; final
  facade freeze and native/web composition remain owned by U15a/U15b/U15c. The exact child-session
  ownership/activation/close kernel, private code-free per-scope descriptors, counted
  current/future-scope factories, unpublished-scope rollback, exact scope-close claim retention,
  policy-stable Workspace retries, ABA-safe stable-key reuse, focused builder,
  provider-local keys, placement-scoped ExtensionPoint observation, runtime-private activation
  slots, managed root Handler/Task/Subscription sessions, typed per-scope
  Resource/Task/Subscription recipes, focused required/optional dependency declarations, and
  lifecycle-owned focused controller are landed.
- U9b is pending. `WindowElementState.next_state` and `WindowElementState.rendered_state` still
  retain arbitrary typed values and back old state/model APIs across component, domain, app, and
  gallery consumers. Those consumers belong to the U14a/U14b/U16/U21/U22 owner-migration or deletion
  waves. Do not preserve the doctrine behind a counted Entity binding, retained erased container,
  compatibility adapter, or raw ID seam. U9b physically deletes the maps, APIs, type registry,
  generic cache membership, implementation-only tests, and temporary checker after consumer zero.
- Automated source analysis no longer claims authoring safety or ergonomics. U24a still must run
  the packaged cold-author and GPUI comparison, a real native startup/restart executable, the final
  public restart baseline, and the third-party Extension with public artifacts and no-assistance
  external evaluation; the current facade fixture proves compilation only. U24b then closes the
  final native/web ceremony judgment, freezes the exact release roots, and exercises the final
  graph, native restart/conditional in-process disposition, web reload, and R34 matrix.
- The custom retention parser, type graph, policy ledger, mechanism-name sentinels, and synthetic
  Rust-language tests are deleted. The remaining U9b script reports only the exact two known
  `LegacyTypedValue` occurrence budget and must be deleted with the legacy type; it recognizes no
  Rust syntax and does not establish ownership, code-free status, or safety. The aggregate
  legacy-surface gate remains a shrinking migration inventory until U23.
- Public documentation now refuses to teach the frozen 0.1 generation, and both legacy `new`
  implementations plus their embedded templates are absent. U22 must create one compile-checked
  facade, scaffold, rustdoc, and onboarding path atomically; no compatibility layer or placeholder
  command may be added in the meantime.
- Default skills now refuse the removed scaffold and frozen authoring generation. The app-builder
  corpus retains only API-independent design and verification guidance; owner-specific alignment
  skills may read legacy components solely as extraction evidence for U14a/U14b migration.
- Public documentation has one vNext-oriented entry graph. Superseded plans, redundant audits,
  hand-maintained parity ledgers, temporary root plans, and narrative test journals were deleted;
  immutable engineering memory and Git preserve history without placing it in default navigation.
- Registry publication is deliberately unavailable before U17: there is no automated release or
  release-PR workflow and no workflow receives a registry credential. The existing
  `release-plz.toml` describes migration debt; it is not current publication authority.

## Canonical gates

Run the focused gate for the changed owner first, then the following current workstream gates:

```text
python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols
python3 tools/check_workstream_state.py
python3 tools/check_adr_supersession.py
python3 tools/check_layering.py
python3 tools/check_vnext_topology.py
python3 tools/test_vnext_authoring.py
python3 tools/test_vnext_facade_authoring.py
python3 tools/gate_default_teaching_surfaces.py
python3 tools/test_legacy_surface_policy.py
python3 tools/check_u9_retained_state_debt.py
python3 tools/check_surface_policy.py --compare-ref 7c9c5362d2e275badd59a57f64657204a60c0638
git diff --check
```

The Verification Contract in the authoritative plan decides which native, web, performance,
packaging, and external-consumer gates apply to a closing unit. A skipped required environment is
an open item, not a pass.

### Source product transfer custody — 2026-08-20

Focused `fret-ui` nextest regressions
(`source_ui_product_transfer_restores_exact_product_before_head_swap` and
`lifecycle_complete_root_placement_republishes_without_outer_root_authoring`) plus strict
`fret-ui` library clippy and `git diff --check` pass. The complete-root publication keeps the
current source UI product in a private move-only transfer guard through remaining precommit work.
Guard Drop restores the exact publication slot before the head swap; only the post-swap path
consumes the source for identity-bound retirement. The 2026-08-21 nested slice now reuses the same
guard after exact sealed-shell validation; unsupported shell shapes still fall back before placement
author code.

## Evidence ownership

- Stable decisions: `docs/adr/0334-*.md` through `docs/adr/0344-*.md`.
- Current implementation alignment: `docs/adr/IMPLEMENTATION_ALIGNMENT.md`.
- Unit ordering and acceptance criteria:
  `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`.
- Mutable execution state: `TODO.md` and this file.
- Historical command output and checkpoint narratives: Git history and immutable Wiki memory.

Do not copy volatile debt counts, digests, package totals, or scanner inventories into
architecture documents. The owning machine-readable policy or command output is the source of
truth.

The [toast viewport correction](U15A_PROGRESS_2026-10-31_TOAST_VIEWPORT.md) records an existing bottom-position failure
before listener migration: both owner regressions fail against original source and pass with
a definite viewport containing block. The complete default UI-kit library passes 604 with
zero skips; original-listener gallery integration passes seven, including exact dismissal
identity, independent owner isolation, Promise reuse/restart and all six positions. All-target strict Clippy passes for UI-kit and gallery; formatting and repository
receipts are retained with that scope. Native/GPU/package and
complete facade/U26-U29 acceptance remain open.

The [gallery listener-owner slice](U15A_PROGRESS_2026-10-31_GALLERY_LISTENER_OWNERS.md) retargets exactly nine snippets and
thirteen callback adapter sites. All seven final actual-input tests pass with local/default/
unrelated toast-owner isolation, exact dismissal/command identity, original Promise ID updates
and six positions; Sidebar retains selection/open/focus behavior. Original controls and later
mobile-predicate refinement are distinguished. All 375 policy cases remain, 370 are unchanged
whole cases, and 945 other corpus files retain their identities. All 403 policy/affected docs/source checks, strict lint and repository gates pass with raw
scope-specific receipts in the immutable archive; no full facade/native/GPU/
package or U26-U29 completion is inferred.

The [hello composed-owner follow-up](U15A_PROGRESS_2026-10-31_IMUI_LESSONS.md#hello-composed-owner-preservation-with-nativepixel-chain-retained)
adds one actual-input default IMUI composition case, retaining all old test bytes and the other
eleven accepted owner files. The final complete default library passes 194/194 with
zero skips; strict lint, format and repository gates pass. Initial focused/full results and
the narrow lint cleanup remain separately attributable. Hello's executable, wrappers,
source policy, script/suite/registry and changed-count-pixel policy remain unchanged. This is
CPU semantic/layout/response evidence and supplies no native/GPU/pixel or complete U15a-U29 gate.

The [native release-start budget correction](U15B_PROGRESS_2026-11-01_RELEASE_START_DEADLINE.md) retains original driver and
prepublication REDs, then passes 33 focused renderer/driver/port cases. Exact coordinate/metrics
authority precedes expiry, pending starts reuse their original deadline, and timeout retains
prepared/surface/target custody without acknowledgement. Final renderer/host all-target tests pass 149/149; default probe passes 16, and two
explicit required-hardware Apple M4/Metal offscreen cases pass. Strict owner/consumer lint,
format and repository gates pass with their separate raw receipts. This does not close wall-clock/wake/final-exit/supervisor or U26-U29 gates.

The [versioned native lifecycle integration](U26_PROGRESS_2026-11-01_NATIVE_LIFECYCLE.md)
adds workload10/schema11/script1 through the existing owner: dynamic B after A completion, two
transfer cycles, B close, surviving A and retained same-lifecycle loss handoff. The complete CPU37
journey, five new dynamic host cases, full owners1,332/consumers131 per configuration,15 existing
required-hardware cases, strict lint and CLI build/admission checks pass. The published-before-Accepted
recovery race has an actual retained RED/GREEN. Native OS execution remains unadmitted under two
locked-console preflights; complete costs/memory/five release pairs and U29 stay open. These results
do not reclassify older offscreen transfer/device receipts as native surface execution.

The [exact mounted-scale checkpoint](U26_PROGRESS_2026-11-01_EXACT_MOUNTED.md) freezes the entire
complement at 100/1,000/10,000 committed records, including the explicit scaffold and excluding the
two-record dirty panel. Complete CPU and M4/Metal nine-frame journeys, actual full graph/content,
close/exit, full-cycle allocator observations and strict lint pass. A real first-frame Word-width
rounding defect has preserved owner RED/GREEN and an unchanged pixel oracle. Old row/heap tuples
remain historical. Own-base surface policy fails two new categories and inherited debt fails 14;
this is an unmerged feature-branch checkpoint, not full module, native/release/memory or U29 admission.

The [explicit test-boundary and allocation-origin follow-up](U26_PROGRESS_2026-11-01_OWNER_ACCOUNTING.md)
preserves the prior checkpoint's failure and makes the existing test-only compilation boundary
local to the regression fixture. Original-base policy now passes without scanner/ref/name changes;
both focused configurations under the new module path, strict lint and format pass. Independent three-scale direct
record-Box origins and scene-buffer transfer reconciliation reuse the immutable final-v19 profiles,
with explicit unknown role/live/copy categories. No production storage optimization or U26 acceptance
is inferred; inherited policy debt and actual native/release/full-memory gates remain open.

The [bounded scene-buffer experiment](U28_PROGRESS_2026-11-01_SCENE_BUFFER.md) freezes an instrumented
compact-slice control before comparing one private moved-buffer candidate. Core ownership RED/GREEN,
all sixteen M4/Metal cases and three whole-cycle allocation/peak gates pass. Actual retained spare,
entry stride and same-frame render metadata remain explicit; earlier failed or wrong-scope commands
are retained. Complete affected suites and strict lint pass for the selected bounded prototype;
inherited policy debt, native/release/full-owner memory and U29 remain open. The relative per-buffer
capacity bound does not amend the frozen live budgets.

The [native diagnostic admission](U26_PROGRESS_2026-11-01_NATIVE_DIAGNOSTIC.md) records actual
visible-surface static journeys at all three exact scales and an acknowledged scroll journey.
Its original typing startup fails before input on empty font-trace rows; the bounded correction
passes real regression RED/GREEN, required hardware and affected checks. Fixed-source native replay
remains unexecuted after a locked preflight. All late samples and unexecuted dynamic rows remain;
neither the short development series nor a built release artifact passes the release/memory/U29 gates.

The [default-off Recorded lifetime evidence](U26_PROGRESS_2026-11-02_RECORDED_STORAGE.md) observes
unique two-Vec payload construction/final destruction at actual isolated CPU lifecycle seams.
Clone/fallback/panic controls and three complete scales pass; render live capacity returns to zero
at every immediate driver-return sample. Affected hardware/host/consumer and corrected strict
checks pass, retaining the original lint failure and both source families. This does not complete
deep/exclusive live roles, shared/GPU storage, copy/peak or native/release admission.

The [fixed direct compact reference](U28_PROGRESS_2026-11-02_DIRECT_REFERENCE.md) now supplies a
fresh-only default-off alternative in the same renderer, retaining complete admission/preparation
and primitive execution while bypassing both scene-encoding caches, their maintenance and payload
alignment. A real four-readback warm RED/GREEN, ten mixed cases per selection, sixteen workbench
hardware cases per selection, actual boundary counters and private scratch reuse distinguish the
route from a flag or forced miss. Affected owners, strict checks and bounded release controls
pass; original macro/lint failures and source variants remain. Native functional replay, the
frozen paired release campaign, full memory/copy budgets and production strategy choice are open.

The [prepared-device actual-GPU heap observations](U26_PROGRESS_2026-11-02_GPU_HEAP.md) extend the
existing exact-complement pixel fixture with optional process-wide DHAT windows. Six fixed
single-scale/current-or-direct processes complete 54 UI frames plus independent references,
full graph/pixel/resource checks, close and final exit. Snapshots stop after actual driver return
and, for the full cycle, after all run-local owners drop. Original no-profiler controls and
affected default/combined/strict checks pass. The observed mode differences are small relative
to the gross cycles; one sample per tuple is no latency/strategy verdict. Native/release,
exclusive live roles, machine copies, RSS and native/GPU memory remain unverified.

The [Parley glyph-count correctness receipt](U28_PROGRESS_2026-11-02_PARLEY_CLUSTER_COUNT.md)
and [prospective contract](U28_PARLEY_CLUSTER_CORRECTNESS_CONTRACT_2026-11-02.md) preserve the
real 512-to-zero panic, 255-to-one output failure, complete consumer glyph controls, original
prepare corpus and both hardware selections. The direct local dependency and four-byte stride
cost remain explicit. Old allocation profiles cannot isolate a future reserve hint after this
repair; the [capacity contract](U28_TEXT_CLUSTER_CAPACITY_CONTRACT_2026-11-02.md) stays suspended
until a prospective same-dependency amendment. No registry, native or full-memory gate is closed.

The [v2 same-dependency comparison](U28_PROGRESS_2026-11-02_CLUSTER_CAPACITY_REJECTED.md) now
executes that amendment and rejects the capacity hint under its frozen profile-peak criterion.
All original pixel/resource journeys and candidate validation gates pass; those successes do
not override the failed selection. Exact hint removal restores A's source while preserving B's
source, executable identities and full data. Atlas-upload counter variation and unresolved
peak causality remain explicit; no favorable rerun, threshold waiver or old-tuple substitution
is used. Actual-host/package/cold-author and complete release/memory gates remain open.
