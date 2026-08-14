#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import subprocess
import unittest
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
FIXTURE_ROOT = REPO_ROOT / "tools" / "fixtures" / "vnext-authoring"
FIXTURE_MANIFEST = FIXTURE_ROOT / "Cargo.toml"
REAL_FRET_UI_MANIFEST = (REPO_ROOT / "crates" / "fret-ui" / "Cargo.toml").resolve()
NEGATIVE_CASES = (
    ("action_context_app_mut", "E0599", "app_mut"),
    ("action_context_deref", "E0614", "ActionCx"),
    ("action_context_new_entity", "E0599", "try_new_entity"),
    ("arbitrary_hash_element_key", "E0277", "IntoElementKey"),
    ("children_mapped_iterator", "E0277", "StaticChildren"),
    ("children_vec", "E0277", "StaticChildren"),
    ("custom_element_key_input", "E0277", "Sealed"),
    ("custom_static_children", "E0277", "Sealed"),
    ("handler_invocation_context_app_mut", "E0599", "app_mut"),
    (
        "initial_window_accepted_batch_decompose",
        "E0624",
        "into_members",
    ),
    (
        "initial_window_batch_authorization_unpack",
        "E0133",
        "into_application_authority_and_receipt",
    ),
    (
        "initial_window_batch_context_application",
        "E0599",
        "application",
    ),
    (
        "initial_window_batch_context_authority",
        "E0599",
        "authority",
    ),
    (
        "initial_window_batch_outcome_decompose",
        "E0616",
        "disposition",
    ),
    (
        "initial_window_batch_without_lifecycle",
        "E0599",
        "attach",
    ),
    ("stateless_action_context_app_mut", "E0599", "app_mut"),
    (
        "stateless_action_context_clipboard",
        "E0599",
        "read_clipboard_text",
    ),
    (
        "stateless_action_context_borrow_escape",
        "E0521",
        "escapes",
    ),
    ("stateless_action_context_deref", "E0614", "StatelessActionCx"),
    ("stateless_action_context_dispatcher", "E0599", "dispatcher"),
    ("stateless_action_context_effect", "E0599", "emit_effect"),
    ("stateless_action_context_model", "E0599", "model_context"),
    (
        "stateless_action_context_new_entity",
        "E0599",
        "try_new_entity",
    ),
    (
        "stateless_action_context_payload",
        "E0599",
        "record_pending_action_payload",
    ),
    ("stateless_action_context_scope", "E0599", "scope"),
    ("stateless_action_context_send", "E0277", "Send"),
    ("stateless_action_context_subscribe", "E0599", "subscribe"),
    ("stateless_action_context_task", "E0599", "task"),
    ("stateless_action_context_timer", "E0599", "set_timer"),
    ("stateless_action_context_url", "E0599", "open_url"),
    (
        "local_driver_construction",
        "E0624",
        "LocalDriver::new",
    ),
    ("overlap", "E0119", "ConflictingElement"),
    ("multiple_roots", "E0277", "IntoElement"),
    ("option_into_element", "E0277", "IntoElement"),
    ("component_app_mut", "E0599", "app_mut"),
    ("component_deref", "E0614", "ComponentCx"),
    ("component_element_context", "E0599", "elements"),
    ("component_entity_read", "E0599", "read_entity"),
    ("component_extension_mutation", "E0599", "install_extension"),
    ("component_local_state", "E0599", "local_state"),
    ("component_new_entity", "E0599", "try_new_entity"),
    ("component_platform", "E0599", "platform"),
    ("component_renderer", "E0599", "renderer"),
    ("component_subscribe", "E0599", "subscribe"),
    ("component_task", "E0599", "task"),
    ("prepared_authority_abandon", "E0502", "cannot borrow"),
    ("prepared_authority_drop", "E0505", "cannot move out"),
    (
        "prepared_resource_mutation",
        "E0499",
        "cannot borrow",
    ),
    ("prepared_code_free_requires_unsafe", "E0133", "publish_code_free"),
    (
        "prepared_attribution_requires_unsafe",
        "E0133",
        "register_external_ui_retention_with_attribution",
    ),
    ("prepared_retention_required", "E0599", "publish"),
    ("product_attribution_clone", "E0599", "clone"),
    ("published_retirement_requires_proof", "E0599", "complete"),
    ("published_swap_overlap", "E0499", "cannot borrow"),
    ("subscription_detach", "E0599", "detach"),
    ("task_detach", "E0599", "detach"),
    ("task_generic", "E0107", "expected 0 generic arguments"),
    ("update_context_app_mut", "E0599", "app_mut"),
    ("ui_action_host", "E0432", "UiActionHost"),
    ("ui_host", "E0432", "UiHost"),
    ("view_app_mut", "E0599", "app_mut"),
    ("view_deref", "E0614", "ViewCx"),
    (
        "view_listener_borrow_escape",
        "E0521",
        "escapes",
    ),
    (
        "view_listener_send",
        "E0277",
        "Send",
    ),
    ("view_new_entity", "E0599", "try_new_entity"),
    (
        "window_ui_authority_is_private",
        "E0624",
        "acquire_window_ui_authority",
    ),
    (
        "window_ui_authority_requires_unsafe",
        "E0133",
        "acquire_window_ui_authority_unchecked",
    ),
    (
        "window_ui_runtime_attach_requires_unsafe",
        "E0133",
        "attach_unchecked",
    ),
)

POSITIVE_CASES = (
    "conditional_children_contract",
    "keyed_children_contract",
    "static_children_contract",
    "stateless_action_contract",
    "stateful_action_failure_contract",
    "update_new_entity",
    "update_subscribe",
    "update_task",
    "view_subscribe",
)


def case_feature(case: str) -> str:
    return f"case-{case.replace('_', '-')}"


def run_cargo(*args: str) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env.setdefault("CARGO_TARGET_DIR", str(REPO_ROOT / "target"))
    env["CARGO_TERM_COLOR"] = "never"
    return subprocess.run(
        ["cargo", *args, "--locked", "--manifest-path", str(FIXTURE_MANIFEST)],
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
        result = run_cargo(
            "metadata",
            "--offline",
            "--format-version=1",
        )
        if result.returncode != 0:
            self.fail(command_output(result))
        metadata = json.loads(result.stdout)
        manifests = {Path(package["manifest_path"]).resolve() for package in metadata["packages"]}
        self.assertIn(REAL_FRET_UI_MANIFEST, manifests)
        fixture_package = next(
            package
            for package in metadata["packages"]
            if Path(package["manifest_path"]).resolve() == FIXTURE_MANIFEST.resolve()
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

    def test_downstream_render_once_lowers_once(self) -> None:
        result = run_cargo(
            "run",
            "--offline",
            "--quiet",
        )
        if result.returncode != 0:
            self.fail(command_output(result))

    def test_positive_capability_contracts_compile(self) -> None:
        for case in POSITIVE_CASES:
            with self.subTest(case=case):
                result = run_cargo(
                    "check",
                    "--offline",
                    "--lib",
                    "--no-default-features",
                    "--features",
                    case_feature(case),
                )
                if result.returncode != 0:
                    self.fail(command_output(result))

    def test_negative_contracts_fail_for_the_intended_reason(self) -> None:
        for case, error_code, needle in NEGATIVE_CASES:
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
                    case_feature(case),
                )
                if result.returncode == 0:
                    self.fail(command_output(result))
                diagnostics = compiler_diagnostics(result)
                matching = any(
                    (diagnostic.get("code") or {}).get("code") == error_code
                    and needle in str(diagnostic.get("rendered", ""))
                    and any(
                        span.get("is_primary")
                        and span_source(span) == expected_source
                        for span in diagnostic.get("spans", [])
                        if isinstance(span, dict)
                    )
                    for diagnostic in diagnostics
                )
                if not matching:
                    self.fail(
                        f"missing {error_code} for {needle}\n{command_output(result)}"
                    )


if __name__ == "__main__":
    unittest.main()
