# Fret

<p align="center">
  <img src="assets/fret-icon.svg" width="128" height="128" alt="Fret icon" />
</p>

> [!WARNING]
> Fret is experimental and under a source-breaking architecture replacement. Current `main` is
> not a supported application-authoring release. Most code, tests, and documentation were produced
> with AI assistance and have not received complete human review.

Fret is a GPU-first Rust UI framework aimed first at editor-grade desktop workbenches: strict
lifecycle ownership, multi-window and docking workflows, rich text and input, layered rendering,
and diagnostics that make interaction behavior inspectable.

The repository contains substantial characterized mechanisms, but the framework product is not yet
coherent enough for external adoption. General-purpose application UI is a hypothesis to earn after
the editor-grade kernel, host composition, release graph, and independent consumer are proven.

## vNext

Fret is replacing its 0.1 authoring, state, extension, host, launch, and aggregate-crate models. The
accepted control plane is limited to twelve public nouns:

- `Entity`, `View`, `ViewCx`, `UpdateCx`
- `RenderOnce`, `ComponentCx`, `IntoElement`
- `Resource`, `Extension`, `ExtensionPoint`
- `Task`, `Subscription`

The target contracts are owned by ADRs 0334-0345. Acceptance freezes a target; it does not imply
that the implementation is complete. The current status is recorded in the
[implementation alignment](./docs/adr/IMPLEMENTATION_ALIGNMENT.md).

There is intentionally no copyable application quick start on this branch. The old 0.1 examples
remain internal migration and behavior probes, not a parallel public API. U22 will publish one
compile-checked native/web onboarding path only after the facade, hosts, and scaffold agree.

- [Strategy](./STRATEGY.md)
- [vNext architecture plan](./docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)
- [Active execution lane](./docs/workstreams/fret-vnext-architecture-refactor-v1/)
- [ADR index](./docs/adr/README.md)
- [Architecture](./docs/architecture.md)

## What Exists Today

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="screenshots/table.png" alt="Fret data table screenshot" />
      <p><strong>Data-heavy UI</strong><br />Virtualized and interactive workbench surfaces are behavior and performance evidence.</p>
    </td>
    <td width="50%" valign="top">
      <img src="screenshots/dialog_open.png" alt="Fret dialog screenshot" />
      <p><strong>Interaction mechanisms</strong><br />Focus, overlays, semantics, and input behavior are covered independently of the public API migration.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="screenshots/text_mixed_script_fallback.png" alt="Fret mixed-script text screenshot" />
      <p><strong>Text system</strong><br />Shaping, fallback, input, IME, and accessibility mechanisms are preserved through the refactor.</p>
    </td>
    <td width="50%" valign="top">
      <img src="screenshots/todo_demo.png" alt="Fret legacy todo demo screenshot" />
      <p><strong>Migration probe</strong><br />Existing apps remain regression harnesses until they move to the sole vNext authoring model.</p>
    </td>
  </tr>
</table>

## Architecture Direction

- Typed `Entity<V: View>` owns persistent state and identity.
- Stateless `RenderOnce` and stateful `View` lower through one `IntoElement` contract.
- Capability-specific contexts replace broad mutable application access during rendering.
- Scoped `Resource` values own ambient services and invalidation.
- Transactional `Extension` installation owns global contributions and teardown.
- Window publication is atomic and retained products must not keep patch-domain code alive.
- Native and web hosts compose backend-neutral render ownership; renderers own GPU details.
- Supervised restart is the baseline live-code guarantee. Stronger Subsecond behavior remains
  conditional on explicit safe-point evidence.

The project preserves characterized layout, input, focus, text, semantics, compositing, and docking outcomes while permitting breaking changes to their implementation. The next work measures actual-host frame cost, replaces expensive Window publication/validation, and proves ordinary mixed-content rendering before broad migration. In-process patching is deferred beyond V1; supervised restart and browser full reload remain the supported target.

## Repository

- `crates/`: framework mechanisms, runtime, platform, render, and host owners.
- `ecosystem/`: components and application-layer packages under migration.
- `apps/`: behavior, diagnostics, and product-validation harnesses.
- `docs/adr/`: hard-to-change contracts.
- `repo-ref/`: pinned upstream references; never runtime dependencies.

Contributors should start at the [documentation index](./docs/README.md) and
[golden architecture](./docs/golden-architecture.md). Useful focused checks include:

```bash
cargo nextest run -p fret-runtime -p fret-ui
python3 tools/check_layering.py
python3 tools/check_vnext_topology.py
```

The workspace uses Rust 1.92 and the Rust 2024 edition. The development toolchain is pinned in
`rust-toolchain.toml`.

## References

- [Zed](https://github.com/zed-industries/zed)
- [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui)
- [UI behavior reference stack](./docs/reference-stack-ui-behavior.md)

## License

Licensed under either the MIT License (`LICENSE-MIT`) or Apache License, Version 2.0
(`LICENSE-APACHE`).
