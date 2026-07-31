#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
FIXTURE_ROOT = REPO_ROOT / "tools" / "fixtures" / "vnext-authoring"
POSITIVE_MANIFEST = FIXTURE_ROOT / "Cargo.toml"
REAL_FRET_UI_MANIFEST = (REPO_ROOT / "crates" / "fret-ui" / "Cargo.toml").resolve()
NEGATIVE_CASES = (
    ("action_context_app_mut", "case-action-context-app-mut", "E0599", "app_mut"),
    (
        "action_context_deref",
        "case-action-context-deref",
        "E0614",
        "ActionCx",
    ),
    (
        "application_raw_subscription_registration",
        "case-application-raw-subscription-registration",
        "E0599",
        "register_subscription",
    ),
    (
        "application_execution_late_install",
        "case-application-execution-late-install",
        "E0599",
        "install_execution_ports",
    ),
    (
        "application_execution_ports",
        "case-application-execution-ports",
        "E0624",
        "execution_ports",
    ),
    (
        "selectable_text_state_private",
        "case-selectable-text-state-private",
        "E0603",
        "SelectableTextState",
    ),
    (
        "virtual_list_state_private",
        "case-virtual-list-state-private",
        "E0432",
        "VirtualListState",
    ),
    (
        "element_state_access_private",
        "case-element-state-access-private",
        "E0603",
        "with_element_state",
    ),
    (
        "element_context_with_state_removed",
        "case-element-context-with-state-removed",
        "E0599",
        "with_state",
    ),
    (
        "element_context_with_state_for_removed",
        "case-element-context-with-state-for-removed",
        "E0599",
        "with_state_for",
    ),
    (
        "local_driver_construction",
        "case-local-driver-construction",
        "E0624",
        "LocalDriver::new",
    ),
    ("overlap", "case-overlap", "E0119", "ConflictingElement"),
    ("multiple_roots", "case-multiple-roots", "E0277", "IntoElement"),
    ("component_app_mut", "case-component-app-mut", "E0599", "app_mut"),
    ("component_as_mut", "case-component-as-mut", "E0599", "as_mut"),
    ("component_deref", "case-component-deref", "E0614", "ComponentCx"),
    (
        "component_element_context",
        "case-component-element-context",
        "E0599",
        "elements",
    ),
    (
        "component_element_context_alias",
        "case-component-element-context-alias",
        "E0599",
        "element_context",
    ),
    (
        "component_entity_read",
        "case-component-entity-read",
        "E0599",
        "read_entity",
    ),
    (
        "component_extension_mutation",
        "case-component-extension-mutation",
        "E0599",
        "install_extension",
    ),
    (
        "component_local_state",
        "case-component-local-state",
        "E0599",
        "local_state",
    ),
    ("component_platform", "case-component-platform", "E0599", "platform"),
    ("component_renderer", "case-component-renderer", "E0599", "renderer"),
    ("component_subscribe", "case-component-subscribe", "E0599", "subscribe"),
    ("component_task", "case-component-task", "E0599", "task"),
    (
        "component_imperative_subscription",
        "case-component-imperative-subscription",
        "E0599",
        "subscription",
    ),
    (
        "prepared_authority_abandon",
        "case-prepared-authority-abandon",
        "E0502",
        "cannot borrow",
    ),
    (
        "prepared_authority_drop",
        "case-prepared-authority-drop",
        "E0505",
        "cannot move out",
    ),
    (
        "prepared_close_window",
        "case-prepared-close-window",
        "E0499",
        "cannot borrow",
    ),
    (
        "prepared_entity_mutation",
        "case-prepared-entity-mutation",
        "E0499",
        "cannot borrow",
    ),
    (
        "prepared_resource_mutation",
        "case-prepared-resource-mutation",
        "E0499",
        "cannot borrow",
    ),
    (
        "prepared_scope_rebind",
        "case-prepared-scope-rebind",
        "E0499",
        "cannot borrow",
    ),
    (
        "published_swap_overlap",
        "case-published-swap-overlap",
        "E0499",
        "cannot borrow",
    ),
    (
        "raw_subscription_capabilities",
        "case-raw-subscription-capabilities",
        "E0603",
        "SubscriptionIngress",
    ),
    (
        "raw_subscription_ticket",
        "case-raw-subscription-ticket",
        "E0603",
        "SubscriptionTicket",
    ),
    (
        "source_descriptor_construction",
        "case-source-descriptor-construction",
        "E0624",
        "SourceDescriptor::new",
    ),
    (
        "send_driver_construction",
        "case-send-driver-construction",
        "E0624",
        "SendDriver::new",
    ),
    ("subscription_detach", "case-subscription-detach", "E0599", "detach"),
    ("task_generic", "case-task-generic", "E0107", "expected 0 generic arguments"),
    ("task_detach", "case-task-detach", "E0599", "detach"),
    ("ui_action_host", "case-ui-action-host", "E0432", "UiActionHost"),
    ("ui_host", "case-ui-host", "E0432", "UiHost"),
    ("view_app_mut", "case-view-app-mut", "E0599", "app_mut"),
    ("view_as_mut", "case-view-as-mut", "E0599", "as_mut"),
    ("view_deref", "case-view-deref", "E0614", "ViewCx"),
    (
        "view_element_context",
        "case-view-element-context",
        "E0599",
        "element_context",
    ),
    (
        "view_extension_mutation",
        "case-view-extension-mutation",
        "E0599",
        "install_extension",
    ),
    ("view_local_state", "case-view-local-state", "E0599", "local_state"),
    (
        "view_listener_app_mut",
        "case-view-listener-app-mut",
        "E0599",
        "app_mut",
    ),
    (
        "view_listener_borrow_escape",
        "case-view-listener-borrow-escape",
        "E0521",
        "escapes",
    ),
    (
        "view_listener_clone",
        "case-view-listener-clone",
        "E0599",
        "clone",
    ),
    (
        "view_listener_scope",
        "case-view-listener-scope",
        "E0599",
        "scope",
    ),
    (
        "view_listener_send",
        "case-view-listener-send",
        "E0277",
        "Send",
    ),
    ("view_platform", "case-view-platform", "E0599", "platform"),
    ("view_renderer", "case-view-renderer", "E0599", "renderer"),
    ("view_task", "case-view-task", "E0599", "task"),
    (
        "view_imperative_subscription",
        "case-view-imperative-subscription",
        "E0277",
        "WindowSubscriptionSource",
    ),
    ("window_ui_prepare", "case-window-ui-prepare", "E0599", "prepare_window"),
    ("window_ui_tree_mut", "case-window-ui-tree-mut", "E0599", "tree_mut"),
    (
        "window_ui_with_current_mut",
        "case-window-ui-with-current-mut",
        "E0599",
        "with_current_mut",
    ),
)

POSITIVE_CASES = (
    ("update_subscribe", "case-update-subscribe"),
    ("update_task", "case-update-task"),
    ("view_subscribe", "case-view-subscribe"),
)


def run_cargo(
    *args: str, manifest: Path, target_dir: Path
) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(target_dir)
    env["CARGO_TERM_COLOR"] = "never"
    return subprocess.run(
        ["cargo", *args, "--locked", "--manifest-path", str(manifest)],
        cwd=FIXTURE_ROOT,
        env=env,
        check=False,
        capture_output=True,
        text=True,
    )


def command_output(result: subprocess.CompletedProcess[str]) -> str:
    return f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"


def compiler_diagnostics(result: subprocess.CompletedProcess[str]) -> list[dict[str, object]]:
    diagnostics = []
    for line in result.stdout.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") != "compiler-message":
            continue
        diagnostic = message.get("message")
        if isinstance(diagnostic, dict):
            diagnostics.append(diagnostic)
    return diagnostics


def span_source(span: dict[str, object]) -> Path | None:
    file_name = span.get("file_name")
    if not isinstance(file_name, str):
        return None
    path = Path(file_name)
    if not path.is_absolute():
        path = FIXTURE_ROOT / path
    return path.resolve()


class VnextAuthoringTests(unittest.TestCase):
    def test_fixture_resolves_the_real_fret_ui_package(self) -> None:
        with tempfile.TemporaryDirectory(prefix="fret-vnext-authoring-metadata-") as tmp:
            result = run_cargo(
                "metadata",
                "--offline",
                "--format-version=1",
                manifest=POSITIVE_MANIFEST,
                target_dir=Path(tmp),
            )
        self.assertEqual(0, result.returncode, command_output(result))
        metadata = json.loads(result.stdout)
        manifests = {Path(package["manifest_path"]).resolve() for package in metadata["packages"]}
        self.assertIn(REAL_FRET_UI_MANIFEST, manifests)
        fixture_package = next(
            package
            for package in metadata["packages"]
            if Path(package["manifest_path"]).resolve() == POSITIVE_MANIFEST.resolve()
        )
        fret_ui_package = next(
            package
            for package in metadata["packages"]
            if Path(package["manifest_path"]).resolve() == REAL_FRET_UI_MANIFEST
        )
        fixture_node = next(
            node
            for node in metadata["resolve"]["nodes"]
            if node["id"] == fixture_package["id"]
        )
        self.assertIn(
            fret_ui_package["id"],
            {dependency["pkg"] for dependency in fixture_node["deps"]},
        )

    def test_render_once_only_downstream_surface_executes_production_mount(self) -> None:
        with tempfile.TemporaryDirectory(prefix="fret-vnext-authoring-positive-") as tmp:
            result = run_cargo(
                "run",
                "--offline",
                "--quiet",
                manifest=POSITIVE_MANIFEST,
                target_dir=Path(tmp),
            )
        self.assertEqual(0, result.returncode, command_output(result))

    def test_positive_capability_contracts_compile(self) -> None:
        with tempfile.TemporaryDirectory(prefix="fret-vnext-authoring-capability-") as tmp:
            target_dir = Path(tmp)
            for case, feature in POSITIVE_CASES:
                with self.subTest(case=case):
                    result = run_cargo(
                        "check",
                        "--offline",
                        "--lib",
                        "--no-default-features",
                        "--features",
                        feature,
                        manifest=POSITIVE_MANIFEST,
                        target_dir=target_dir,
                    )
                    self.assertEqual(0, result.returncode, command_output(result))

    def test_negative_contracts_fail_for_the_intended_reason(self) -> None:
        with tempfile.TemporaryDirectory(prefix="fret-vnext-authoring-negative-") as tmp:
            target_dir = Path(tmp)
            for case, feature, error_code, needle in NEGATIVE_CASES:
                with self.subTest(case=case):
                    expected_source = (
                        FIXTURE_ROOT / "cases" / case / "src" / "lib.rs"
                    ).resolve()
                    result = run_cargo(
                        "check",
                        "--offline",
                        "--message-format=json",
                        "--lib",
                        "--no-default-features",
                        "--features",
                        feature,
                        manifest=POSITIVE_MANIFEST,
                        target_dir=target_dir,
                    )
                    output = command_output(result)
                    self.assertNotEqual(0, result.returncode, output)
                    diagnostics = compiler_diagnostics(result)
                    matching = [
                        diagnostic
                        for diagnostic in diagnostics
                        if (diagnostic.get("code") or {}).get("code") == error_code
                        and needle in str(diagnostic.get("rendered", ""))
                        and any(
                            span.get("is_primary")
                            and span_source(span) == expected_source
                            for span in diagnostic.get("spans", [])
                            if isinstance(span, dict)
                        )
                    ]
                    self.assertTrue(
                        matching,
                        f"missing {error_code} for {needle}\n{output}",
                    )

    def test_candidate_path_has_no_live_publication_side_effects(self) -> None:
        publication = (REPO_ROOT / "crates" / "fret-ui" / "src" / "publication.rs").read_text()
        mount = (
            REPO_ROOT / "crates" / "fret-ui" / "src" / "declarative" / "mount.rs"
        ).read_text()
        detached = mount.split("pub(crate) fn mount_detached_root", 1)[1].split(
            "\nfn mount_element", 1
        )[0]
        for forbidden in (
            "render_root(",
            "publish_window_runtime_snapshots",
            "register_scroll_handle_bindings_batch",
            "push_effect",
            "remove_subtree",
        ):
            self.assertNotIn(forbidden, publication, forbidden)
            self.assertNotIn(forbidden, detached, forbidden)

    def test_capability_contexts_do_not_recover_raw_runtime_authority(self) -> None:
        for relative in ("component.rs", "view.rs"):
            source = (
                REPO_ROOT / "crates" / "fret-ui" / "src" / relative
            ).read_text()
            for forbidden in (
                "use fret_runtime::Application",
                "ElementContext<'",
                "impl Deref",
                "impl std::ops::Deref",
                "impl AsMut",
                "unsafe {",
            ):
                self.assertNotIn(forbidden, source, f"{relative}: {forbidden}")

    def test_component_carriers_do_not_enter_retained_products(self) -> None:
        retained_sources = (
            REPO_ROOT / "crates" / "fret-ui" / "src" / "declarative" / "frame.rs",
            REPO_ROOT / "crates" / "fret-ui" / "src" / "elements" / "runtime.rs",
            REPO_ROOT / "crates" / "fret-ui" / "src" / "tree" / "mod.rs",
        )
        for path in retained_sources:
            source = path.read_text()
            for forbidden in ("RenderOnceElement", "ViewElement", "ViewRenderCore"):
                self.assertNotIn(forbidden, source, f"{path}: {forbidden}")

    def test_window_ui_publication_has_no_direct_callback_fields(self) -> None:
        source = (
            REPO_ROOT / "crates" / "fret-ui" / "src" / "publication.rs"
        ).read_text()
        fields = source.split("struct WindowUiPublication {", 1)[1].split("\n}", 1)[0]
        for forbidden in (
            "callback",
            "dyn Fn",
            "FnOnce",
            "FnMut",
            "fn(",
            "HandlerFn",
        ):
            self.assertNotIn(forbidden, fields, forbidden)


if __name__ == "__main__":
    unittest.main()
