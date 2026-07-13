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

Decision owner: patch-candidate authenticity, the runtime live-code transaction, native patch
policy, irreversible engine apply, state restoration, and restart classification.

## Context

Fret's current development hotpatch path is a runner-owned integration. A transport thread accepts a
Dioxus/Subsecond message, may invoke `subsecond::apply_patch` directly, and then asks the application
driver to reset UI state. Parts of the current reset path avoid old destructors by leaking values.
Build ID filtering and dispatcher generations reduce accidental reuse, but they do not establish any
of the following:

- that the message was produced for this exact process, target, dependency graph, and code epoch;
- that the patch changes only the supported application/tip domain;
- that root ABI, static storage, TLS, and engine payloads are compatible;
- that all old user code, futures, typed values, vtables, and drop glue have quiesced;
- that an engine error can restore the old image after a patch call begins.

Subsecond is a patch engine, not a transaction manager. The pinned Dioxus source shows image and jump
table application, but it does not provide Fret's safe point, ownership census, Resource migration,
rollback, or supervised recovery contracts. Fret must own those semantics and inject the engine
behind them.

This ADR consumes the engine-independent ownership, safe-point, quiescence, teardown, and
`OldEpochZeroProof` primitives defined by ADR 0336. It does not redefine them. ADR 0338 owns target
hosts and supervision ports. ADR 0335 owns Extension staging and contribution visibility.

This ADR freezes a target contract. It does not claim that the current runner or Subsecond path
implements it. Implementation evidence is tracked separately in `IMPLEMENTATION_ALIGNMENT.md`.

## Decision

### 1. Make published `fretboard` the sole authoritative manifest producer

Only the published `fretboard` tool may produce a patch candidate that can enter Fret's validation
pipeline. Dioxus messages, filesystem markers, websocket frames, dynamic-library paths, and raw
jump tables are inputs to that producer; none is a prepared patch.

`fretboard` launches and supervises the native child. Before user code starts, the supervisor and
child establish a private inherited IPC channel and an authenticated session. The channel must not
be discoverable from a public listening endpoint. Session credentials are random, process-scoped,
single-session values inherited through an OS capability such as a pipe or equivalent protected
handle. Environment variables may identify an inherited descriptor, but cannot themselves be the
authentication secret.

Every candidate carries a monotonically unique `PatchId`, producer-session identity, sequence, and
freshness data. Replay, duplicate, wrong-session, and post-restart candidates are rejected before
the runtime closes user dispatch.

### 2. Bind every candidate to complete artifact evidence

The versioned manifest binds, at minimum:

```text
Manifest schema and producer version
PatchId and authenticated producer session
Base CodeEpoch and expected next epoch
Build identity, target triple, profile, compiler, and relevant codegen settings
Complete declared patch-domain crate/artifact set
Dependency graph digest and exact package/source identities
Stable kernel root-entry ABI fingerprint
Object format and architecture
Static and TLS census for the whole patch domain
Application artifact hashes
Patch payload and jump-table/image hashes
Engine adapter protocol and exact engine version
Session-budget estimates and producer timestamp/sequence
```

The patch domain is a complete closure, not a list of files the producer happened to notice. The
producer classifies every linked artifact as kernel, supported application/tip domain, dependency,
or unknown. An unknown or omitted artifact makes the candidate restart-only.

Hashes cover both the manifest's canonical encoding and each referenced artifact/payload. The
runtime rechecks sizes and hashes from bytes received through the authenticated session. A path or
producer assertion is not evidence that the runtime may trust.

### 3. Let only the runtime construct `PreparedPatch`

`PreparedPatch` is runtime-private and non-forgeable outside `fret-runtime`. It can be constructed
only after the main-thread runtime validator:

- authenticates the producer session and candidate sequence;
- confirms the current build, target, and `CodeEpoch`;
- revalidates all manifest and payload hashes;
- proves the complete patch domain and dependency digest;
- validates the root ABI and static/TLS classification;
- checks native target support and session budgets;
- records one deterministic reject or restart reason for every failure.

Transport and host code may carry code-free candidate bytes and wake the runtime. The host cannot
parse those bytes into trusted state, construct `PreparedPatch`, choose a patch result, or invoke a
patch engine.

### 4. Use one coordinator and one engine-apply callsite

One runtime-owned coordinator on the UI/main runtime thread serializes all live-code transactions.
At most one candidate may be prepared or committed at a time. Later candidates remain queued as
untrusted bytes and are revalidated against the epoch current when they reach the coordinator.

The coordinator owns the only repository path that may call the injected `PatchEngine`. The
Subsecond adapter implements that port and contains the only raw `subsecond::apply_patch` callsite.
Hosts, transports, Views, Extensions, and developer tooling cannot bypass the coordinator.

The coordinator emits exactly one terminal outcome for each candidate:

- `Rejected(reason)`: malformed, stale, duplicate, unauthenticated, or wrong-build input. The old
  epoch remains `Running` and user work was never closed.
- `RestartRequired(reason)`: a valid candidate or an in-progress transaction cannot be applied
  safely in process. The supervisor performs a controlled restart.
- `Committed { old_epoch, new_epoch, patch_id }`: apply, reinstall, restoration, and the first full
  structural frame all completed.

`Rejected` and `RestartRequired` are not aliases. Rejection says the input was never accepted as a
transaction. Restart says the input was valid enough to expose an unsupported or poisoned process
state.

### 5. Freeze the transaction state machine

The successful state sequence is:

```text
Running
-> Prepared
-> Closing
-> Quiescent
-> Snapshotted
-> OldEpochZero
-> Applied
-> Installing
-> Running
```

The transitions mean:

- `Prepared`: a private `PreparedPatch` exists, but no destructive lifecycle action has begun.
- `Closing`: the coordinator consumed ADR 0336's `LiveCodeSafePoint`, closed all patch-domain entry
  gates, and began destructive teardown.
- `Quiescent`: cancellation and external-source fencing produced acknowledged quiescence.
- `Snapshotted`: eligible Resource and code-free interaction state was captured.
- `OldEpochZero`: reverse teardown completed and ADR 0336 issued `OldEpochZeroProof`.
- `Applied`: the engine returned its explicit commit outcome after the single irreversible call.
- `Installing`: the new epoch is reconstructing descriptors, Extensions, Resources, Entities, and
  the first structural frame.

Before `Closing`, a malformed candidate is `Rejected`; a valid unsupported candidate becomes
`RestartRequired` while the old epoch may continue until supervision begins. After entering
`Closing`, no failure may return to the old `Running` epoch. Timeout, quiescence failure, snapshot
failure, drop panic, false census, engine error or unknown outcome, install failure, migration
failure, and first-render failure all keep user dispatch closed and request supervised restart.

### 6. Reuse ADR 0336's safe point and census without weakening them

The coordinator cannot synthesize safety from a tree reset, dispatcher generation, empty queue, or
absence of observed callbacks. It must consume ADR 0336 capabilities in order:

```text
PreparedPatch
+ LiveCodeSafePoint
+ QuiescenceProof
+ code-free snapshots
+ reverse-topology teardown
+ OldEpochZeroProof
-> PatchEngine::apply(...)
```

The safe point proves that UI dispatch and frame-local leases are settled. Quiescence proves that
owned work and external registrations acknowledged closure. Old-epoch zero proves that every
registered carrier category reached zero. These are distinct single-use capabilities.

### 7. Treat engine apply as irreversible

Subsecond cannot unload old mapped images, undo jump-table mutation, or reconstruct values already
dropped by Fret. `PatchEngine::apply` is therefore the second point of no return, after owner
`Closing` has already made the old live graph destructive.

The engine result distinguishes `Committed`, `FailedBeforeCommit`, and `CommitOutcomeUnknown` when
the adapter can do so truthfully. All three occur after `Closing`; failure and unknown outcome both
request restart. No code path reloads old snapshots into old Rust types, revives cancelled work, or
reports rollback.

Accepted and failed patch IDs are quarantined for the process session so a duplicate payload cannot
be retried against an ambiguous image.

### 8. Rebuild the complete structural epoch for every accepted Rust patch

The initial contract has no body-only fast path. Every committed patch:

1. destroys all application/tip-domain typed values and code registries before apply;
2. advances `CodeEpoch` exactly once after the engine commit is known;
3. re-enters through a stable kernel-owned root ABI;
4. rebuilds Extension descriptors, Resources, Entities, Views, handlers, Tasks, and Subscriptions;
5. invalidates epoch-local UI and renderer caches;
6. commits one complete structural rerender before returning to `Running`.

No typed `Entity`, View, Resource value, closure, future, trait object, or user drop glue crosses the
epoch. Stable IDs and code-free bytes/data may be used to reconstruct new typed values.

### 9. Make state retention explicit and bounded

The required structural-rebuild matrix is:

| State | Successful patch behavior |
| --- | --- |
| Unsaved domain data | Preserve only through a versioned migratable Resource or kernel-owned data contract. |
| Controlled drafts | Preserve only when represented by an explicitly migratable Resource schema. |
| Window/Workspace attachment | Preserve as kernel-owned scope/target identity and rebind rebuilt Views. |
| Focus | Restore to the same stable keyed target when present; otherwise apply the documented fallback. |
| Selection | Restore code-free stable selection data when its target/schema remains valid; otherwise clear deterministically. |
| Scroll | Restore code-free offsets/anchors when the keyed target reappears; otherwise use the target's initial position. |
| Overlay | Close by default; restore only when open state is explicitly Resource-backed and still valid. |
| Hover, press, animation | Reset. |

Snapshot or migration code cannot retain old typed values, spawn work, publish external effects, or
access unrelated application state. A migration or first-frame failure is post-`Closing` and
requires restart.

### 10. Limit in-process patching to native application/tip artifacts

Initial in-process patching is available only on supported native targets and only when all changed
artifacts are inside the declared application/tip patch domain. Runtime, UI, renderers, hosts,
Subsecond adapter, kernel root ABI, workspace component crates, build dependencies, and unknown
artifacts are restart-only.

Wasm never constructs an in-process `PreparedPatch`. A successful Rust/wasm build is published and
then triggers the deterministic full-runtime/page reload owned by ADR 0338. Data-only Resource
refresh remains a separate path and does not increment `CodeEpoch`.

### 11. Treat static and TLS uncertainty as restart-only

The manifest producer performs object-format-specific static and TLS census over every patch-domain
artifact, including unchanged artifacts. Mutable storage, destructor-bearing storage, runtime
initializers whose lifetime cannot be reconstructed, and any unknown or unsupported record are
restart-only.

An allowlist may eventually admit proven immutable, destructor-free storage. It must be sealed by
the adapter/runtime implementation and covered by ELF, Mach-O, and PE fixtures. Source scanning,
symbol-name heuristics alone, and a census limited to changed object files are insufficient.

### 12. Bound each native patch session

The runtime and supervisor record patch count, cumulative candidate bytes, mapped-image or resident
growth estimate, session age, last successful epoch, quarantined patch IDs, and restart reasons.
Checked-in count, bytes, growth, and age budgets are evaluated before `Closing`. Exceeding a budget
requests a planned restart before another engine call.

Budgets are safety and operability controls, not claims that Subsecond reclaims old code. Restart is
the only reclamation boundary in the initial design.

### 13. Gate Subsecond activation on measured value

The public supervised rebuild/restart loop is always the correctness fallback. In-process
Subsecond is enabled by default only when repeated same-machine measurements over the supported
edit corpus achieve both:

- save-to-first-committed-frame p50 at most 60% of supervised restart;
- save-to-first-committed-frame p95 at most 75% of supervised restart.

The same run must also pass the state-retention matrix above. If either latency or retention gate
fails, vNext V1 is not blocked: the coordinator, manifest validation, and supervised restart path
ship, while the Subsecond composition remains disabled by default.

### 14. Pin and audit the engine adapter exactly

The current repository manifests request `subsecond = "0.7.2"`, Cargo resolves `0.7.3`, and the
pinned Dioxus reference SHA records workspace version `0.8.0-alpha.0`. Those three identifiers do
not describe one audited implementation.

Before the adapter is accepted, it must:

- use an exact `=x.y.z` Subsecond requirement;
- verify that `Cargo.lock`, adapter protocol assumptions, and inspected crate source describe that
  exact release;
- keep the Dioxus SHA as upstream constraint evidence without pretending its alpha source is the
  crates.io release;
- fail a consistency gate when the manifest, lockfile, audited source, or adapter expectation
  drifts.

An engine upgrade is a reviewed adapter change with repeated failure-injection and native smoke
evidence, not a permissive semver update.

## Supersession

This ADR supersedes the patch-policy and runner-reset portions of ADRs 0105 and 0110. ADR 0336 also
supersedes their old leak/reset and code-lifetime assumptions, while ADR 0338 supersedes their host
and crate ownership. Historical evidence in those ADRs remains useful, but their direct transport
to apply/reset path is not an active vNext contract.

## Consequences

### Positive

- Patch input is bound to the running process and complete build artifacts rather than trusted by
  transport origin.
- Fret owns state, lifetime, failure, and restart semantics independently of the patch engine.
- Rejection, unsupported work, and poisoned post-close state have distinct observable outcomes.
- Structural rebuilding permits application type and layout changes without retaining old Rust
  values.
- The same ownership machinery improves Extension replacement and ordinary teardown even when
  Subsecond is disabled.

### Costs

- Public tooling needs object-format inspection, private supervision IPC, and artifact hashing.
- Runtime code carriers, Tasks, external sources, and migrations need complete ownership evidence.
- Every accepted patch pays for structural rebuild and cache invalidation.
- Static/TLS conservatism and the application-only domain route many edits to restart.
- Subsecond may remain off by default if it does not materially beat the supervised loop.

## Rejected Alternatives

- **Apply on the websocket worker and reset later:** user code can run while an old frame, future,
  or destructor is still active.
- **Treat a Dioxus message as trusted:** it does not authenticate this process or prove Fret's build
  domain and lifetime constraints.
- **Leak old UI values:** leaking keeps old code reachable and defeats census zero.
- **Patch first, then snapshot:** old layouts and drop glue may already be invalid after apply.
- **Roll back after apply:** Subsecond provides no unload or image/jump-table rollback guarantee.
- **Preserve typed Views across epochs:** type layout and vtable changes make that contract unsound.
- **Patch workspace dependencies initially:** it expands the root ABI and static/TLS problem before
  the application-domain model is proven.
- **Report wasm reload as hotpatch:** page/runtime reload is useful but is not an in-process
  transaction.
- **Require Subsecond for vNext completion regardless of latency:** a slower, more complex default
  would not improve the developer experience.

## Required Evidence and Gates

Implementation remains `Not implemented` until all of these pass:

- private producer-session authentication, replay, wrong-session, reconnect, and child-restart
  tests;
- canonical-manifest and artifact/payload tamper tests;
- Mach-O, ELF, and PE fixtures for complete dependency, root ABI, and static/TLS classification;
- negative cases for bare Dioxus input, unknown object formats, missing artifacts, dependency drift,
  ABI drift, mutable/destructor-bearing storage, and unverifiable engine payloads;
- exhaustive fake-engine transitions for reject, restart-only, every post-`Closing` failure, race,
  timeout, duplicate, stale epoch, and unknown commit outcome;
- a source gate proving one coordinator and one raw engine-apply callsite;
- structural rebuild tests for Resources, Extensions, Entities, handlers, work, first frame, and the
  full retention matrix;
- session count/bytes/age/growth budget tests and supervisor forced-termination evidence;
- exact Subsecond manifest/lock/source consistency checking;
- repeated native application/tip patch smoke and comparative p50/p95 diagnostics;
- wasm build/publication/full-reload evidence proving zero in-process engine calls.

## Reference Evidence

- Runtime ownership and safe-point contract: ADR 0336
- Extension lifecycle: ADR 0335
- Host and supervision boundary: ADR 0338
- Current runner hotpatch path: `crates/fret-launch/src/runner/desktop/runner/hotpatch.rs`
- Current reset integration: `crates/fret-launch/src/runner/desktop/runner/mod.rs`
- Current Subsecond requirements: `crates/fret-launch/Cargo.toml` and
  `ecosystem/fret-bootstrap/Cargo.toml`
- Current resolved version: `Cargo.lock`
- Pinned Subsecond engine source: `repo-ref/dioxus/packages/subsecond/subsecond/src/lib.rs`
- Pinned build/devserver vocabulary: `repo-ref/dioxus/packages/devtools-types/src/lib.rs` and
  `repo-ref/dioxus/packages/cli/src/serve/runner.rs`
- Pinned SHA policy: `docs/repo-ref.md`
