# U15a: gallery router and asset owner imports

Date: 2026-10-31. Base: `9c2f2ac96a`.
Status: bounded direct-owner import retarget validated by 19 existing behavior tests, strict
all-target Clippy, format, layering, topology and workstream checks. This is not facade isolation.

## Changed ownership route

The existing internal gallery's five named Rust files now import router vocabulary directly
from `fret-router`, asset values directly from `fret-assets`, and bundle registration directly
from `fret-runtime::register_bundle_asset_entries`. The old facade names are direct re-exports
of those same types/functions; control flow, selectors, route policy, asset entries and behavior
assertions are unchanged. This adds no adapter, wrapper, prelude, authoring model or new owner.

The gallery manifest selects `query-integration` and `web-history` on its direct router edge.
Its existing `fret` dependency and `router`/`ui-assets` features remain because untouched Spec,
page/snippet and bootstrap consumers still use them. The old path continues selecting
`hash-routing`; this slice neither changes the selected router capability set nor establishes
an independent portable/native package profile.

`Cargo.lock` changes only the gallery package's two new direct dependency names. Workspace
metadata and a structured lockfile comparison preserve every package identity, version and
checksum. This is workspace resolution evidence, not an isolated packaged-consumer proof.

## Obsolete source-policy disposition

The removed `router_facade_surface.rs` contains only string assertions requiring the old facade
imports and rejecting direct owning-crate paths. It has no routing, history, asset, interaction or
runtime oracle. U15a explicitly permits retained internal consumers to use existing owners so
that the facade can later become vNext-only. Retiring this conflicting import-spelling policy
preserves the behavior tests and avoids replacing it with another source-string policy. Its
original bytes remain in the retained evidence and Git history.

The rest of the gallery, including legacy AppUi/View/component/menubar composition and public
teaching snippets, is unchanged. This is a prerequisite import slice, not gallery evacuation,
new public startup, facade freeze, recipe migration, U24a or U29 acceptance.

## Validation and evidence

The implementation worker performs source inspection and exact path review only. The parent
retains its original six-file source snapshot, report, unchanged original lockfile and obsolete
test. Parent formatting passes. No Rust/comment/document text is changed by formatting.

The selected existing behavior suite passes all 19 tests, covering six demo-asset bundle
registrations, three bundled/local font-asset lanes, four route codecs/query handling cases, and
six model/layout/router or workspace-tab navigation cases. The other 103 library tests are
filtered out, not executed or relabeled as passing. Strict all-target Clippy, format, layering, topology and
workstream checks also pass. No new implementation-mirroring test is introduced for this
reversible import retarget. Browser compilation, OS display execution, all gallery features and
the full gallery suite remain outside this bounded validation.

Parent review reproduces each changed Rust file exactly by substituting only the five named
owner namespaces/functions into its committed predecessor. Source-owned re-exports and the
registration function are read directly to verify the unchanged identities; this is an exact
local diff check, not a Rust name-resolution engine. The structured lockfile comparison checks
all 1,029 package identities and checksums, with only two new gallery edges. Workspace feature
resolution retains query integration, web history and hash routing; no isolated package/profile
acceptance is claimed. Seven direct source/build inputs are recorded before the behavior run.

All Cargo validation uses Rust 1.92, the existing shared repository target, one build job,
`--locked --offline` after the explicit offline metadata lock-edge resolution, and two nextest
workers. No other Cargo invocation runs concurrently. No new branch of behavior requires a
new test; the original behavior assertions remain byte-for-byte except the direct owner paths.

The archive at `evidence/u15a-gallery-owner-imports-2026-10-31/raw-validation.zip` retains the
worker source/report, original obsolete test, lockfile/feature/source comparisons, command argv,
raw streams and final seven-input custody. Its integrity companion checks every entry. The
workspace metadata is retained as resolution evidence; it is not presented as a minimal release
closure, a removed legacy dependency or a packaged authoring result.
