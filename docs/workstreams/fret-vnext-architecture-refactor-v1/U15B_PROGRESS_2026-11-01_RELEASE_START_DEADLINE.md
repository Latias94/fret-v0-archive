# U15b: enforce the original release budget before backend start

Date: 2026-11-01. Integration base: `66f56964f6`.
Status: bounded release-start correction validated. Original REDs, final complete owner and
consumer results, strict lint and repository acceptance are retained as separate receipts.

## Existing liveness failure

The earlier per-target budget correction retained an unresolved release ticket but did not
age that ticket while the coordinator refused backend start due to a prepared presentation.
The driver poll returned Pending before the coordinator's only deadline check. Unpublished
cleanup also returned early after start rejection. Repeated own-target polls could therefore
remain Pending indefinitely without an acknowledgement or recovery transition.

Two new regressions execute against unchanged production first. The driver reaches its original
deadline while its exact presentation remains pending and fails the expected terminal-error
assertion; its before-deadline presentation/resolution control passes. A prepublication release
with a normally acknowledged sibling likewise fails the expected timeout/quarantine assertion.
The original sources, errors and test runs remain separate from candidate validation.

## Existing owner correction

The backend-neutral coordinator's existing `begin_release` now accepts the current
SurfaceClockTick from the same clock as the ticket. It checks current binding coordinates and
applied metrics revision before granting timeout authority. A foreign or mismatched ticket
returns intact with a typed rejection; even an expired one cannot quarantine another binding.
An authenticated expired ticket quarantines its surface, lease and any prepared frame without
backend release/present/discard or Drop, and returns the original coordinates/recovery action
as a typed start timeout. It never creates a release acknowledgement.

The native driver retains a rejected ticket and retries it from its existing `poll_release(now)`
using the same now for start and backend poll. It never mints a replacement or extends the
original deadline. Only PresentationPending remains retryable; StaleMetrics and other typed
preflight errors terminate the poll with error for the existing recovery path. New bind/render/
metrics/release requests cannot prolong an admitted start, but the already-issued exact
presentation may still finish before its deadline. The old separate public retry entry is
removed; one private ticket-start helper owns common result handling. All internal callers
provide explicit time; there is no old-signature wrapper or invented compatibility clock.

The lifecycle port supplies its existing per-target tick at first mint/start and delegates
progress to the driver. It removes duplicate retry orchestration and the unpublished early
Pending return. Sibling work still cannot spend this target's grace budget. Registry transfer,
ordinary Rebind, UI retirement, install identity and authentic acknowledgement requirements
remain with their existing owners. Published retirement still needs UI disposal as well as
renderer completion. Timeout does not authorize target extraction, installation release or
ordinary rebind.

## Bounds and safety oracles

The focused renderer/driver/port set passes 33 tests after the correction. New actual
contract tests cover exact deadline and preceding polls; both CloseTarget and Rebind;
before-deadline presentation resolution and exact ack; resolved-at-deadline rejection;
zero budget and u64 saturation; no fresh-frame/deadline extension; expired foreign/stale
metrics rejection; transient metrics failure becoming terminal instead of endless Pending;
prepared/surface/target retention with no backend start/discard/present; and sibling close
independence. A later published-Window regression verifies runtime recovery rather than a
false Closed outcome when the start remains blocked. That latter case belongs to the complete
owner run, not retroactively to the initial 33-case result.

The first all-target owner build identifies one missed old-signature call in a surface-lifetime
test. Adding its explicit starting tick is mechanical; all original assertions remain.
The compile failure and initial strict failure are retained. Two new tests also used explicit
Drop on scalar presentation tickets; strict lint rejects that form. One now holds the token to
scope end, and the other checks its original coordinates. Exact whole-source comparison proves
these test-only cleanups remove no resource, input or acknowledgement predicate. No benchmark, source parser,
clock service, scheduler, release coordinator replacement or compatibility facade is added.

## Remaining native and product obligations

This correction enforces a deterministic own-target poll budget across the former start gap.
It does not age unpolled targets, interrupt blocking backend/UI/destructor work, schedule wakeups,
measure wall time, or complete bootstrap/Extension/execution/final-exit/supervisor deadlines.
A never-bound close retains its existing no-backend terminal path. Poll opportunities within
one host turn still count separately; the prior published/unpublished first-tick ordering is
preserved. Quarantine intentionally retains resources for supervised process/page teardown,
so progress to recovery is not a resource-reclamation or bounded-memory claim.

The console is locked at the current read-only preflight; no OS surface run is attempted.
Offscreen GPU, when separately executed, cannot substitute for native present. Frozen U26
workload tuples/five paired release campaigns/full memory-copy-live-set, U27/U28 totals,
complete U18a/U15b, packaged U24a and U29 remain open. The independent next-workload intake
selects an opt-in real scroll-results connection; it has no passing result in this receipt.

## Final validation receipt

The final all-target renderer/host run passes 149 tests with zero skips. It includes the published
retirement case, and it follows strict all-target Clippy passing on the final source. The initial
149-pass source and its later test-only lint cleanup remain separately recorded. The probe's
default profile passes 16 tests (seven manual cases unexecuted); strict all-target probe lint
also passes. Two explicitly required-hardware tests pass on Apple M4 / Metal: authored two-Window
text/chrome/overlay/scale/close pixels with separate devices, and the shared-device variant with
independent renderers and resource namespaces. Queue completion/readback and renderer text-blob
release are observed; neither test creates an OS Window surface.

Package formatting and layering/topology/ADR/workstream/skill/whitespace gates pass. All 47
scoped final render/host/config input hashes remain unchanged across final acceptance. The
consumer source identity check is explicitly post-run against baseline HEAD; it is not backdated
as a pre-run source/binary stamp. Original/final complete sources, regressions, patches, source
reviews, parent cleanup, initial compile/lint errors, raw argv/streams and final receipts are in
`evidence/u15b-release-start-deadline-2026-11-01/raw-validation.zip`; its README records SHA-256
and entry count. No native presentation, full workspace, elapsed-time or U15b/U26-U29 completion
is inferred from these bounded results.
