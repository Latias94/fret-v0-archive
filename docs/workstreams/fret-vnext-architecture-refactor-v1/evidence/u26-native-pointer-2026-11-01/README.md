# Native mouse ingress and ordered input geometry - 2026-11-01

Base: `e3e12e2768a117549c0ee267f11d0ea6315e0eae`.
Outcome: **bounded implementation and functional validation PASS; own-base and inherited
legacy-surface policy FAIL**. No U26-U29, live OS mouse/IME, physical presentation, complete
workload or cost admission is claimed. The [progress receipt](../../U26_PROGRESS_2026-11-01_NATIVE_POINTER.md)
connects contracts, original failures, corrective source and remaining gates.

Archive: `raw-validation.zip`, 502 entries, 2,197,482 bytes; SHA-256
`3af59bf4b902e82be93bf16a78ef98c8fe1db93e558e70372e261f6586194c01`. ZIP CRC and every content entry's byte length/SHA-256 match the embedded
manifest. All 60 command outcomes retain argv, controlled environment, output and terminal result.
Original compile errors, wrong filter, real REDs, temporary diagnostic and both lint failures
remain separate historical records. [Archive metadata](archive-info.json) records the identity
and custody boundary. The pre-identity receipt body is archived separately to avoid self-reference;
packaging-only document checks are retained in `post-package-validation/` beside the ZIP.

The native adapter uses one mouse stream per accepted Window, the existing exact-Window queue,
callback-owned physical positions, finite f64-to-DIP conversion, independent three-button
click state, normalized modifiers, cancellation and line/pixel wheel translation. Blur queues
WindowBlurred before the single focus event; generic UI cancellation releases pressed/capture
custody. Pressable focus and activation honor mouse Up.is_click. No author callback runs in the
native translation callback, and no public context or raw-event queue is introduced.

Metrics retain portable arrival order while renderer rebind coalesces only backend work.
Consumed input-prefix geometry stays separate from final renderer layout; pointers prepare the
existing input-layout seam only when the two geometries differ. A scale/logical-size packet
finishes within the existing bounded cut. Height changes bypass an inapplicable width-only
manual helper and use existing solved or normal layout. Scale1->2->1 without pointer motion
invalidates held clicks and completed sequences at each accepted transition, using exact f64.

| Executed check | Actual result and scope |
| --- | --- |
| Complete diagnostics-disabled owners04 on v7 | 3,225 PASS: core147, UI1,806, Runtime1,095, native177; one manual UI skip |
| Complete diagnostics UI05 on v7 | 1,815 PASS; one manual UI skip |
| Final complete native47 on v10 | 178 PASS; zero skips, including the unchanged scale-roundtrip regressions |
| Final facade/heap probe48 and unprofiled probe49 | 109 PASS each; nine manual skips each |
| Final strict all-target46, format51, frozen diagnostics52 | PASS; original strict08 and strict42 failures retained |
| Required native-manifest hardware50 | Four PASS on Apple M4/Metal; existing offscreen glyph/lifecycle oracles, 114 other cases unselected |
| Layering36 and topology37 | PASS |
| Sealed own-base53 and inherited baseline54 | FAIL: one added UI type use (2,139->2,140); 14 growth categories against the workstream base (UI2,112->2,140) |
| Sealed retained-debt55, ADR56, workstream57, skills58, teaching59, whitespace60 | PASS |

Run02 is genuine RED for missing blur cancellation and returning-drag activation. Corrective03
passes266, with later stronger focus and two-Window21 passing30. Run22 mistakenly selects zero
tests and is not a behavior verdict. Correct filter23 genuinely fails the resized footer's first
native click. Run24 passes46/fails2: the footer remains wrong and the budget fixture incorrectly
mixes acknowledgement and tail redraws. Only the fixture notification boundary is corrected.
Existing dump25 and temporary diagnostic26 retain their failures; actual node bounds identify
root400/Column200/footer160 despite correct final solved geometry. The temporary source is
precisely removed. Height-corrected27 passes12; complete04 executes the direct grow/shrink and
private budget regressions. Review judgments do not overwrite any of these runtime failures.

A later independent source audit finds P2 NP-SCALE-ROUNDTRIP-001. Tests-only v8 run38 fails both
reported tests: both queue variants retain held-click qualification and stale click_count2;
concrete activation is4 instead of3. The ordinary/pending loop variants are two observations in
one test, not two additional reported tests. V9 fixes admission and the private packet type
alias; complete native39 passes178. Strict42 then detects duplicate loading of existing support.
V10 shares that same cfg(test) module once at the crate root; test assertions and production
logic stay unchanged. Final46-52 all pass. All original reports and failures remain immutable.

Initial metrics, v3 adapter/cancellation, v6 prefix geometry and v7 height reviews are source-only
and find no confirmed P0-P2 in their bounded scopes. The later independent v9 closure closes
NP-SCALE-ROUNDTRIP-001 at source level without an execution claim. The separate v10 supplement
verifies the shared support/import correction and unchanged test registration/assertions and
production hashes, finding no confirmed P0-P2 in that bounded scope. No reviewer runs or adopts
parent tests as independent evidence.

All 799 named local source/build inputs and21 changed Rust/contract snapshots match final46-52.
Core/UI/Runtime source and tests remain v7, while the final native suite runs v10. V8 changes only
two test files from v7; v9 changes three native production files and ADR0263; v10 changes only
three cfg(test) module/import paths. Named custody is separate from final documentation and is
not exhaustive external-input, binary, allocator/copy/live-set or performance attestation.

Cargo is serial on Rust1.92, locked/offline with the shared target, one build job, disabled
incremental compilation and two test threads (hardware one). Only fret-ui test/dev debug symbols
are omitted. Default in command labels means diagnostics disabled; commands explicitly disable
default features. Heap-enabled correctness is not a memory measurement. The new host/geometry
state and scale invalidation belong to total cost; older receipts are not same-source controls.

The recorded console preflight is locked. No new native OS surface or physical mouse/IME journey
runs here. Native event values, backends and IME sinks are injected. Existing hardware texture
pixels do not prove the new mouse callbacks, OS capture, candidate UI or native presentation.
Full workload/release/copy/live-set, packaged cold authors, inherited policy and U29 remain open.
