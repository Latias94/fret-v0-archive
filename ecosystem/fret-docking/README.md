# `fret-docking`

Docking Extension metadata and the temporary pre-vNext docking runtime.

Use `default-features = false, features = ["extension-contract"]` for
`fret_docking::extension::{PanelDescriptor, PANELS}`. The host declares the point once through its
existing Extension builder; providers contribute owned titles using provider-local keys. A View
observes the point through its normal synchronous ExtensionPoint lowering. This profile compiles
without docking UI, host or renderer dependencies. It does not provide panel content or a docking
surface. Runtime's default-off legacy Model owner is not selected by this profile; the standalone
gate checks both features and actual compiler import rejection. Optional legacy dependencies still
remain in archive metadata, so U15a/U24a package and independent journey gates remain open.

Retained old consumers explicitly select `legacy-runtime` (and `imui` where needed). U21 replaces
that implementation and deletes the feature. Default features select neither profile; the unused
`ui` feature is removed. The isolated source gate is `python3 tools/test_vnext_docking_contract.py`
from the repository root, also run by the existing portable consumption-profile gate.

This crate follows ADR 0075 (“Docking Layering, B route”):

- Dock graph, ops, and persistence are stable contracts in `crates/fret-core`.
- `crates/fret-ui` stays mechanism-only (routing, hit-test, overlays, performance substrate).
- Docking UI/policy lives in this crate (`ecosystem/fret-docking`).

Key docs:

- Dock ops + persistence: [`docs/adr/0013-docking-ops-and-persistence.md`](../../docs/adr/0013-docking-ops-and-persistence.md)
- Docking layering: [`docs/adr/0075-docking-layering-b-route-and-retained-bridge.md`](../../docs/adr/0075-docking-layering-b-route-and-retained-bridge.md)
- Interaction arbitration: [`docs/adr/0072-docking-interaction-arbitration-matrix.md`](../../docs/adr/0072-docking-interaction-arbitration-matrix.md)
- Multi-window degradation: [`docs/adr/0083-multi-window-degradation-policy.md`](../../docs/adr/0083-multi-window-degradation-policy.md)
- Behavior evidence: [`ecosystem/fret-docking/src/dock/tests/`](src/dock/tests/)

## Reference repos (non-normative)

These are useful for aligning design intent and vocabulary:

- Dear ImGui (docking + multi-viewport vocabulary): https://github.com/ocornut/imgui
- dear-imgui-rs (Rust binding reference for multi-viewport + docking backends): https://github.com/Latias94/dear-imgui-rs
- Zed (editor UX reference, docking/tab patterns in practice): https://github.com/zed-industries/zed
- `egui_tiles` (N-ary linear containers + shares + simplification rules)
  - Upstream: https://github.com/rerun-io/egui_tiles
- `dockview` (layout tree + panel state map separation; floating/popout state organization)
  - Upstream: https://github.com/mathuo/dockview
