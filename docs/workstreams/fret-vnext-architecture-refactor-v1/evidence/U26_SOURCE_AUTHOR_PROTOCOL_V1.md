# U26 source-level cold-author protocol v1

Status: Tasks and evaluation rules frozen before the first source-level trial. No trial result is
declared here; this does not admit the runtime measurement campaign or close U24a.

Date: 2026-10-29

Authority: the [plan's cold-author decision budgets](../../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md#cold-author-decision-budgets).
API source baseline: `1f9b4f1e050347f09acdad3fd1664e8ed74afea0`.

## Environment and evaluator prerequisites

- Use the pinned Rust 1.92 toolchain, Cargo, nextest, and the repository's existing dependency cache.
  Record the actual compiler, lockfile, OS, source commit, and evaluator identity at trial start.
  Work in a new standalone consumer directory; do not modify framework sources or existing examples.
- For this U26 source-level exercise, a path dependency on the public `fret` package is allowed and
  must be recorded. Only public authoring and testing surfaces may be used. Dependencies on raw
  runtime/UI/host/renderer owner crates, private tooling, and internal escape hatches fail the task.
  U24a must repeat the applicable tasks using package artifacts without path/Git overrides.
- A cold author starts in a fresh context without this project's implementation/review history.
  For an automated trial, record the agent/session and that it is an automated authoring proxy,
  not a human onboarding-time measurement or a different-provider evaluation. Do not assert model
  independence from a requested model name. No external model is required.
- The author receives only the task, these constraints, the public repository documentation and
  rustdoc/API surface, plus environment paths. Existing internal probes, tests, and compile fixtures
  are not starting solutions. The author may inspect public declarations/documentation to learn an
  API; importing an internal owner remains disallowed.
- A separate evaluator checks the consumer, public-only dependency/import boundary, observable
  behavior, raw command results, elapsed accounting, and assistance log. It has not authored the
  consumer. A compile-only result or unexecuted assertion is insufficient.
- Run Cargo commands serially with `-j 1`, reusing the normal target cache. Record build/cache wait
  separately. Framework-caused compilation/API failures, searches, debugging, and detours count
  toward authoring time; only actual dependency download/build waiting is excluded.

### Baseline capability preflight

Pre-trial independent inspection found that baseline `TestApp` exposes pointer activation through
`press_at` (`ecosystem/fret/src/testing.rs`) but no public keyboard/general-event ingress. S2's Escape
assertion therefore cannot currently execute through the allowed surface. S2 is not admitted for a
complete trial on this source. Record that specific public capability gap separately from elapsed
authoring time; do not label it a measured 90-minute overrun. Keep the Escape requirement: neither
internal event injection, a click substituted for Escape, nor a skipped assertion can pass S2.
Once the public capability exists, record a new API source baseline before beginning that trial.
This preflight is not a trial outcome or an excuse to claim the S2 gate passed. S1 may proceed.

## Exact tasks and initial budgets

Each task has its own fresh author context and clock. A preceding task is not a warmup solution.

### S1. Starter through the public TestApp — 60 authoring minutes

Create a standalone consumer package using only `fret` and the Rust standard library. Define an
ordinary stateful root using the public authoring vocabulary. Its UI has a heading, an increment
button, and a visible `Clicks: N` label starting at zero. Give the button a stable test ID and give
the label a test ID containing the current count so its published state can be observed through
the public test harness.

Use the public `TestApp`/`TestWindow` path to create the root and Window. Execute a regression that
observes zero, activates the real button twice, observes one then two from the published UI, and
closes/exits through the public lifecycle with successful outcomes. State mutation must come from
admitted UI events. Preconstructing an owner-crate Entity, mutating an external signal instead of
the View, or directly invoking the listener does not satisfy this task.

Deliver the consumer manifest, source, executed test, exact commands/results, authored dependency
and wrapper list, time accounting, and any unavailable conveniences. This is a TestApp starter;
it does not claim a visible native Window or GPU frame. Record native startup convenience as
unavailable when it is absent rather than substituting an internal host.

### S2. Event-created child and Dialog — 90 authoring minutes

Create a standalone public consumer with no child panels initially. An admitted Add action creates
two independently owned stateful child panels through the public update context. Each panel has
its own increment control and visible count. Reorder the keyed panels, close one, and add another;
the surviving panel keeps its state and the new one starts at zero.

Open a modal Dialog from a child control using the public composition path. Verify topmost modal
interaction, focus entering the Dialog, dismissal by its ordinary close action and Escape, and
focus restoration to the surviving trigger. Execute these outcomes through the public test
harness. Include the actual event sequences and published-state/focus assertions. Extra author
wrappers and any missing public operation remain visible friction.

### S3. Separately authored Extension — 120 authoring minutes

Create a consumer and a separate Extension package. Declare a typed contribution through the
public Extension/Resource/ExtensionPoint support surface, install it into the consumer, and make
the contributed panel observable. Exercise a managed Task or Subscription whose ownership ends
with the Extension. Install a conflicting contribution and observe the declared typed rejection;
uninstall the original contribution and prove that its panel and managed work no longer act on
the consumer. Reinstall and prove one active contribution without duplicate callbacks.

Execute install/conflict/uninstall/reinstall through the public testing/lifecycle surface. Deliver
both manifests and sources, the executed behavior regression, ownership outcomes, and assistance
and timing records. This U26 source-level exercise cannot establish package-isolation success.

## Clock, assistance, and result rules

Record start/finish in UTC and monotonic elapsed time. Keep each command, its exit status, and its
download/build wait duration. Authoring time includes reading, implementation, searches, API
errors, debugging, and test correction. Do not relabel framework-caused errors as excluded setup.
If accounting cannot distinguish build waiting, retain total wall time as a conservative upper
bound and mark the finer breakdown unavailable.

No maintainer API answers, code patches, or guided corrections are supplied during a trial. Any
assistance is logged verbatim and fails that trial's no-assistance gate. The evaluator may reject
an outcome but does not coach the author into a passing result. A subsequent attempt receives a
new trial ID and preserves the first attempt and its failure.

Pass requires correct executed behavior, public-only authoring, no maintainer assistance, complete
available records, and authoring time within the original task budget. Wrong behavior, an internal
seam, assistance, or excess time fails. Missing execution evidence is unverified. Known safety
contracts may explain ceremony but do not waive the budget. No result changes these tasks or
budgets retroactively; an amendment begins a new campaign with the old result preserved.

Archive the original task prompt, raw consumer files and lockfile, command/assistance log, digests,
evaluation, and limits. Source-level and packaged outcomes stay separate. U29 Continue still
requires the applicable runtime cost gates and U24a packaged cold-author evidence.
