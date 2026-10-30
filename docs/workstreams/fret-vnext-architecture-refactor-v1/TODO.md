# Fret vNext Architecture Refactor v1 - TODO

Status: Active

Last updated: 2026-10-30

Authority: `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`.
This file records current execution state; the plan owns requirements and dependency order.
Older detailed checkpoints are retained in dated audits and Git history, not competing open task lists.

## Current checkpoint

- [x] Reassess publication/rendering against source at `38fe6397f5` and local GPUI `7f9a39a9c0`.
- [x] Accept ADR 0345 and amend ordering, retention-proof, publication, and restart-only V1 scope.
- [x] Replan U26-U29 before broad migration; preserve existing unit IDs and scoped completion evidence.
- [ ] Implement ADR 0345. The initial U26 actual-GPU integration slice is implemented; whole-frame measurements and the target mechanisms remain open.

U8a/U14a ordinary authoring and Dialog work, U9a safety floor, U9c virtual-window scope, U10a recovery, and U12 render boundary have their recorded completion evidence.
U13 includes real hidden-Window/injected-backend presentation, resize, release-timeout custody, and acknowledged lifecycle rebind; actual-wgpu device recreation and the remaining input/services/public Windows are still open.
U11a has supervisor implementation and dedicated tests in `ce3f5b9989` plus fixture repair in `38fe6397f5`; full public packaged restart is not yet proven by that fact.

## Next executable slices

- [x] U26: compose the smallest actual-wgpu probe through the new host; keep injected-backend and real-GPU results distinct. See [integration receipt](U26_PROGRESS_2026-10-29_GPU_PROBE.md); this does not close U26.
- [x] U26: add explicit phase/request outcome accounting and unchanged-present/pointer-only scenarios to the internal probe. [Behavior proofs](U26_PROGRESS_2026-10-29_INPUT_ACCOUNTING.md) remain separate from actual-GPU campaign admission.
  [Six subsequent schema 3 GPU integration runs](evidence/u26-schema3-gpu-2026-10-30/README.md) completed all requests in local-edit/unchanged/pointer scenarios in both diagnostic modes; development-profile late observations remain recorded and the frozen release campaign is still open.
- [x] U26: add the [version 2 all-dirty workload](U26_PROGRESS_2026-10-30_ALL_DIRTY.md) with root/child revision and actual painted-background proofs. Its one actual-GPU attempt failed before presentation; version 2 GPU validation and full-assembly comparisons remain open.
- [ ] U26: instrument publication preparation, validation, layout/prepaint, scene assembly, encoding, upload, and submission work using existing diagnostics. [Owner costs](U26_PROGRESS_2026-10-29_OWNER_COSTS.md) cover inclusive UI phases, full-root subsets, actual frame records, and named renderer upload streams; complete visit/byte/live-set coverage remains open.
  [Borrowed tree-operation counters](U26_PROGRESS_2026-10-29_NODE_WORK.md) add actual layout/measure/prepaint/paint calls; this still does not count every inventory field or byte.
  [Short-circuit inventory observations](U26_PROGRESS_2026-10-29_INVENTORY_VISITS.md) cover four named predicate scans; earlier/nested fields and directory work remain outside those counts.
  [Construction and storage observations](U26_PROGRESS_2026-10-29_CONSTRUCTION_STORAGE.md) add real detached mount/shell operations and shallow owner-role capacities; actual allocator/copy bytes and complete live sets remain open.
- [x] U26: run the [public Fret DHAT feasibility pilot](U26_PROGRESS_2026-10-30_DHAT_PILOT.md). It proves the standard heap tool can observe 64 public lifecycle cycles; owner attribution, native/GPU memory, scale budgets and the full U26 memory campaign remain open.
- [x] U26: add [optional probe heap observations](U26_PROGRESS_2026-10-30_HEAP_PROFILE.md) with feature/CLI admission, standard DHAT output and failure-preserving redraw snapshots. Successful native frame heap export and complete memory admission remain open; timing builds exclude the feature entirely.
  A [current-source release attempt](evidence/u26-native-current-2026-10-30/README.md) builds cleanly at `acaf6b25a4`, but the console changes to locked before invocation and surface acquisition fails with zero frames. Preserve this failed result; no native heap or release campaign passage is inferred.
- [x] U26: execute [injected-backend row scaling](U26_PROGRESS_2026-10-30_CPU_SCALING.md). One local child edit rewrites 408/4,008/40,008 actual records at 100/1,000/10,000 rows and invokes both Views; corrected explicit exits pass. This is structural/heap evidence, not exact target-element scales or actual-GPU/release timing admission.
- [x] U26: [characterize the early default-layout gap](U26_PROGRESS_2026-10-30_DEFAULT_ENVIRONMENT.md). Theme/font legacy-global indexes alone make the fixture incomplete before named record scans, and the intact product refuses the local shell.
- [x] U26: migrate the needed kernel environment observations through their final owner before interpreting selective-publication costs. Preserve complete phase/cache invalidation, exact provider/Window generations, incomplete admission and full-root fallback until replacement ownership is proven.
  The [scoped environment foundation](U26_PROGRESS_2026-10-30_SCOPED_ENVIRONMENT.md) declares the two Runtime Resources and immutable code-free captures. The [published cutover](U26_PROGRESS_2026-10-30_PUBLISHED_ENVIRONMENT.md) implements placement subscriptions, captured phases, cache identity, stale-candidate rejection and environment-aware VirtualList handoff; cutover correctness, native input batching and strict owner checks pass. Absent legacy callback queries also stop creating typed state, admitting the native local edit with zero full-root fallback and 0/1 root/child renders. The [clean scoped structural follow-up](U26_PROGRESS_2026-10-30_SCOPED_CPU_SCALING.md) confirms 405/4,005/40,005 preserved clones and 408/4,008/40,008 mounted writes, plus four complete full-product scans. Selective authoring is now measured; physical locality, dependency-key cost and the shared-product representation remain open.
  [Owned text tag values](U26_PROGRESS_2026-10-30_TEXT_TAG_OWNERSHIP.md) move nested label ownership into the portable DTO boundary shared by Theme, ordinary styles and attributed spans; the Theme-only normalizer is removed. This closes that data-provenance class, not the environment/invalidation or complete-product gate.
- [x] U26: preserve callback absence in [keyboard, Timer, command and layer queries](U26_PROGRESS_2026-10-30_OPTIONAL_HOOK_READS.md), extending input-time selective admission without weakening real callback custody or inventory.
- [x] U26: reduce the [ordinary kernel inline footprint](U26_PROGRESS_2026-10-30_KERNEL_FOOTPRINT.md) from 3,608 to 992 bytes on the measured 64-bit target by lazily allocating cold legacy bindings. Retention/resource behavior passes; the clean-source follow-up preserves work/allocation counts and observes profile peak bytes 843,746,075 → 634,977,083. This is injected-backend Rust heap evidence, not release timing or complete owner-memory admission.
- [x] U26: add and execute [per-frame process allocation deltas](U26_PROGRESS_2026-10-30_FRAME_HEAP.md). Local update allocates 9.36/86.96/1,029.18 MB across the three requested-row scales despite 0/1 authoring. Unchanged/pointer allocation also scales. These are process-boundary observations; owner/copy/live-set gates remain open.
- [ ] U26: freeze workload, machine/build tuple, sampling, absolute display target, and memory budgets; run source-level cold-author TestApp feedback. The [protocol v1 draft](evidence/U26_MEASUREMENT_PROTOCOL_V1.md) predeclares targets but is not yet admitted.
  The [opt-in fixed-font probe](U26_PROGRESS_2026-10-30_FIXED_FONTS.md) resolves six bundled assets, checks exact families and actual-adapter content/missing-glyph outcomes. Default/system-font receipts are unchanged; locked native display state leaves fixed-font frames and full tuple admission unverified.
  The [source-level author protocol](evidence/U26_SOURCE_AUTHOR_PROTOCOL_V1.md) fixes the three tasks and evaluator rules. [S1 attempt one failed](evidence/u26-source-author-s1-2026-10-29/README.md): the counter's public components/listeners did not compose; independent replay confirmed exit 101. The [fresh S1 attempt two](evidence/u26-source-author-s1-2026-10-30-attempt2/README.md) now passes the executed 0→1→2, close and exit journey on the corrected public source baseline within the original budget. This is source/path-dependency evidence only; S2/S3, U24a packaging and human onboarding remain open.
  Its S2 preflight records missing public keyboard ingress in `TestApp`; keep Escape coverage unverified until that capability is supplied.
  The subsequent [public keyboard slice](U26_PROGRESS_2026-10-29_PUBLIC_KEYBOARD.md) adds complete key presses with owner proofs; full public S2 composition and a fresh independent trial remain required.
  [S2 attempt one](evidence/u26-source-author-s2-2026-10-30/README.md) executes dynamic-child and nested-Dialog behavior on independent replay but fails protocol delivery: the mandatory author report is absent. Preserve failed Tab and compilation records; a fresh complete trial is required.
  The [explicit public Keymap supply](U26_PROGRESS_2026-10-30_PUBLIC_KEYMAP.md) now supports typed Tab/Shift+Tab bindings through the existing App Resource path, with facade-only focus/activation evidence. It does not reclassify S2; freeze a new source before another complete trial.
  [S2 attempt two](U26_PROGRESS_2026-10-30_S2_ATTEMPT2.md) independently replays the new Keymap path but fails because the surviving panel was never made non-zero before the closed sibling was removed; its incomplete monotonic/raw record is preserved. A new complete S2 trial is required.
  [S2 attempt three](evidence/u26-source-author-s2-2026-10-30-attempt3/README.md) independently replays the required non-zero survivor and Dialog behavior, but fails the source-reading and mandatory report/finish rules. Its coherent 35-command record and original failure are immutable. [Attempt four](evidence/u26-source-author-s2-2026-10-30-attempt4/README.md) executes all 15 behavior outcomes in 28m57s and delivers the required report/finish files, but discloses private-declaration filter overexposure and one missing interrupted command record; behavior passes while the strict frozen-trial gate remains open.
  [S3 attempt one](evidence/u26-source-author-s3-2026-10-30-attempt1/README.md) independently replays contribution/conflict, managed Subscription, prepared uninstall, old-ingress rejection and single-callback reinstall in about 20m40s. Its original input-read/bootstrap clock and raw-capture gaps fail the strict protocol; direct visible retained-UI uninstall also remains unsupported in that trial. Preserve the failure and prepare command recording before the first read in a fresh attempt.
  [S3 attempt two](evidence/u26-source-author-s3-2026-10-30-attempt2/README.md) is independently accepted as `pass_with_disclosed_deviation`: executed behavior, complete canonical records, public-only/no-guidance and the original budget pass in 22.292481 minutes. The parent's prompt-availability promise failed and remains disclosed; the evaluator does not treat it as a required-task/record/time failure. Public observation retirement before uninstall remains explicit ceremony, while direct mounted-UI uninstall and U24a are unverified. Preserve the qualified verdict and all earlier failures.
  [Public neutral builders and counter/Dialog fixtures](U26_PROGRESS_2026-10-29_PUBLIC_NEUTRAL.md) now use the target owner directly. The validated [initial-observation slice](U26_PROGRESS_2026-10-30_INITIAL_OBSERVATION.md) supplies startup IDs without extra rendering; S1 attempt two is accepted and a fresh complete S2 trial remains required.
  The [release startup correction](U26_PROGRESS_2026-10-30_RELEASE_STARTUP.md) preserves initial-root designation when debug assertions are disabled. The frozen S1 consumer now also passes a separate release replay; its original default-profile receipt is unchanged. This does not admit the release measurement campaign.
  [S2 attempt five](U26_PROGRESS_2026-10-30_S2_ATTEMPT5.md) independently passes behavior and the original clock budget (27.9162 minutes, zero exclusions), but fails protocol because overbroad formatting exposed frozen framework source targets. Its exact replay, all original failures, root Dialog wrapper and focus/default-feature friction remain archived; no S2 acceptance is declared.
- [ ] U27: characterize abort/stale-input/owner-close safety before replacing whole-Window shell reconstruction.
  The [candidate-custody characterization](U27_PROGRESS_2026-10-30_STORAGE_EXPERIMENT.md) covers detached partial abort, Entity/Resource staleness, warmed current text resources, delayed input and retired binding rejection. Competing head replacement, candidate-prepared resources, destructive close and the remaining adversarial matrix stay open.
- [x] U27: compare two bounded immutable-description layouts over the same real authored records and nested placement edges. [Fixed-shape scale observations](U27_PROGRESS_2026-10-30_STORAGE_EXPERIMENT.md#observed-description-operations) distinguish placement-block sharing from 64-record-page clean copying. Neither is a production product, a complete cost comparison or a final representation selection.
  The [historical heap-stack intake](evidence/u27-historical-heap-attribution-2026-10-30/README.md) locates distinct description, record-directory, kernel/node and layout/scene allocations in the existing combined profile. It cannot apportion a single local update; isolate that warmed window before using allocator proportions to select a production slice.
- [x] U27: isolate [one warmed local-update allocation stack](U27_PROGRESS_2026-10-30_LOCAL_UPDATE_HEAP.md) at 1,000 requested rows / 4,008 mounted records. Its 86,955,512 requested bytes match the frame delta; disjoint manual site groups separate shell buffers, mixed record slots, real kernel Boxes and layout/scene work. Preexisting live storage is untracked, and this selects no production layout or complete memory budget.
- [ ] U27: land one versioned product representation and mutation-boundary validation; remove its replaced code and losing experiments.
  The [first production shared-description slice](U27_PROGRESS_2026-10-30_SHARED_DESCRIPTIONS.md) installs placement blocks in the sole record store and borrows clean data through capture/mount/phases. One 4,008-record local update observes zero preserved clones and 71,085,504 requested bytes versus 86,955,512 before; event count rises by 27. New UiTree/kernels, whole directories and four complete inventories remain. Default/diagnostics UI suites and strict lint pass; three-scale follow-up retains the all-dirty byte/event increase. Physical locality, mutation-proof replacement and full budgets remain open.
- [ ] U28: correct cache lookup ordering and artificial text batch boundaries; measure compact full assembly versus CPU-fragment reuse.
  The [private complete-frame lookup correction](U28_PROGRESS_2026-10-30_CACHE_ORDER.md) passes a real-adapter owner red/green regression, 259 renderer unit tests and strict all-target Clippy. It skips assembly on an existing complete hit. The subsequent [adjacent text slice](U28_PROGRESS_2026-10-30_TEXT_BATCH.md) merges 100 compatible labels while preserving eight actual-adapter pixel cases, exact paint ranges and scope markers; 261 renderer tests, selected conformance and strict Clippy pass. Net workload cost, complete mixed input and the remaining U28 gate are unverified.
- [ ] U28: enable any non-adjacent scheduling only after pixel equivalence and net-cost evidence.
- [ ] U18a: integrate the complete shared scene/resource contract through actual native frames for U29; U18b separately closes browser integration and final legacy input deletion before U23/U24b.

## Native and browser journeys

- [ ] U13/U11a: finish real backend composition/recreation, input/IME/services, dynamic Windows, and actual first-frame restart acknowledgement.
- [ ] U15a/U15b: close facade/defaults/diagnostics and public native startup without raw seams.
  U26 S1 preserves the first failed result as migration feedback; the second public-only trial passes after the target-owner neutral composition and initial observation work. Do not add a compatibility facade or treat this path trial as U24a packaged evidence. S2 still requires a fresh dynamic-child/Dialog trial.
- [ ] U24a: package-isolated native cold-author and third-party Extension proof; source probes do not count as this gate.
- [ ] U19/U14b/U15c: actual browser Canvas/input/IME/accessibility and full reload with shared interaction semantics.
- [ ] U29: record Continue/Simplify/Narrow from the frozen costs and cold-author evidence before U16/U21 expansion.

## Migration and release after the product checkpoint

- [ ] U16/U21/U22: migrate the journey-backed cohort and teaching surfaces; extract useful behavior before deleting deferred old-generation packages.
- [ ] U9b/U20/U23: delete legacy retained state, old hosts/aggregates/APIs, and direct patch hooks; no compatibility facade.
- [ ] U24b: final packaged native/web graph, safety, performance, and restart/full-reload proof.
- [ ] U17: publish coherent registry V1 only after applicable gates and explicitly start the external validation window.

## Deferred, not failed or completed

U25/U10b/U11b are post-V1 follow-on work, not an open prerequisite for this release.
V1 keeps the in-process profile absent and records it as deferred/not evaluated.
Ordinary lifecycle safety and restart-before-Closing for retained-UI Extension departure remain required.
Broader component work, universal GPU residency, and generic graph scheduling require separate evidence.
