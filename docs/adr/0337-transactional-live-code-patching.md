# ADR 0337: Transactional Native Live-Code Patching

<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "not-implemented",
  "vnext_contract_domains": [
    "live-code-transaction",
    "patch-candidate-authenticity"
  ],
  "supersedes": [
    "0105",
    "0110"
  ],
  "amends": []
}
-->

Status: Accepted (vNext contract freeze)

Alignment: Not implemented

Date: 2026-07-12

Last amended: 2026-10-29

Decision owner: patch-candidate authenticity, the runtime live-code transaction, native patch
policy, the conditional all-Window structural-reconstruction coordinator, irreversible engine
apply, state restoration, and restart classification.

Implementation status is maintained only in
[`IMPLEMENTATION_ALIGNMENT.md`](IMPLEMENTATION_ALIGNMENT.md). Execution state belongs to the
[active plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md) and
[workstream](../workstreams/fret-vnext-architecture-refactor-v1/WORKSTREAM.json).

## Context

A transport notification plus an engine call is not a patch transaction. It does not prove that a
candidate belongs to this process and build, that the patch domain is complete, that ABI/static/TLS
constraints hold, or that all old typed values, futures, vtables, callbacks, and drop glue have
quiesced. Applying a patch before those proofs creates an irreversible mixed epoch.

Fret therefore owns candidate authenticity, lifecycle closure, state migration, failure semantics,
and mode-neutral recovery coordination. Subsecond is an injected native patch engine only. ADR 0336 supplies safe
point, quiescence, teardown, and old-epoch-zero capabilities; ADR 0335 supplies Resource and
Extension migration; ADR 0338 supplies target hosts and supervision.

## Delivery applicability

The first vNext release records in-process patching as **deferred, not evaluated**.
This is a scope decision, not `DisabledByDisposition` or a successful safety/latency result.
U25, U10b, and U11b require a separately scheduled post-V1 follow-on; they are not dependencies of U24b/U17.
All patch authenticity, static/TLS, census, irreversible-commit, and latency requirements in this ADR remain mandatory before future enablement.
Owner/epoch accounting, code-free retention, quiescence, migration-codec custody, bounded pending Extension transactions, and recovery remain mandatory for ordinary lifecycle use under ADR 0336.
Retained-UI Extension departure remains restart-before-Closing under ADR 0344 until the conditional all-Window coordinator is proven.
Old direct-apply hooks must be removed with the old host generation; deferral never makes them a supported fallback.

## Decision

### Mandatory recovery is below the optional in-process capability

Native supervised rebuild/restart and web full reload are mandatory recovery capabilities, not
degenerate patch candidates. They consume a code-free runtime recovery request, reach the same
safe-point and checkpoint/shutdown boundary supplied by ADR 0336, and return typed restart or reload
outcomes. They do not require an artifact manifest, `PreparedPatch`, `PatchEngine`, root-ABI
fingerprint, static/TLS classification, or Subsecond.

The in-process patch coordinator, if separately scheduled, composes on top of that recovery substrate. Its implementation, safety campaign, and latency disposition are deferred beyond the first vNext V1 release.
V1 ships supervised native restart and web full reload with no enabled in-process profile; it does not need to construct patch manifests, implement a fake patch engine, or run a Subsecond comparison to qualify for release. It may escalate any
unsupported, timed-out, post-`Closing`, or ambiguous outcome to mode-neutral recovery, but the native
host, web host, and public restart loop never depend on patch preparation. A failed native or web
build leaves the current process or page running; only a successful replacement build may request
the bounded checkpoint/shutdown handoff. This dependency direction remains true even when the
Subsecond adapter is permanently disabled by the latency or safety disposition.

### One conditional structural-reconstruction coordinator

An in-process code-epoch rebuild and an in-process Extension departure that intersects retained
Window UI need the same structural operation: enumerate every managed Window, capture only eligible
code-free interaction state, retire the exact old products, cross the destructive owner or epoch
boundary, rebuild every required product, publish and present one coherent replacement set, and
perform final liveness validation before reopening dispatch. Fret has one private runtime-owned
coordinator for that operation. Extension transactions and live-code transactions may enter it only
through distinct single-use capabilities; neither owns a second Window head, safe point, or
reconstruction state machine.

This coordinator is conditional and is not a dependency of ordinary same-epoch publication, the
public Application lifecycle, TestApp, native/web first Window, or mandatory recovery. Without an
enabled and fully proven coordinator, a replacement, uninstall, or cascade that intersects retained
Window UI returns runtime `RestartRequired` before the departing owner enters `Closing`; the public
lifecycle maps that disposition to `RecoveryRequired`. Fresh install,
UI-free transactions, and complete disjoint transactions remain eligible for their ordinary
in-process paths.

Private retirement, reconstruction, acknowledgement, or finalization types may exist before the
coordinator is enabled. Their existence and unit coverage are substrate evidence only: they do not
authorize production reachability, satisfy the complete interaction matrix, prove renderer/surface
presentation, advance CodeEpoch, or change the restart-only V1 disposition. Concrete typestate
names and implementation progress belong in the active workstream, not this ADR.

### Authoritative producer and private session

Only the published `fretboard` supervisor may produce a candidate accepted by Fret. It launches the
native child and establishes a private inherited IPC capability with a random, process-scoped,
single-session credential. The credential is not a public listener or environment-variable secret.

Each candidate has a unique monotonic `PatchId`, session identity, sequence, and freshness data.
Replay, duplicate, wrong-session, and post-restart candidates are rejected before user dispatch
closes. Dioxus messages, filesystem markers, paths, and raw jump tables are untrusted producer
inputs, never prepared patches.

### Complete artifact manifest

The versioned manifest binds at least:

- schema and producer version, Patch ID, session, sequence, and timestamp;
- base and expected CodeEpoch;
- build identity, target, profile, compiler, and relevant codegen settings;
- the complete patch-domain artifact/dependency closure and exact sources;
- stable kernel root-entry ABI fingerprint;
- object format, architecture, and whole-domain static/TLS census;
- application artifacts, engine payload, and jump-table/image hashes;
- exact engine adapter protocol/version;
- session count, byte, age, and growth estimates.

Every linked artifact is classified as stable kernel, supported application/tip domain, dependency,
or unknown. Unknown, omitted, unsupported, or unverifiable artifacts are restart-only. Hashes cover
canonical manifest bytes and all referenced payload bytes; paths and producer assertions are not
trusted evidence.

### Runtime-only preparation and one coordinator

Only the main-thread runtime validator can construct private `PreparedPatch`. It authenticates the
session and sequence, verifies current build/epoch/target, rehashes all bytes, proves dependency and
patch-domain completeness, validates root ABI and static/TLS classification, and checks budgets.

One runtime coordinator serializes candidates and owns the only `PatchEngine::apply` call site.
Hosts and transports carry code-free bytes and wakes only. Later queued candidates are revalidated
against the epoch current when processed.

Every candidate has exactly one terminal outcome:

- `Rejected(reason)`: untrusted, malformed, stale, duplicate, or wrong-build input; no destructive
  close occurred.
- `RestartRequired(reason)`: a valid candidate or in-progress transaction cannot continue safely
  in process.
- `Committed { old_epoch, new_epoch, patch_id }`: engine apply, reconstruction, restoration, and
  first structural frame completed.

Rejection and restart are not aliases.

### Forward-only transaction

```mermaid
stateDiagram-v2
    [*] --> Running
    Running --> Prepared: validate candidate
    Prepared --> Closing: consume safe point
    Closing --> Quiescent: close and acknowledge work
    Quiescent --> Snapshotted: capture allowed data
    Snapshotted --> OldEpochZero: reverse drop and census
    OldEpochZero --> Applied: one engine call
    Applied --> Installing: advance epoch and reconstruct
    Installing --> Running: first complete frame commits
```

Before `Closing`, invalid input is rejected and supported-but-inapplicable work requests restart
while the old epoch may continue until supervision begins. Once `Closing` starts, no failure returns
to the old `Running` epoch. Timeout, quiescence or snapshot failure, drop panic, nonzero census,
engine failure/unknown result, install/migration failure, and first-render failure keep dispatch
closed and require supervised restart.

The coordinator consumes ADR 0336's capabilities in order:

```text
PreparedPatch
+ LiveCodeSafePoint
+ QuiescenceProof
+ code-free snapshots
+ reverse-topology teardown
+ OldEpochZeroProof
-> PatchEngine::apply
```

Tree reset, generation advancement, empty queues, leaks, and absence of observed callbacks are not
substitutes.

### Engine apply is irreversible

The adapter reports `Committed`, `FailedBeforeCommit`, or `CommitOutcomeUnknown` only when truthful.
Every result occurs after destructive close; failure and unknown outcome require restart. Fret never
reloads snapshots into old Rust types, revives cancelled work, or claims engine rollback. Accepted
or ambiguous Patch IDs remain quarantined for the process session.

### Every accepted Rust patch rebuilds the structural epoch

There is initially no body-only fast path. A committed patch:

1. destroys all application/tip typed values and code registries before apply;
2. advances `CodeEpoch` exactly once after a known engine commit;
3. re-enters through a stable kernel-owned root ABI;
4. rebuilds Extensions, Resources, Entities, Views, handlers, Tasks, and Subscriptions;
5. invalidates epoch-local UI and renderer caches;
6. commits one complete structural frame before returning to `Running`.

No typed Entity, View, Resource value, closure, future, trait object, or user drop glue crosses the
epoch. Stable IDs and explicitly code-free data may seed reconstruction.

### State retention matrix

| State | Successful patch behavior |
| --- | --- |
| Unsaved domain data and controlled drafts | Preserve only through a versioned migratable Resource or kernel-owned data contract. |
| Window/Workspace attachment | Preserve as kernel-owned identity and rebind rebuilt Views. |
| Focus | Restore the same stable keyed target when present; otherwise use the documented fallback. |
| Selection and scroll | Restore valid code-free keyed state; otherwise clear or initialize deterministically. |
| Overlay | Close by default unless explicitly Resource-backed and still valid. |
| Hover, press, and animation | Reset. |

Snapshot/migration code cannot retain old typed values, start work, emit external effects, or access
unrelated state. Migration or first-frame failure occurs after close and requires restart.

### Supported targets and patch domain

In-process patching is initially native-only and limited to the declared application/tip artifact
closure. Kernel/runtime/UI/render/host crates, the Subsecond adapter, root ABI, workspace component
crates, build dependencies, and unknown artifacts are restart-only.

Wasm never constructs `PreparedPatch`; a successful build is atomically published and triggers the
deterministic full-runtime/page reload in ADR 0338. Data-only Resource refresh does not advance
`CodeEpoch`.

Mutable, destructor-bearing, initialized, unknown, or unsupported static/TLS storage is
restart-only. A future immutable allowlist must be sealed and proven across ELF, Mach-O, and PE;
source scanning or changed-object-only census is insufficient.

### Bounded sessions and measured value

Before close, checked-in limits apply to patch count, cumulative bytes, mapped/resident growth, and
session age. Exceeding a limit requests planned restart. Restart is the reclamation boundary; this
ADR does not claim that mapped old code is unloaded.

Subsecond becomes eligible for an explicit opt-in profile only when one commit after generic-state
deletion and destructive topology cleanup is measured with the same `Cargo.lock`, toolchain, build
profile, machine, harness, and supported edit corpus. The campaign alternates supervised restart
and in-process patch samples, records zero censored samples, and achieves both:

- save-to-first-committed-frame p50 at most 60% of supervised restart;
- save-to-first-committed-frame p95 at most 75% of supervised restart.

The same run must pass the retention matrix. Otherwise the coordinator and supervised restart path
ship while the Subsecond adapter remains unavailable. Passing this gate records eligibility only;
the profile remains absent until final packaged-graph validation and, when published, is explicit
opt-in rather than a default dependency or startup mode.

### Exact engine adapter

The Subsecond dependency is pinned to one exact release. Manifest, lockfile, audited source, adapter
protocol assumptions, and failure semantics must describe that same version. An upgrade is a
reviewed adapter change with repeated failure injection and native smoke evidence, not a permissive
semver update.

## Supersession

This ADR supersedes the patch-policy and runner-reset portions of ADRs 0105 and 0110. ADR 0336
supersedes their leak/reset lifetime assumptions, and ADR 0338 supersedes host ownership. Their
historical evidence does not authorize a direct transport-to-engine path.

## Consequences

### Positive

- Patch input is bound to the exact process and complete build closure.
- Fret owns lifetime, state, failure, and restart independently of the engine.
- Rejection, unsupported work, and poisoned post-close state are distinguishable.
- Structural rebuild permits type/layout changes without retaining old Rust values.
- The lifecycle machinery also improves Extension replacement and ordinary teardown.

### Costs

- Tooling needs private supervision IPC, object inspection, hashing, and artifact classification.
- Runtime carriers, external sources, and migrations need complete ownership evidence.
- Every accepted patch pays for structural rebuild and cache invalidation.
- Conservative static/TLS and patch-domain rules route many edits to restart.
- Subsecond may remain opt-in when it does not beat supervised restart materially.

## Rejected Alternatives

- **Apply from the transport thread and reset later:** permits old code to run during mutation.
- **Trust a Dioxus message:** it proves neither process/build authenticity nor Fret lifecycle safety.
- **Leak old UI values:** keeps old code reachable and defeats census zero.
- **Patch before snapshot and teardown:** may invalidate old layouts and drop glue before use.
- **Roll back engine apply:** no unload or image/jump-table rollback guarantee exists.
- **Preserve typed Views across epochs:** layout and vtable changes make this unsound.
- **Require Subsecond regardless of measured latency:** complexity without a developer-experience win
  is not a valid supported capability.

## Risks and Mitigations

| Risk | Mitigation |
| --- | --- |
| A candidate omits part of the code domain. | Require complete dependency/artifact closure and classify unknowns as restart-only. |
| Engine outcome is ambiguous. | Keep dispatch closed, quarantine the Patch ID, and restart. |
| State migration executes old code after apply. | Snapshot before old-epoch zero and decode only under the new epoch. |
| Repeated patches grow process memory. | Enforce count/byte/growth/age budgets before close. |
| Hotpatch is slower than restart. | Use the explicit p50/p95 gate and retain restart as the supported fallback. |

## Required Evidence

Alignment requires reproducible evidence that:

1. Private-session authentication rejects replay, wrong-session, reconnect, child-restart, and
   bare transport inputs.
2. Canonical manifest, artifact hashes, dependency closure, root ABI, and ELF/Mach-O/PE static/TLS
   fixtures reject every omission and tamper.
3. Fake-engine testing covers every state transition, pre-close rejection, post-close failure,
   timeout, race, duplicate, stale epoch, and unknown commit outcome.
4. Source policy proves one runtime coordinator and one raw engine-apply call site.
5. The shared structural coordinator recreates Resources, Extensions, Entities, handlers, work,
   and the first presented frame while satisfying the full retention matrix and old-epoch-zero
   proof for a patch. The same coordinator completes a UI-bearing Extension replacement without an
   engine call or CodeEpoch advance; absent coordinator authority, that Extension path requests
   recovery before `Closing`.
6. Session budgets force a supervised restart without entering `Closing`.
7. Exact dependency/source consistency is checked for every adapter build and upgrade.
8. A single post-deletion native campaign alternates restart and patch samples on the same source,
   lockfile, toolchain, profile, machine, and harness; it satisfies the p50/p95 thresholds with zero
   censored samples before opt-in eligibility. wasm evidence proves atomic build publication, one
   full reload, and zero in-process engine calls.
