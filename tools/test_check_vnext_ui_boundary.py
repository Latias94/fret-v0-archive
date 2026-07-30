#!/usr/bin/env python3

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import ModuleType
from typing import Iterable
from unittest.mock import patch


TOOLS_DIR = Path(__file__).resolve().parent


def load_checker() -> ModuleType:
    path = TOOLS_DIR / "vnext/ui_boundary.py"
    spec = importlib.util.spec_from_file_location("vnext_ui_boundary", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


CHECKER = load_checker()


def seed_source(root: Path, source: str, relative: str = "lib.rs") -> Path:
    path = root / "crates/fret-ui/src" / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(source, encoding="utf-8")
    return path


def seed_current_ui_docs(root: Path) -> None:
    for relative in CHECKER.CURRENT_UI_DOCS:
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("ElementContext<'_>\n", encoding="utf-8")


def metadata_for(
    root: Path,
    edges: dict[str, Iterable[tuple[str, str | None, str | None, str | None]]],
    *,
    workspace: Iterable[str] = ("fret-ui",),
    direct_runtime: bool = True,
) -> dict:
    """Build the cargo-metadata fields used by the gate.

    Edge tuples are ``(package, kind, target, rename)``. ``kind=None`` is a normal
    dependency; target filtering is represented by constructing one fixture per profile.
    """

    normalized_edges = {name: list(dependencies) for name, dependencies in edges.items()}
    workspace_names = set(workspace)
    if direct_runtime and "fret-ui" in workspace_names:
        dependencies = normalized_edges.setdefault("fret-ui", [])
        if not any(package == "fret-runtime" for package, *_rest in dependencies):
            dependencies.append(("fret-runtime", None, None, None))
        workspace_names.add("fret-runtime")

    names = set(normalized_edges)
    for dependencies in normalized_edges.values():
        names.update(package for package, _kind, _target, _rename in dependencies)
    names.update(workspace_names)
    ids = {
        name: f"path+file://{root / name}#0.1.0"
        for name in sorted(names)
    }
    packages = []
    nodes = []
    for name in sorted(names):
        dependencies = list(normalized_edges.get(name, ()))
        packages.append(
            {
                "id": ids[name],
                "name": name,
                "manifest_path": str(root / name / "Cargo.toml"),
                "dependencies": [
                    {
                        "name": package,
                        "kind": kind,
                        "target": target,
                        "rename": rename,
                    }
                    for package, kind, target, rename in dependencies
                ],
            }
        )
        nodes.append(
            {
                "id": ids[name],
                "deps": [
                    {
                        "name": rename or package.replace("-", "_"),
                        "pkg": ids[package],
                        "dep_kinds": [{"kind": kind, "target": target}],
                    }
                    for package, kind, target, rename in dependencies
                ],
            }
        )
    return {
        "workspace_members": [ids[name] for name in sorted(workspace_names)],
        "packages": packages,
        "resolve": {"nodes": nodes},
    }


def clean_metadata(root: Path) -> dict:
    return metadata_for(root, {"fret-ui": []})


def boundary_policy(
    entries: dict[str, tuple[str, str]] | None = None,
) -> object:
    return CHECKER.BoundaryPolicy(
        {
            name: CHECKER.PackageBoundary(role, Path(path), "present")
            for name, (role, path) in (entries or {}).items()
        }
    )


class UiSourceBoundaryTests(unittest.TestCase):
    def test_comments_literals_and_test_only_sources_do_not_trigger(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                r'''
// UiHost and UiTree<LegacyHost> are historical words, not code.
/* GlobalsHost ElementContext<'_, LegacyHost> Widget<LegacyHost> */
// pub use dialog::Dialog;
const NOTE: &str = "CommandsHost and EffectSink";
const POLICY_NOTE: &str = "pub type OnDismissRequest = ();";
const RAW: &str = r#"TimeHost DragHost UiTree<H>"#;
const QUOTE: char = '"';

pub struct ElementContext<'a> { marker: &'a () }

#[cfg(test)]
mod tests {
    use fret_runtime::UiHost;
    pub trait UiActionHost {}
    pub use dialog::Dialog;
    pub type OnDismissRequest = ();
    type Legacy<H> = UiTree<H>;
}

#[cfg(test)]
use fret_runtime::ModelsHost;
''',
            )
            seed_source(
                root,
                "pub use fret_runtime::UiHost;\ntype Old<H> = Widget<H>;\n",
                "tests/legacy.rs",
            )

            self.assertEqual([], CHECKER.scan_ui_source(root))

    def test_policy_coded_root_exports_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub use dialog::Dialog;
pub use resizable_panel_group::ResizablePanelGroupStyle;
pub use element::RovingFocusProps;
pub use action::RovingTypeaheadCx;
pub struct Popover;
pub mod tooltip {}
pub mod menu;
pub mod resizable_panel_group;
pub(crate) use dialog::Dialog as InternalDialog;
""",
            )

            violations = CHECKER.scan_ui_source(root)

        policy_violations = [
            violation
            for violation in violations
            if violation.rule == "policy-coded-ui-root-export"
        ]
        self.assertEqual(7, len(policy_violations))
        for term in (
            "Dialog",
            "Menu",
            "Popover",
            "ResizablePanelGroup",
            "RovingFocus",
            "Tooltip",
            "Typeahead",
        ):
            self.assertTrue(
                any(term in violation.message for violation in policy_violations),
                term,
            )

    def test_policy_coded_public_members_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub fn set_layer_scroll_dismiss_elements() {}
pub enum DismissReason { Escape }
pub type OnDismissRequest = ();
pub type OnDismissiblePointerMove = ();
pub fn dismissible_has_pointer_move_handler() {}
pub struct AutoFocusRequestCx;
pub type OnOpenAutoFocus = ();
pub type OnCloseAutoFocus = ();
""",
                "layers.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        policy_violations = [
            violation
            for violation in violations
            if violation.rule.startswith("policy-coded-ui-public-member:")
        ]
        self.assertEqual(8, len(policy_violations))
        self.assertEqual(
            1,
            sum(
                violation.rule
                == "policy-coded-ui-public-member:dismiss-action-hook"
                and violation.line_no == 5
                for violation in policy_violations
            ),
        )
        self.assertEqual(
            {
                "policy-coded-ui-public-member:auto-focus-action-hook",
                "policy-coded-ui-public-member:dismiss-action-hook",
                "policy-coded-ui-public-member:dismissible-public-member",
                "policy-coded-ui-public-member:scroll-dismiss",
            },
            {violation.rule for violation in policy_violations},
        )

    def test_forbidden_service_symbols_and_ui_host_reexport_are_rejected(self) -> None:
        forbidden = (
            "UiHost",
            "GlobalsHost",
            "ModelsHost",
            "CommandsHost",
            "EffectSink",
            "TimeHost",
            "DragHost",
        )
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                "pub use fret_runtime::{" + ", ".join(forbidden) + "};\n",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(len(forbidden), len(violations))
        self.assertEqual({"forbidden-ui-symbol"}, {item.rule for item in violations})
        for symbol in forbidden:
            self.assertTrue(any(symbol in item.message for item in violations), symbol)

    def test_accessibility_request_outcome_ingress_is_unique(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub struct UiTree;

impl UiTree {
    pub fn dispatch_accessibility_action(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        todo!()
    }

    pub fn bypass_accessibility_action(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        todo!()
    }
}
""",
                "tree/ui_tree_accessibility.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        ingress = [
            violation
            for violation in violations
            if violation.rule == "accessibility-action-ingress-count"
        ]
        self.assertEqual(1, len(ingress))
        self.assertIn("bypass_accessibility_action", ingress[0].message)

    def test_accessibility_ingress_inventory_spans_ui_source_files(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
impl UiTree {
    pub fn dispatch_accessibility_action(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        todo!()
    }
}
""",
                "tree/ui_tree_accessibility.rs",
            )
            seed_source(
                root,
                """
pub fn alternate_ingress(
    request: SemanticsActionRequest,
) -> SemanticsActionOutcome {
    todo!()
}
""",
                "tree/alternate_accessibility.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        ingress = [
            violation
            for violation in violations
            if violation.rule == "accessibility-action-ingress-count"
        ]
        self.assertEqual(1, len(ingress))
        self.assertIn("alternate_ingress", ingress[0].message)
        self.assertEqual(
            Path("crates/fret-ui/src/tree/alternate_accessibility.rs"),
            ingress[0].path,
        )

    def test_public_trait_methods_cannot_hide_accessibility_ingress(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
impl UiTree {
    pub fn dispatch_accessibility_action(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        todo!()
    }
}

pub trait AlternateDispatcher {
    fn route(
        &mut self,
        request: fret_core::SemanticsActionRequest,
    ) -> fret_core::SemanticsActionOutcome;

    fn route_with_default(
        &mut self,
        request: fret_core::SemanticsActionRequest,
    ) -> fret_core::SemanticsActionOutcome {
        let _ = request;
        todo!()
    }
}
""",
                "tree/ui_tree_accessibility.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        ingress = [
            violation
            for violation in violations
            if violation.rule == "accessibility-action-ingress-count"
        ]
        self.assertEqual(1, len(ingress))
        self.assertIn("route", ingress[0].message)
        self.assertIn("route_with_default", ingress[0].message)

    def test_action_ingress_types_cannot_be_renamed_to_evade_inventory(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
use fret_core::SemanticsActionOutcome as DispatchResult;
type DispatchRequest = fret_core::SemanticsActionRequest;

impl UiTree {
    pub fn dispatch_accessibility_action(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        todo!()
    }
}
""",
                "tree/ui_tree_accessibility.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        aliases = [
            violation
            for violation in violations
            if violation.rule == "accessibility-action-ingress-alias"
        ]
        self.assertEqual(2, len(aliases))

    def test_current_ui_docs_reject_retired_host_shapes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for relative in CHECKER.CURRENT_UI_DOCS:
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(
                    "Use fret_runtime::Application and ElementContext<'_>.\n",
                    encoding="utf-8",
                )
            self.assertEqual([], CHECKER.scan_current_ui_docs(root))

            (root / "docs/service-injection-and-overrides.md").write_text(
                "use fret_ui::{ElementContext, UiHost};\n"
                "The old `ui_host` module supplied services.\n"
                "fn old<H: UiHost>(cx: &ElementContext<'_, H>) {}\n"
                "trait Old: UiFocusActionHostExt + IntoUiElement<H> {}\n"
                "fn install(app: &mut fret::app::App) {}\n"
                "fn helper<'a, Cx: RenderContextAccess<'a, App>>() {}\n"
                "fn callback(app: &mut App) {}\n"
                ".listen(|host, cx| host.update(cx))\n",
                encoding="utf-8",
            )

            violations = CHECKER.scan_current_ui_docs(root)

        self.assertEqual(
            {"retired-ui-host-doc-shape"},
            {violation.rule for violation in violations},
        )

    def test_current_ui_docs_reject_missing_teaching_surfaces(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for relative in CHECKER.CURRENT_UI_DOCS:
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("ElementContext<'_>\n", encoding="utf-8")
            missing = CHECKER.CURRENT_UI_DOCS[-1]
            (root / missing).unlink()

            violations = CHECKER.scan_current_ui_docs(root)

        self.assertEqual(1, len(violations))
        self.assertEqual("missing-current-ui-doc", violations[0].rule)
        self.assertEqual(missing, violations[0].path)

    def test_where_impl_trait_and_alias_cannot_hide_host_generics(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub type TreeAlias<H> = UiTree<H>;

pub fn render<H>(cx: &mut ElementContext<'_, H>)
where
    H: Send,
{}

pub fn mount(widget: impl Widget<Application>) {}
""",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(3, len(violations))
        self.assertEqual({"host-generic-ui-type"}, {item.rule for item in violations})
        for ui_type in ("UiTree", "ElementContext", "Widget"):
            self.assertTrue(any(ui_type in item.message for item in violations), ui_type)

    def test_element_context_lifetime_is_not_mistaken_for_a_host_generic(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub struct ElementContext<'a> { marker: &'a () }
pub fn render(cx: &mut ElementContext<'_>) {}
pub type StaticElementContext = ElementContext<'static>;
pub type TrailingLifetime = ElementContext<'static,>;
""",
            )

            self.assertEqual([], CHECKER.scan_ui_source(root))

    def test_character_literal_cannot_mask_a_later_real_violation(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                "const QUOTE: char = '\"';\npub use fret_runtime::UiHost;\n",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(1, len(violations))
        self.assertEqual("forbidden-ui-symbol", violations[0].rule)

    def test_new_public_catch_all_application_host_trait_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub trait ApplicationHost
where
    Self: Send + Sync,
{}

pub trait RuntimeServices: Send + Sync {}
trait PrivateApplicationHost {}
pub trait UiFocusActionHost: UiActionHost {}
""",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(3, len(violations))
        self.assertEqual({"public-catch-all-host"}, {item.rule for item in violations})
        self.assertTrue(any("ApplicationHost" in item.message for item in violations))
        self.assertTrue(any("RuntimeServices" in item.message for item in violations))
        self.assertTrue(any("UiFocusActionHost" in item.message for item in violations))

    def test_renamed_catch_all_capability_trait_is_rejected_structurally(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub trait InteractionCapabilities {
    fn models_mut(&mut self) -> &mut ModelStore;
    fn push_effect(&mut self, effect: Effect);
    fn request_redraw(&mut self, window: AppWindowId);
}
""",
                "ports.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(1, len(violations))
        self.assertEqual("public-catch-all-host", violations[0].rule)
        self.assertIn("InteractionCapabilities", violations[0].message)

    def test_cross_module_alias_and_supertraits_cannot_hide_raw_authority(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub type RuntimeAuthority<'a> = &'a mut Application;

pub trait ModelCapability {
    fn models_mut(&mut self) -> &mut ModelStore;
}

pub trait EffectCapability {
    fn push_effect(&mut self, effect: Effect);
}

pub trait CombinedCapabilities: ModelCapability + EffectCapability {}
""",
                "ports.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(
            {"public-raw-authority-alias", "public-catch-all-host"},
            {violation.rule for violation in violations},
            violations,
        )
        self.assertTrue(
            any("CombinedCapabilities" in violation.message for violation in violations)
        )

    def test_domain_scoped_phase_host_is_not_an_application_container(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub(crate) trait UiCanvasPrepaintHost {
    fn services(&mut self) -> &mut dyn UiServices;
    fn request_redraw(&mut self);
    fn publish_scene_fragment_product(&mut self, product: BoundarySceneFragmentProduct);
}

pub(crate) trait UiCanvasHost {
    fn scene(&mut self) -> &mut Scene;
    fn request_animation_frame(&mut self);
    fn boundary_scene_fragment_entry(
        &self,
        id: BoundarySceneFragmentId,
    ) -> Option<BoundarySceneFragmentEntry>;
}
""",
                "canvas.rs",
            )

            self.assertEqual([], CHECKER.scan_ui_source(root))

    def test_action_module_rejects_renamed_capability_dyn_host_and_adapter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub trait InteractionCapabilities {
    fn push_effect(&mut self, effect: Effect);
}

pub struct CallbackBridge<'a> {
    pub app: &'a mut Application,
}

pub type OnAction = Arc<
    dyn Fn(&mut dyn InteractionCapabilities, ActionCx) + 'static,
>;
""",
                "action.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(
            {
                "public-action-capability-trait",
                "public-action-dyn-host",
                "public-action-adapter",
            },
            {item.rule for item in violations},
        )

    def test_action_structs_allow_private_authority_but_reject_public_fields(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub struct PrivateCapability<'a> {
    app: &'a mut Application,
    models: &'a ModelStore,
}

pub struct SharedApplication<'a> {
    pub app: &'a Application,
}

pub struct MutableApplication<'a> {
    pub app: &'a mut Application,
}

pub struct SharedModels<'a> {
    pub models: &'a ModelStore,
}

pub struct MutableModels<'a> {
    pub models: &'a mut ModelStore,
}
""",
                "action.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(
            {
                "SharedApplication",
                "MutableApplication",
                "SharedModels",
                "MutableModels",
            },
            {
                match.group(1)
                for item in violations
                if item.rule == "public-action-adapter"
                for match in [re.search(r"adapter '([^']+)'", item.message)]
                if match is not None
            },
        )
        self.assertEqual(4, len(violations))

    def test_action_dyn_host_cannot_hide_behind_auto_trait_prefixes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub type OnAction = Arc<
    dyn Send + Sync + crate::InteractionCapabilities,
>;
""",
                "action.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(1, len(violations))
        self.assertEqual("public-action-dyn-host", violations[0].rule)
        self.assertIn("InteractionCapabilities", violations[0].message)

    def test_action_public_functions_cannot_expose_raw_application_or_model_store(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub struct ActionCx;
pub struct ActionModelCx<'a> { marker: &'a mut () }

impl ActionCx {
    #[doc(hidden)]
    pub fn with_models<R>(
        &mut self,
        f: impl FnOnce(&mut fret_runtime::ModelStore) -> R,
    ) -> R {
        todo!()
    }

    pub fn application(&self) -> &Application {
        todo!()
    }

    pub fn model_context(&mut self) -> ActionModelCx<'_> {
        todo!()
    }

    pub(crate) fn new(app: &mut Application) -> Self {
        let _ = app;
        Self
    }
}
""",
                "action.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        raw_authority = [
            violation
            for violation in violations
            if violation.rule == "public-action-raw-authority"
        ]
        self.assertEqual(2, len(raw_authority), violations)
        self.assertTrue(any("with_models" in item.message for item in raw_authority))
        self.assertTrue(any("application" in item.message for item in raw_authority))
        self.assertFalse(any("function 'model_context'" in item.message for item in raw_authority))
        self.assertFalse(any("function 'new'" in item.message for item in raw_authority))

    def test_action_public_signature_macros_fail_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub struct ActionCx;

impl ActionCx {
    pub fn application(&self) -> authority!() {
        todo!()
    }

    pub fn update(&mut self, store: model_store_type!()) {
        let _ = store;
    }

    pub(crate) fn internal(&self) -> authority!() {
        todo!()
    }
}
""",
                "action.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        unresolved = [
            violation
            for violation in violations
            if violation.rule == "public-action-unresolved-signature-macro"
        ]
        self.assertEqual(2, len(unresolved), violations)
        self.assertTrue(any("application" in item.message for item in unresolved))
        self.assertTrue(any("update" in item.message for item in unresolved))

    def test_action_public_functions_cannot_preserve_model_store_accessor_names(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub struct ActionCx;
pub struct ActionModelCx<'a> { marker: &'a mut () }

impl ActionCx {
    pub fn models(&mut self) -> ActionModelCx<'_> {
        todo!()
    }

    #[doc(hidden)]
    pub fn models_mut(&mut self) -> ActionModelCx<'_> {
        todo!()
    }

    pub fn model_context(&mut self) -> ActionModelCx<'_> {
        todo!()
    }
}
""",
                "action.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        accessor_violations = [
            violation
            for violation in violations
            if violation.rule == "public-action-model-store-accessor"
        ]
        self.assertEqual(2, len(accessor_violations), violations)
        self.assertTrue(any("'models'" in item.message for item in accessor_violations))
        self.assertTrue(any("'models_mut'" in item.message for item in accessor_violations))
        self.assertFalse(any("'model_context'" in item.message for item in accessor_violations))

    def test_action_submodules_receive_the_same_capability_scan(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                "pub fn application(cx: &ActionCx) -> &Application { todo!() }\n",
                "action/payload.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(1, len(violations), violations)
        self.assertEqual("public-action-raw-authority", violations[0].rule)

    def test_action_alias_reexport_and_deref_cannot_hide_raw_authority(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
type RuntimeApplication<'a> = &'a mut Application;
pub use fret_runtime::ModelStore as Store;

pub struct ActionCx<'a> {
    app: RuntimeApplication<'a>,
}

impl std::ops::Deref for ActionCx<'_> {
    type Target = Application;

    fn deref(&self) -> &Self::Target {
        self.app
    }
}
""",
                "action.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(
            {
                "public-action-raw-authority-alias",
                "public-action-deref-authority",
            },
            {item.rule for item in violations},
            violations,
        )
        self.assertEqual(
            2,
            sum(
                item.rule == "public-action-raw-authority-alias"
                for item in violations
            ),
            violations,
        )

    def test_accessibility_owner_rejects_free_ingress_and_input_synthesis(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub(crate) fn invoke_for_accessibility(services: &mut dyn UiServices) {
    services.dispatch_event(Event::KeyDown(KeyCode::Enter));
    services.dispatch_event(Event::KeyUp(KeyCode::Enter));
    services.dispatch_command(CommandId::new("activate"));
}
""",
                "accessibility/mod.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(
            {
                "accessibility-module-public-free-function",
                "accessibility-ui-services-ingress",
                "accessibility-input-synthesis",
            },
            {item.rule for item in violations},
        )
        self.assertGreaterEqual(
            sum(item.rule == "accessibility-input-synthesis" for item in violations),
            5,
        )

    def test_accessibility_action_execution_rejects_role_dispatch_but_impl_is_not_free(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
impl UiTree {
    pub fn dispatch_accessibility_action(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        match request.preferred_role {
            SemanticsRole::Button => self.invoke(request.target),
            _ => {}
        }
        SemanticsActionOutcome::Handled
    }
}
""",
                "tree/ui_tree_accessibility.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(1, len(violations))
        self.assertEqual("accessibility-role-dispatch", violations[0].rule)

    def test_renamed_accessibility_action_executor_cannot_hide_role_dispatch(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
impl UiTree {
    fn route_request(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        match self.semantics_role(request.target) {
            SemanticsRole::Button => self.invoke(request.target),
            _ => {}
        }
        SemanticsActionOutcome::Handled
    }
}
""",
                "tree/ui_tree_accessibility.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertEqual(1, len(violations))
        self.assertEqual("accessibility-role-dispatch", violations[0].rule)

    def test_cross_file_helper_cannot_hide_accessibility_role_dispatch(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub struct UiTree;

impl UiTree {
    pub fn dispatch_accessibility_action(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        execute_binding(request.target);
        todo!()
    }
}
""",
                "tree/ui_tree_accessibility.rs",
            )
            seed_source(
                root,
                """
fn execute_binding(target: NodeId) {
    match resolve_role(target) {
        SemanticsRole::Button => todo!(),
        _ => todo!(),
    }
}
""",
                "accessibility/dispatch.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        role_dispatch = [
            item for item in violations if item.rule == "accessibility-role-dispatch"
        ]
        self.assertEqual(1, len(role_dispatch), violations)
        self.assertEqual(
            Path("crates/fret-ui/src/accessibility/dispatch.rs"),
            role_dispatch[0].path,
        )

    def test_cfg_test_cross_file_role_helper_remains_ignored(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                """
pub struct UiTree;

impl UiTree {
    pub fn dispatch_accessibility_action(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        execute_binding(request.target);
        todo!()
    }
}
""",
                "tree/ui_tree_accessibility.rs",
            )
            seed_source(
                root,
                """
fn execute_binding(target: NodeId) {
    dispatch_direct(target)
}

#[cfg(test)]
fn dispatch_direct(target: NodeId) {
    match resolve_role(target) {
        SemanticsRole::Button => todo!(),
        _ => todo!(),
    }
}
""",
                "accessibility/dispatch.rs",
            )

            violations = CHECKER.scan_ui_source(root)

        self.assertFalse(
            any(item.rule == "accessibility-role-dispatch" for item in violations),
            violations,
        )

    def test_accessibility_scan_ignores_non_code_tests_methods_and_direct_actions(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_source(
                root,
                r'''
// pub fn invoke(services: &mut dyn UiServices) { dispatch_event(KeyDown); }
const NOTE: &str = "KeyUp KeyCode dispatch_command SemanticsRole";

#[cfg(test)]
mod tests {
    pub fn legacy(services: &mut dyn UiServices) {
        services.dispatch_event(Event::KeyDown(KeyCode::Enter));
    }
}

impl UiTree {
    pub fn dispatch_accessibility_action(&mut self, action: &SemanticsAction) {
        match action {
            SemanticsAction::Focus => self.focus_target(),
            SemanticsAction::Invoke => self.invoke_target(),
            _ => {}
        }
    }
}
''',
                "tree/ui_tree_accessibility.rs",
            )
            seed_source(
                root,
                """
impl ElementHostWidget {
    pub(super) fn accessibility_action_capabilities_impl(
        &self,
        props: &Props,
    ) -> AccessibilityActionCapabilities {
        let role = props.role.unwrap_or(SemanticsRole::Button);
        AccessibilityActionCapabilities {
            invoke: !matches!(role, SemanticsRole::Slider),
            ..Default::default()
        }
    }
}
""",
                "declarative/host_widget/accessibility.rs",
            )

            self.assertEqual([], CHECKER.scan_ui_source(root))


class PortableInstrumentationSourceTests(unittest.TestCase):
    def test_measurement_only_source_passes_without_name_based_allowance(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "support/probe/src/lib.rs"
            source.parent.mkdir(parents=True)
            source.write_text(
                """
use std::time::Duration;

pub fn measure<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let started = fret_core::time::Instant::now();
    let value = f();
    (value, started.elapsed())
}

// Collector and Subscriber are forbidden responsibilities, not comment vocabulary.
#[cfg(test)]
mod tests {
    pub struct Collector;
    pub fn install_subscriber() {}
}
""",
                encoding="utf-8",
            )
            policy = boundary_policy(
                {"portable-probe": ("portable-instrumentation", "support/probe")}
            )

            self.assertEqual(
                [], CHECKER.scan_portable_instrumentation_source(root, policy)
            )

    def test_collector_global_runtime_and_non_measurement_api_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "support/probe/src/lib.rs"
            source.parent.mkdir(parents=True)
            source.write_text(
                """
pub struct Collector;
fn install_subscriber() {}
static GLOBAL_RUNTIME: OnceLock<Runtime> = OnceLock::new();
#[macro_export]
macro_rules! measure_runtime { () => {}; }
""",
                encoding="utf-8",
            )
            policy = boundary_policy(
                {"portable-probe": ("portable-instrumentation", "support/probe")}
            )

            violations = CHECKER.scan_portable_instrumentation_source(root, policy)

        self.assertIn(
            "portable-instrumentation-public-surface",
            {item.rule for item in violations},
        )
        self.assertIn(
            "portable-instrumentation-runtime",
            {item.rule for item in violations},
        )
        self.assertTrue(
            any(
                "collector/exporter/subscriber" in item.message
                for item in violations
            )
        )
        self.assertTrue(any("exports a macro" in item.message for item in violations))

    def test_repository_manifest_classifies_fret_perf_as_portable_instrumentation(self) -> None:
        policy = CHECKER.load_boundary_policy(TOOLS_DIR.parent)

        self.assertEqual(
            "portable-instrumentation",
            policy.packages["fret-perf"].role,
        )


class UiDependencyBoundaryTests(unittest.TestCase):
    def test_portable_fret_core_web_time_subtree_is_the_only_webish_exception(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            host = metadata_for(
                root,
                {"fret-ui": [("fret-core", None, None, None)], "fret-core": []},
                workspace=("fret-ui", "fret-core"),
            )
            wasm = metadata_for(
                root,
                {
                    "fret-ui": [("fret-core", None, None, None)],
                    "fret-core": [("web-time", None, "cfg(target_arch = \"wasm32\")", None)],
                    "web-time": [
                        ("js-sys", None, None, None),
                        ("wasm-bindgen", None, None, None),
                    ],
                },
                workspace=("fret-ui", "fret-core"),
            )

            self.assertEqual(
                [],
                CHECKER.check_metadata_profiles({"host": host, "wasm": wasm}),
            )

    def test_target_specific_forbidden_dependency_is_checked_in_each_profile(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            host = clean_metadata(root)
            wasm = metadata_for(
                root,
                {
                    "fret-ui": [
                        ("web-sys", None, "cfg(target_arch = \"wasm32\")", None)
                    ]
                },
            )

            violations = CHECKER.check_metadata_profiles({"host": host, "wasm": wasm})

        self.assertEqual(1, len(violations))
        self.assertEqual("forbidden-normal-dependency", violations[0].rule)
        self.assertIn("wasm", violations[0].message)
        self.assertIn("web-sys", violations[0].message)

    def test_direct_workspace_runtime_identity_is_required_in_both_profiles(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            missing = metadata_for(
                root,
                {"fret-ui": [], "fret-runtime": []},
                workspace=("fret-ui", "fret-runtime"),
                direct_runtime=False,
            )
            aliased = metadata_for(
                root,
                {"fret-ui": [("fret-runtime", None, None, "runtime_owner")]},
                workspace=("fret-ui", "fret-runtime"),
                direct_runtime=False,
            )

            violations = CHECKER.check_metadata_profiles(
                {"host": missing, "wasm": aliased}
            )

        self.assertEqual(1, len(violations))
        self.assertEqual("missing-direct-runtime-dependency", violations[0].rule)
        self.assertIn("host", violations[0].message)

    def test_manifest_package_alias_cannot_hide_forbidden_package_identity(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            aliased = metadata_for(
                root,
                {"fret-ui": [("wgpu", None, None, "gpu_backend")]},
            )

            violations = CHECKER.check_metadata_profiles(
                {"host": aliased, "wasm": aliased}
            )

        self.assertEqual(2, len(violations))
        self.assertEqual({"forbidden-normal-dependency"}, {item.rule for item in violations})
        self.assertTrue(all("wgpu" in item.message for item in violations))

    def test_dev_and_build_edges_are_not_in_the_normal_dependency_closure(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            metadata = metadata_for(
                root,
                {
                    "fret-ui": [
                        ("wgpu", "dev", None, None),
                        ("winit", "build", None, None),
                    ]
                },
            )

            self.assertEqual(
                [],
                CHECKER.check_metadata_profiles({"host": metadata, "wasm": metadata}),
            )

    def test_every_forbidden_dependency_family_is_rejected(self) -> None:
        forbidden = (
            "winit",
            "wgpu-core",
            "web-sys",
            "accesskit_consumer",
            "subsecond-types",
            "dioxus-core",
            "fret-app",
            "fret-ui-app",
            "fret-launch",
            "fret-render-wgpu",
            "fret-platform-native",
            "fret-bootstrap",
            "fret-ui-shadcn",
            "fret-diag-protocol",
        )
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for package in forbidden:
                with self.subTest(package=package):
                    metadata = metadata_for(
                        root,
                        {"fret-ui": [(package, None, None, None)]},
                    )
                    violations = CHECKER.check_metadata_profiles(
                        {"host": metadata, "wasm": clean_metadata(root)}
                    )
                    self.assertTrue(
                        any(
                            item.rule == "forbidden-normal-dependency"
                            and package in item.message
                            for item in violations
                        ),
                        violations,
                    )

    def test_diagnostics_owner_is_rejected_by_role_not_package_name(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            metadata = metadata_for(
                root,
                {"fret-ui": [("arbitrarily-named-probe", None, None, None)]},
                workspace=("fret-ui", "arbitrarily-named-probe"),
            )
            policy = boundary_policy(
                {"arbitrarily-named-probe": ("diagnostics", "diagnostics/probe")}
            )

            violations = CHECKER.check_metadata_profiles(
                {"host": metadata, "wasm": clean_metadata(root)}, policy
            )

        self.assertEqual(1, len(violations))
        self.assertEqual("forbidden-normal-dependency", violations[0].rule)
        self.assertIn("diagnostics runtime/owner", violations[0].message)

    def test_arbitrary_portable_instrumentation_role_is_not_a_package_whitelist(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            metadata = metadata_for(
                root,
                {
                    "fret-ui": [("portable-probe", None, None, None)],
                    "portable-probe": [
                        ("fret-core", None, None, None),
                        ("tracing", None, None, None),
                    ],
                },
                workspace=("fret-ui", "portable-probe", "fret-core"),
            )
            policy = boundary_policy(
                {"portable-probe": ("portable-instrumentation", "support/probe")}
            )

            self.assertEqual(
                [],
                CHECKER.check_metadata_profiles(
                    {"host": metadata, "wasm": metadata}, policy
                ),
            )

    def test_portable_instrumentation_checks_its_complete_transitive_closure(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            metadata = metadata_for(
                root,
                {
                    "fret-ui": [("portable-probe", None, None, None)],
                    "portable-probe": [("portable-helper", None, None, None)],
                    "portable-helper": [("tracing-subscriber", None, None, None)],
                },
                workspace=("fret-ui", "portable-probe", "portable-helper"),
            )
            policy = boundary_policy(
                {
                    "portable-probe": ("portable-instrumentation", "support/probe"),
                    "portable-helper": ("portable-support", "support/helper"),
                }
            )

            violations = CHECKER.check_metadata_profiles(
                {"host": metadata, "wasm": clean_metadata(root)}, policy
            )

        self.assertEqual(2, len(violations))
        self.assertEqual(
            {"portable-instrumentation-dependency"},
            {violation.rule for violation in violations},
        )
        self.assertTrue(
            any(
                "portable-probe -> portable-helper" in violation.message
                for violation in violations
            )
        )

    def test_webish_dependency_outside_fret_core_subtree_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            wasm = metadata_for(
                root,
                {
                    "fret-ui": [
                        ("fret-core", None, None, None),
                        ("portable-helper", None, None, None),
                    ],
                    "fret-core": [("web-time", None, None, None)],
                    "portable-helper": [("wasm-bindgen", None, None, None)],
                },
                workspace=("fret-ui", "fret-core", "portable-helper"),
            )

            violations = CHECKER.check_metadata_profiles(
                {"host": clean_metadata(root), "wasm": wasm}
            )

        self.assertEqual(1, len(violations))
        self.assertEqual("forbidden-normal-dependency", violations[0].rule)
        self.assertIn("wasm-bindgen", violations[0].message)
        self.assertIn("portable-helper", violations[0].message)

    def test_removed_fret_ui_app_package_and_consumers_are_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            package_remains = metadata_for(
                root,
                {"fret-ui": [], "fret-ui-app": []},
                workspace=("fret-ui", "fret-ui-app"),
            )
            package_violations = CHECKER.check_metadata_profiles(
                {"host": package_remains, "wasm": package_remains}
            )
            self.assertEqual(1, len(package_violations))
            self.assertEqual(
                "removed-fret-ui-app-package-remains",
                package_violations[0].rule,
            )

            consumers = metadata_for(
                root,
                {
                    "fret-ui": [],
                    "fret-ui-app": [],
                    "fret-bootstrap": [("fret-ui-app", None, None, "ui_bridge")],
                    "fret-examples": [("fret-ui-app", "dev", None, None)],
                    "new-consumer": [
                        (
                            "fret-ui-app",
                            None,
                            "cfg(target_os = \"android\")",
                            "bridge",
                        )
                    ],
                },
                workspace=(
                    "fret-ui",
                    "fret-bootstrap",
                    "fret-examples",
                    "new-consumer",
                ),
            )
            violations = CHECKER.check_metadata_profiles(
                {"host": consumers, "wasm": consumers}
            )

        self.assertEqual(1, len(violations))
        self.assertEqual("fret-ui-app-consumer-remains", violations[0].rule)
        for consumer in ("fret-bootstrap", "fret-examples", "new-consumer"):
            self.assertIn(consumer, violations[0].message)

    def test_removed_fret_ui_app_path_must_not_exist(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertEqual([], CHECKER.check_removed_fret_ui_app_path(root))
            (root / "crates/fret-ui-app").mkdir(parents=True)

            violations = CHECKER.check_removed_fret_ui_app_path(root)

        self.assertEqual(1, len(violations))
        self.assertEqual("removed-fret-ui-app-path-remains", violations[0].rule)

    def test_both_host_and_wasm_profiles_are_required(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            metadata = clean_metadata(Path(tmp))

            violations = CHECKER.check_metadata_profiles({"host": metadata})

        self.assertEqual(1, len(violations))
        self.assertEqual("missing-metadata-profile", violations[0].rule)
        self.assertIn("wasm", violations[0].message)


class MetadataLoaderTests(unittest.TestCase):
    def test_loader_resolves_locked_all_feature_host_and_wasm_graphs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            metadata = clean_metadata(root)

            def run(argv: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
                stdout = (
                    "rustc 1.92.0\nhost: aarch64-test-host\n"
                    if argv[:2] == ["rustc", "-vV"]
                    else json.dumps(metadata)
                )
                return subprocess.CompletedProcess(argv, 0, stdout=stdout, stderr="")

            with patch.object(CHECKER.subprocess, "run", side_effect=run) as cargo:
                profiles = CHECKER.load_metadata_profiles(root)

        self.assertEqual({"host", "wasm"}, set(profiles))
        commands = [call.args[0] for call in cargo.call_args_list]
        self.assertEqual(["rustc", "-vV"], commands[0])
        self.assertEqual(3, len(commands))
        for command, target in zip(
            commands[1:], ("aarch64-test-host", "wasm32-unknown-unknown")
        ):
            self.assertEqual("cargo", command[0])
            self.assertIn("--locked", command)
            self.assertIn("--all-features", command)
            self.assertEqual(target, command[command.index("--filter-platform") + 1])


class UiBoundaryCliTests(unittest.TestCase):
    def test_clean_repository_reports_the_frozen_contract(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            seed_source(root, "pub struct UiTree;\npub trait Widget {}\n")
            seed_source(
                root,
                """
impl UiTree {
    pub fn dispatch_accessibility_action(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        todo!()
    }
}
""",
                "tree/ui_tree_accessibility.rs",
            )
            seed_current_ui_docs(root)
            metadata = clean_metadata(root)
            stdout = io.StringIO()
            with (
                patch.object(
                    CHECKER,
                    "load_boundary_policy",
                    return_value=boundary_policy(),
                ),
                patch.object(
                    CHECKER,
                    "load_metadata_profiles",
                    return_value={"host": metadata, "wasm": metadata},
                ) as load,
                contextlib.redirect_stdout(stdout),
            ):
                exit_code = CHECKER.main(["--root", str(root)])

        self.assertEqual(0, exit_code)
        load.assert_called_once_with(root)
        self.assertIn("[vnext-ui-boundary] ok", stdout.getvalue())
        self.assertIn("host + wasm", stdout.getvalue())

    def test_violation_has_actionable_location_rule_and_exit_code(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            seed_source(root, "pub use fret_runtime::UiHost;\n")
            seed_source(
                root,
                """
impl UiTree {
    pub fn dispatch_accessibility_action(
        &mut self,
        request: SemanticsActionRequest,
    ) -> SemanticsActionOutcome {
        todo!()
    }
}
""",
                "tree/ui_tree_accessibility.rs",
            )
            seed_current_ui_docs(root)
            metadata = clean_metadata(root)
            stderr = io.StringIO()
            with (
                patch.object(
                    CHECKER,
                    "load_boundary_policy",
                    return_value=boundary_policy(),
                ),
                patch.object(
                    CHECKER,
                    "load_metadata_profiles",
                    return_value={"host": metadata, "wasm": metadata},
                ),
                contextlib.redirect_stderr(stderr),
            ):
                exit_code = CHECKER.main(["--root", str(root)])

        self.assertEqual(1, exit_code)
        self.assertIn("[vnext-ui-boundary] FAIL", stderr.getvalue())
        self.assertIn("crates/fret-ui/src/lib.rs:1", stderr.getvalue())
        self.assertIn("forbidden-ui-symbol", stderr.getvalue())

    def test_metadata_failure_is_an_input_error(self) -> None:
        stderr = io.StringIO()
        with (
            patch.object(
                CHECKER,
                "load_boundary_policy",
                return_value=boundary_policy(),
            ),
            patch.object(
                CHECKER,
                "load_metadata_profiles",
                side_effect=RuntimeError("cargo metadata failed"),
            ),
            contextlib.redirect_stderr(stderr),
        ):
            exit_code = CHECKER.main([])

        self.assertEqual(2, exit_code)
        self.assertEqual("error: cargo metadata failed\n", stderr.getvalue())


if __name__ == "__main__":
    raise SystemExit(unittest.main())
