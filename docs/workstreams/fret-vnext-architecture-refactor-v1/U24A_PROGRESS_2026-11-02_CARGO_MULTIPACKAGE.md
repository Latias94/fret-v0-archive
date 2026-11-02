# U24a: Cargo-native producer closure experiment

Date: 2026-11-02. Clean producer: `19cc6ac6a6a51065227b5609426e79d7385c419c`.
Status: all eighteen original Cargo archives pass package verification. Complete transport fails
at HTTPS index acquisition, including one bounded retry through the user-designated local proxy.
No registry consumer runs and no public root or U24a journey is admitted. U15a/U15b/U24a/U29 remain open.

The earlier single-package offline failure on inactive optional `fret-authoring` remains in the
[docking evidence](evidence/u15a-docking-contract-2026-11-02/README.md). This follow-on tests a
different, prospectively fixed input set: Cargo1.92's native multiple-package preparation, with
verification enabled and original manifests, dependency edges, archive names and versions.
It does not use a custom temporary resolver/index, `--no-verify`, nightly, lock rewriting or
optional-edge deletion. Cargo's own temporary registry is part of its native implementation.

The executed command is:

```text
cargo +1.92 package --locked --offline --no-default-features \
  --features fret-docking/extension-contract \
  -p fret-assets -p fret-core -p fret-i18n -p fret-diag-protocol \
  -p fret-dnd -p fret-fonts -p fret-perf -p fret-ui-headless \
  -p fret-mechanism-harness -p fret-runtime -p fret-executor \
  -p fret-text-nav -p fret-window-style-profiles -p fret-ui \
  -p fret-query -p fret-selector -p fret-authoring -p fret-docking
```

Cargo exits0 after verifying all eighteen packages, including UI, authoring and docking. Their
original `.crate` bytes, normalized manifests and separate embedded locks are frozen with hashes.
This proves maintainer producer packageability on that exact source, not test execution, native
OS behavior, arbitrary feature combinations, publication or consumer authoring.

## Producer inputs and the selected transport lock

The eighteen manifest-derived producer inputs are not a new release ledger. Docking's actual
embedded Cargo lock contains89 package identities:13 Fret and76 third-party packages. It does
not contain every producer input. The transport attempt supplies exactly those thirteen original
Fret archives and that byte-identical embedded lock. The other five producer archives remain
separate; no lock union or fabricated dependency is used to force them into this mirror.

The [plan's producer boundary](../../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
and ADR0338 distinguish early pre-publication preparation from the compiled normal/build profile.
Inactive migration support may be an explicit producer archive input, but receives neither root
nor final-cohort admission. Every package needed at the selected archive/lock boundary still
needs a real archive and index entry in the designated source. A UI-free compiled Extension must
exclude the forbidden graph and actual Model source module independently. Final U24b/U17 require
all journey-backed roots and their complete coherent support closure without deferred or `0.1` Fret
packages; renaming an old dependency as support cannot satisfy that obligation.

## Retained transport stops

The existing transport helper first fails1 on an HTTPS handshake timeout after retaining four
plain crates.io index documents. A single retry uses the explicitly recorded local proxy at
`http://127.0.0.1:10809`, a new output directory, unchanged locks and archives, and no backoff.
It fails1 with the same handshake timeout after twenty documents. Both partial directories and
original stderr are retained; neither has a preparation receipt. These observations concern
this machine's network acquisition, not remote package existence or Cargo resolution failure.

No incomplete mirror is passed to a consumer, no unsupported snapshot/receipt is invented, and
the earlier successful support-package transport control is not repeated. The next transport
execution needs complete authenticated index acquisition, then actual isolated consumption of
the descriptor profile. Full TestApp/native/third-party Extension, evaluator/cold-author,
supervised restart and the early root ledger remain additional requirements.

All producer work uses pinned Rust1.92, one Cargo job, the existing target and disabled incremental
compilation. The source lock and all producer archive inputs are preserved. Separate native OS
surface failures observed later in this session use different frozen binaries/protocols and do
not change this producer result. Evidence and final bounded contract review are linked from the
[archive receipt](evidence/u24a-cargo-multipackage-2026-11-02/README.md).
