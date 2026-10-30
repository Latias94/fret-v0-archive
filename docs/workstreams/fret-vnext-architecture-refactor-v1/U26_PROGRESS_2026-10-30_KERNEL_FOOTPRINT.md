# U26 cold legacy-kernel storage — 2026-10-30

Status: Type-layout reduction, behavior regressions and clean-source heap follow-up verified.

The [scoped structural profile](U26_PROGRESS_2026-10-30_SCOPED_CPU_SCALING.md) identifies a
`NodeKernel::element` allocation record averaging 3,608 bytes per event. Exact type-layout inspection
on the pinned aarch64-apple-darwin Rust 1.92 test build confirms that ordinary `ElementKernelState`
contains 2,640 bytes of inline optional legacy input/area/resizable bindings. A Stack or Spacer pays
that footprint even though its ordinary published path never constructs one of those bindings.

## Bounded representation change

`KernelLocalState` now owns three independent `Option<Box<T>>` fields. Each real retained control
allocates its own binding on first use through the existing accessor. Default construction
allocates none of these boxes. Separate fields preserve the current behavior across kind/model
changes; this change does not assume that only one legacy binding can ever have existed.

The exact retained-field destructuring and all three absence checks remain. A present legacy
model-bound value still makes the kernel incomplete and ineligible for detached row transfer.
Resource cleanup still visits the same text/input/area/panel objects through the enclosing kernel;
the boxes add no callback, reference-sharing policy, new public surface or second release owner.
Platform text query/mutation uses explicit `as_deref`/`as_deref_mut` to borrow the same bindings.

Observed inline sizes, in bytes:

| Type | Before | After |
| --- | ---: | ---: |
| `ElementKernelState` | 3,608 | 992 |
| `KernelLocalState` | 2,640 | 24 |
| `KernelPhaseProducts` | 952 | 952 |
| `TextCache` | 328 | 328 |
| `BoundTextInput` | 1,288 | 1,288 |
| `BoundTextArea` | 1,112 | 1,112 |
| `BoundResizablePanelGroup` | 240 | 240 |
| `ResourceDependency` | 72 | 72 |
| `EnvironmentCacheKey` | 144 | 144 |

The ordinary kernel's inline body shrinks by 2,616 bytes, approximately 72.5%. This is not a process
heap, frame-time or total-publication reduction: legacy controls pay their box allocation, common
phase caches remain, and Resource dependency keys still have a 144-byte representation. The exact
sizes are build/target observations, not a Rust ABI promise. A 64-bit regression gate limits the
ordinary kernel's inline footprint to 1 KiB; a separately ignored test reports the owner type sizes
without making layout assumptions part of the public API.

## Verification

The ignored `retained_kernel_type_layout_evidence` was executed before and after the change with
the same pinned toolchain and test UI opt-level override. Its relevant output was:

```text
before: element_kernel=3608 local_state=2640 phase_products=952 text_cache=328 bound_input=1288 bound_area=1112 bound_resize=240 resource_dependency=72 environment_key=144
after:  element_kernel=992 local_state=24 phase_products=952 text_cache=328 bound_input=1288 bound_area=1112 bound_resize=240 resource_dependency=72 environment_key=144
```

```text
cargo nextest run -p fret-ui --lib -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 --run-ignored only \
  -E 'test(retained_kernel_type_layout_evidence)' --no-capture
One test passed before and after. These are type-size observations only.

cargo nextest run -p fret-ui --lib --features diagnostics -j 1 \
  --config profile.test.package.fret-ui.opt-level=0 \
  -E 'not test(tree::tests::stack_safety::)' --no-fail-fast
1,613 passed; three previously-passing stack tests and the manual layout test skipped.

cargo nextest run -p fret -p fret-host-winit -p fret-vnext-render-probe \
  --no-default-features -j 1 --config profile.test.package.fret-ui.opt-level=0 \
  --no-fail-fast
184 passed across 23 binaries; one manual scaling test skipped.
```

These suites cover the existing legacy text input/area, accessibility, command, platform text,
resource release and recursive retention behavior together with the current facade and injected
native lifecycle. Opt-in display smokes in the ordinary host suite are not actual-GPU evidence.
Strict owner lint, format and layering are checked before commit. No dependency version or
toolchain upgrade is part of this representation change.

## Clean-source heap follow-up

The subsequent run at `befb818374c6c885b40a4dfa40ae0f9852782713` repeats the unchanged version 2
ignored scaling workload with the same toolchain, lock, heap feature, serial build and test UI
override. Source is recorded clean before and unchanged after execution. All three close/final-exit
assertions pass. The [immutable bundle](evidence/u26-kernel-footprint-2026-10-30/README.md) contains
raw output, commands, source/configuration, executable hashes, the standard heap profile and a
comparison against the prior `c32c191ab0` bundle; the earlier evidence is unchanged.

| Requested rows | Before cycle allocated bytes | After cycle allocated bytes | Allocation blocks, unchanged |
| ---: | ---: | ---: | ---: |
| 100 | 58,505,339 | 53,173,931 | 50,015 |
| 1,000 | 534,763,586 | 482,344,178 | 454,042 |
| 10,000 | 6,361,220,288 | 5,837,920,880 | 4,487,046 |

Across the complete profile, cumulative allocated bytes fall from 6,954,489,213 to 6,373,438,989,
a 581,050,224-byte difference. The five matched `NodeKernel::element` allocation-stack records
contain the same 222,114 allocation events on each side, now 992 instead of 3,608 bytes each.
Their aggregate payload difference equals the whole-profile cumulative byte reduction. This is
bounded attribution for this non-legacy-control workload; it does not estimate a legacy editor's
extra box usage or replace an owner memory census.

Observed profile-wide peak live bytes fall from 843,746,075 to 634,977,083, approximately 24.7%.
Each is the exact global peak within its own complete three-cycle run, not a sum of stack maxima
or an independent 10,000-row steady-state peak. The after-cycle live byte sequence remains
17,181 / 24,629 / 32,077, and the local update's root/child authoring, construction, node-work and
named inventory counts all match the baseline. Preserved records still clone/remount, and phase
inventories still traverse the full product. No frame-time improvement follows from these
heap-profile timings. Native/GPU allocations and RSS are outside the measurement.

U27 shared products, repeated inventory elimination and U28/U18a scene execution remain separate
work; boxed cold locals do not satisfy those contracts.
