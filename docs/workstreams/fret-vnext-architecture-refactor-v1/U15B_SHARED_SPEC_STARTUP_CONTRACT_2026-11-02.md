# U15b: shared typed application intake

Date: 2026-11-02. Source base: `ceb217f9a828f7fc7f3f937f08a59ae76301d0aa`.
Scope: one private actual Spec preparation, used by TestApp and native owner-composition evidence.
This is an implementation of ADR0338's existing single startup sequence, not a new author API.

## Required outcomes

1. One caller-created `ApplicationLifecycleBootstrap<P>` consumes the actual `Spec<F>`. It installs
   the App Resource/Extension batch before attaching the singleton UI authority and invoking the
   original bounded root factory once. No new Application, executor, default policy or root trait.
2. Successful preparation owns that exact lifecycle, concrete `W` and validated ordered keys.
   It creates no Window scope, root Entity or target before the existing static intake. TestApp
   retains its original executor/observations and later target/publication code.
3. Reversible startup failure returns the original Spec or complete concrete Window family.
   Recovery returns only authenticated unowned values, preserving absent positions and the original
   factory/Extension custody. Every failure transfers the same exact consuming final-exit owner.
   Adapter error conversion cannot rebuild/drop that owner or relabel committed work as rollback.
4. Root-factory panic follows the existing caught-payload retention and final-exit behavior. User
   code and destructors do not run under a framework borrow. No extra Debug/Clone bounds.
5. Native composition uses the same preparation with `NativeLifecyclePort`, then the existing
   root-neutral initial family owner and its authentic opaque-target barrier. Actual accepted
   per-target bounds, distinct Resource scopes and concrete root types enter one runtime/UI batch.
   Publication, per-member receipt, close/ack/root destruction and consuming exit remain distinct.
6. Duplicate keys reject before any native target is created and return the exact two different
   roots unchanged. Existing Resource/Extension rejection/recovery/factory and public behavior
   regressions remain the oracle. No public raw runtime, authority, host, renderer, owner/epoch,
   Effect or target value becomes available to ordinary code.

## Evidence and admission limits

Native targets in this slice are CPU-only opaque sentinels, never a retained OS Window. Backend
render/present/release calls are observed contract operations, not GPU/scanout proof. Source
preparation and a composed native fixture do not supply the public `Spec` run operation, execution
ports/defaults, live event-loop wake/deadline services, supervised handoff or packaged cold authors.
All one-to-eight public initial family syntax remains unchanged; two distinct concrete roots
exercise the native crossing without claiming complete eight-root native OS acceptance.

Native host/render are target-scoped dev dependencies only. The native owner precisely exports
the three toolkit data types already appearing in its public signatures; no composition crate
imports that toolkit directly. The standalone normal consumer
must still select no old application package and no host from those dev-only edges. Cargo owns
any lock refresh; no surviving dependency version/source/checksum changes. Full U15a kit/Model
and default desktop isolation remain prerequisites of complete U15b/U24a acceptance.

Run existing source public/minimal/default tests, new native-composition cases, standalone compiler
harness and all-target strict lint. Keep every initial failure, reviewed source identity and raw
command. This unit does not compare release costs, accept early U29 or relax a remaining gate.
