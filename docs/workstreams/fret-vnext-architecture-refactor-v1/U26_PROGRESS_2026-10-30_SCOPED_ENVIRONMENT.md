# U26 scoped kernel environment foundation — 2026-10-30

Status: Value and identity foundation verified; published UI migration remains open.

Subsequent implementation: [owned text tag values](U26_PROGRESS_2026-10-30_TEXT_TAG_OWNERSHIP.md)
move copying to the portable text ingress and remove the Theme-specific `RetainedTheme` wrapper.
The implementation and validation below describe commit `dbbf0b5891`; they remain the historical
foundation receipt, not a claim about the later source layout.

## Contract and implementation

`crates/fret-ui/src/environment.rs` declares `THEME` and `TEXT_FONT_STACK` using the existing
Runtime-provided Resource mechanism. Both support App, Workspace and Window scope. There is no
new provider authority or ordinary public control-plane noun. `PublishedEnvironment::capture`
resolves the nearest scoped values and retains the two exact `ResourceDependency` values,
including absence, plus the request scope. Absent Theme uses `Theme::framework_default`, and
absent font identity uses zero; neither consults or populates a legacy Application global.

Captures own an `Arc<RetainedTheme>` and a scalar font key. The private Theme payload is immutable
outside its sealed constructor. Its exhaustive retained-field classifier names owned metadata,
token maps, closed color/geometry values, TextStyle values and revision.
`theme/retention.rs` owns both construction and classification, keeping this lifecycle boundary
separate from token configuration/lookup without introducing another public surface.
The retained capture contains no observation handle, weak Runtime reference, closure, vtable or
Extension-owned typed value. Cloning a capture shares immutable Theme data; changing or removing
a provider cannot mutate an already captured value.

Independent review found that the original draft incorrectly classified TextStyle's `SmolStr`
tags as always owned: `SmolStr::new_static` and ordinary Clone preserve static addresses, including
short valid OpenType tags. `RetainedTheme::capture` now copies every feature/axis tag through the
pinned `smol_str 0.2.2` character collector, which constructs inline/heap storage without its static
string/whitespace path. The incoming Theme is not declared code-free; only the privately constructed
capture receives that classification. This avoids treating Runtime provider authority as proof of
nested allocation provenance. The regression first demonstrates the original static pointers and
then proves captured values preserve content and lose those pointers, including long tags and
long whitespace. These latter values remain accepted with their existing best-effort semantics.

`is_stale` re-resolves at the original scope and compares exact dependencies. Ordinary Resource
scope validation rejects a foreign Application or a closed/reused Window scope. A provided slot
that is removed and re-provided changes generation even if its value and revision are equal.
An absent value that is provided and removed before comparison resolves to absence again; this
is an effective-resolution check, not an event journal. Registration with the Resource graph is
still required for invalidation delivery.

## Executed verification

Source base: `4df73d24ad`, with the scoped environment change applied. Rust remains pinned at
1.92; Cargo operations were serial with an explicit test-only UI opt-level override. No timing,
GPU, heap, locality, or product-level improvement is claimed.

```text
cargo nextest run -p fret-ui --lib -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 \
  -E 'test(environment::tests::) | test(theme::tests::) | test(default_layout_globals_block_local_shell)' \
  --no-fail-fast
34 passed; 1,562 skipped.

cargo clippy -p fret-ui --lib --tests --features diagnostics -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 -- -D warnings
Passed.

cargo nextest run -p fret-ui --lib --features diagnostics -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 \
  -E 'test(environment::tests::) | test(theme::tests::) | test(default_layout_globals_block_local_shell)' \
  --no-fail-fast
34 passed; 1,571 skipped after extracting theme/retention.rs.

cargo fmt --check -p fret-ui
python3.13 tools/check_layering.py
git diff --check
Passed; layering checked 105 package roles and all declared dependency edges.
```

The nine environment tests cover fixed declaration IDs/Runtime authority, defaults without legacy globals,
two Windows in different Workspaces with nearest shadowing and reattachment, Theme and font
absence/provision/update/removal with stable old captures, equal-value slot replacement, foreign
Applications, closed/reused scope generations, and static-tag copying. The other 25 tests cover
existing Theme behavior and the unchanged default-layout fallback. The first eight environment
tests and strict lint passed before the static-tag correction; the commands above describe the
corrected tree. `smol_str` is an existing workspace dependency, added here only as a dev-dependency
to construct the exact static-tag regression. No dependency version was upgraded. Source review
and integration limitations are kept distinct from executed tests.

An independent read-only follow-up accepted the corrected constructor/proof and found no remaining
must-fix issue in this bounded capture scope. The reviewer checked the pinned character collector,
all current Theme/TextStyle pointer-bearing fields, the regression, and the documented limits.
It did not rerun the tests or prove dynamic-module unload. The proof relies on private construction
and the current nested types; a future `smol_str` or payload-type change requires renewed review.

The system `python3` could not import `tomllib`; re-running the unchanged layering checker with
the installed Python 3.13 passed. No checker logic or repository dependency was changed for it.

## Required next cutover

Published UI still reads the old Theme/font globals. This change alone does not make a laid-out
product code-free, subscribe a View/publication to either Resource, change cache identity, or
admit a preserved shell. It deliberately leaves the existing conservative admission intact.

The next coherent slice must carry one capture through authoring and the published phases,
register applicable dependencies through the existing Resource graph, reject stale generations,
and update text/layout/prepaint/paint cache validation. Equal Theme revisions or numeric font
keys from different Resource generations must not authorize stale cache reuse. Prove two-Window
isolation, provider churn, retryable invalidation, exact close, and retained-UI Extension departure
before removing the legacy observations. Re-run the original structural workload only after that
ownership change; shell eligibility and physical work locality remain separate gates.
