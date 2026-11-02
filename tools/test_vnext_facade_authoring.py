#!/usr/bin/env python3

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
FIXTURE_ROOT = REPO_ROOT / "tools" / "fixtures" / "vnext-facade-authoring"
MANIFEST = FIXTURE_ROOT / "Cargo.toml"
FRET_MANIFEST = (REPO_ROOT / "ecosystem" / "fret" / "Cargo.toml").resolve()
ROOT_LEAK_CASE = (FIXTURE_ROOT / "cases" / "root_leaks.rs").resolve()
FORBIDDEN_IMPORTS = (
    "fret::Element",
    "fret::WeakEntity",
    "fret::WindowUiRuntime",
    "fret::authoring::ElementContext",
    "fret::commands::install_command_default_keybindings_into_keymap",
    "fret::sources::SourceActivation",
    "fret::sources::Source",
    "fret::sources::SourceCodec",
    "fret::sources::SourceDescriptor",
    "fret::sources::SourceReceiver",
    "fret::sources::SubscriptionIngress",
    "fret::sources::SubscriptionTicket",
    "fret::ExtensionActivation",
    "fret::ExtensionActivationCx",
    "fret::ExtensionCommit",
    "fret::ExtensionManifest",
    "fret::ExtensionRegistrar",
    "fret::ExtensionTransaction",
    "fret::ExtensionDependency",
    "fret::ExtensionVersionReq",
    "fret::ResourceCodecError",
    "fret::ResourceMigration",
    "fret::HandlerCx",
    "fret::HandlerId",
    "fret::HandlerRoute",
    "fret::extension::DispatcherHandle",
    "fret::async_work::DispatcherHandle",
    "fret::async_work::FutureSpawnerHandle",
    "fret::extension::SendDriverPermit",
    "fret::extension::TaskTicket",
    "fret::extension::ApplicationLifecycle",
    "fret::extension::ExtensionDependency",
    "fret::extension::ExtensionTransaction",
    "fret::extension::ExtensionVersionReq",
    "fret::extension::RuntimeRestartReason",
    "fret::extension::ScopeFactoryCx",
    "fret::extension::ScopeFactoryId",
    "fret::extension::ScopeFactorySelector",
    "fret::extension::ScopeId",
    "fret::resource::ResourceMigrationRegistry",
    "fret::resource::SealedResourceMigrationBatch",
    "fret::resource::TypedResourceMigrationCodec",
    "fret::extension::point::DecodedExtensionPoint",
    "fret::ApplicationLifecycle",
    "fret::Change",
    "fret::Controller",
    "fret::InstallOutcome",
    "fret::InvalidOperation",
    "fret::LifecycleExtensionOperationOutcome",
    "fret::Operation",
    "fret::PollOutcome",
    "fret::RecoveryRequired",
    "fret::Rejection",
    "fret::ReplaceOutcome",
    "fret::RuntimeRestartReason",
    "fret::UninstallOutcome",
)


def run_cargo(*args: str) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env.setdefault("CARGO_TARGET_DIR", str(REPO_ROOT / "target"))
    env["CARGO_TERM_COLOR"] = "never"
    return subprocess.run(
        ["cargo", *args, "--locked", "--manifest-path", str(MANIFEST)],
        cwd=FIXTURE_ROOT,
        env=env,
        check=False,
        capture_output=True,
        text=True,
    )


def fail(message: str, result: subprocess.CompletedProcess[str] | None = None) -> None:
    print(f"error: {message}", file=sys.stderr)
    if result is not None:
        if result.stdout:
            print(result.stdout, file=sys.stderr)
        if result.stderr:
            print(result.stderr, file=sys.stderr)
    raise SystemExit(1)


def compiler_messages(
    result: subprocess.CompletedProcess[str], source: Path, error_code: str
) -> str:
    messages = []
    for line in result.stdout.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") != "compiler-message":
            continue
        diagnostic = message.get("message")
        if not isinstance(diagnostic, dict):
            continue
        if (diagnostic.get("code") or {}).get("code") != error_code:
            continue
        spans = diagnostic.get("spans", [])
        if any(
            span.get("is_primary")
            and (FIXTURE_ROOT / span["file_name"]).resolve() == source
            for span in spans
            if isinstance(span, dict) and isinstance(span.get("file_name"), str)
        ):
            messages.append(str(diagnostic.get("message", "")))
    return "\n".join(messages)


def main() -> None:
    metadata = run_cargo("metadata", "--offline", "--format-version=1")
    if metadata.returncode != 0:
        fail("facade fixture metadata failed", metadata)

    payload = json.loads(metadata.stdout)
    resolved = {node["id"] for node in payload["resolve"]["nodes"]}
    if any(
        package["name"] == "fret-app" and package["id"] in resolved
        for package in payload["packages"]
    ):
        fail("minimal facade fixture still selects the legacy application package")

    fixture = next(
        (
            package
            for package in payload["packages"]
            if Path(package["manifest_path"]).resolve() == MANIFEST.resolve()
        ),
        None,
    )
    if fixture is None:
        fail("facade fixture package is missing from cargo metadata")

    direct_dependencies = fixture["dependencies"]
    if len(direct_dependencies) != 1:
        fail(
            "facade fixture must depend directly on exactly `fret`; "
            f"found {[dependency['name'] for dependency in direct_dependencies]}"
        )
    fret_dependency = direct_dependencies[0]
    dependency_path = Path(fret_dependency["path"]) / "Cargo.toml"
    if (
        fret_dependency["name"] != "fret"
        or fret_dependency["kind"] is not None
        or dependency_path.resolve() != FRET_MANIFEST
        or fret_dependency["uses_default_features"]
        or fret_dependency["features"]
    ):
        fail(
            "facade fixture dependency must be the local `fret` package with "
            "default features disabled and no explicit features"
        )

    check = run_cargo("check", "--offline")
    if check.returncode != 0:
        fail("facade-only downstream authoring contract failed", check)

    behavior = run_cargo("test", "-j", "1", "--offline", "--lib")
    if behavior.returncode != 0:
        fail("facade-only downstream behavior failed", behavior)

    root_leaks = run_cargo(
        "check",
        "--offline",
        "--message-format=json",
        "--features",
        "case-root-leaks",
        "--bin",
        "root_leaks",
    )
    if root_leaks.returncode == 0:
        fail("advanced integration names leaked from the ordinary facade", root_leaks)
    diagnostics = compiler_messages(root_leaks, ROOT_LEAK_CASE, "E0432")
    missing = [path for path in FORBIDDEN_IMPORTS if f"`{path}`" not in diagnostics]
    if missing:
        fail(
            "facade leak fixture did not reject every advanced integration name; "
            f"missing diagnostics for {missing}",
            root_leaks,
        )

    negative_cases = (
        (
            "case-declared-slot-clone",
            "declared_slot_clone",
            (FIXTURE_ROOT / "cases" / "declared_slot_clone.rs").resolve(),
            "E0599",
            "no method named `clone` found for struct `DeclaredSlot",
        ),
        (
            "case-declared-slot-reuse",
            "declared_slot_reuse",
            (FIXTURE_ROOT / "cases" / "declared_slot_reuse.rs").resolve(),
            "E0382",
            "use of moved value: `slot`",
        ),
        (
            "case-managed-handler-context-task",
            "managed_handler_context_task",
            (
                FIXTURE_ROOT / "cases" / "managed_handler_context_task.rs"
            ).resolve(),
            "E0599",
            "no method named `task` found for mutable reference `&mut ExtensionSessionCx",
        ),
        (
            "case-extension-controller-new",
            "extension_controller_new",
            (FIXTURE_ROOT / "cases" / "extension_controller_new.rs").resolve(),
            "E0624",
            "associated function `new` is private",
        ),
        (
            "case-extension-controller-clone",
            "extension_controller_clone",
            (FIXTURE_ROOT / "cases" / "extension_controller_clone.rs").resolve(),
            "E0599",
            "no method named `clone` found for struct `Controller",
        ),
        (
            "case-extension-controller-from-context",
            "extension_controller_from_context",
            (
                FIXTURE_ROOT / "cases" / "extension_controller_from_context.rs"
            ).resolve(),
            "E0599",
            "no method named `extension_controller` found for mutable reference",
        ),
        (
            "case-extension-operation-clone",
            "extension_operation_clone",
            (FIXTURE_ROOT / "cases" / "extension_operation_clone.rs").resolve(),
            "E0599",
            "no method named `clone` found for struct `Operation`",
        ),
        (
            "case-extension-operation-deadline",
            "extension_operation_deadline",
            (FIXTURE_ROOT / "cases" / "extension_operation_deadline.rs").resolve(),
            "E0599",
            "no method named `next_deadline` found for reference `&Operation`",
        ),
        (
            "case-scoped-task-slot-mismatch",
            "scoped_task_slot_mismatch",
            (
                FIXTURE_ROOT / "cases" / "scoped_task_slot_mismatch.rs"
            ).resolve(),
            "E0308",
            "mismatched types",
        ),
        (
            "case-scoped-subscription-slot-mismatch",
            "scoped_subscription_slot_mismatch",
            (
                FIXTURE_ROOT / "cases" / "scoped_subscription_slot_mismatch.rs"
            ).resolve(),
            "E0308",
            "mismatched types",
        ),
        (
            "case-resource-migration-clone",
            "resource_migration_clone",
            (
                FIXTURE_ROOT / "cases" / "resource_migration_clone.rs"
            ).resolve(),
            "E0599",
            "no method named `clone` found for struct `Migration<T>`",
        ),
        (
            "case-application-empty-windows",
            "application_empty_windows",
            (
                FIXTURE_ROOT / "cases" / "application_empty_windows.rs"
            ).resolve(),
            "E0277",
            "the trait bound `(): InitialWindows` is not satisfied",
        ),
        (
            "case-application-vec-windows",
            "application_vec_windows",
            (
                FIXTURE_ROOT / "cases" / "application_vec_windows.rs"
            ).resolve(),
            "E0277",
            "Vec<fret::application::Window<Root>>: InitialWindows",
        ),
        (
            "case-application-nine-windows",
            "application_nine_windows",
            (
                FIXTURE_ROOT / "cases" / "application_nine_windows.rs"
            ).resolve(),
            "E0277",
            "): InitialWindows` is not satisfied",
        ),
        (
            "case-application-startup-context-new",
            "application_startup_context_new",
            (
                FIXTURE_ROOT / "cases" / "application_startup_context_new.rs"
            ).resolve(),
            "E0624",
            "associated function `new` is private",
        ),
        (
            "case-application-prebuilt-entity-root",
            "application_prebuilt_entity_root",
            (
                FIXTURE_ROOT / "cases" / "application_prebuilt_entity_root.rs"
            ).resolve(),
            "E0277",
            "fret::Entity<Root>: fret::View",
        ),
        (
            "case-application-initial-windows-impl",
            "application_initial_windows_impl",
            (
                FIXTURE_ROOT / "cases" / "application_initial_windows_impl.rs"
            ).resolve(),
            "E0277",
            "CustomWindows: application::initial_windows_sealed::Sealed",
        ),
        (
            "case-extension-startup-window-owner-construct",
            "extension_startup_window_owner_construct",
            (
                FIXTURE_ROOT
                / "cases"
                / "extension_startup_window_owner_construct.rs"
            ).resolve(),
            "E0451",
            "field `extension` of struct `StartupWindowOwner` is private",
        ),
        (
            "case-extension-startup-window-raw-id",
            "extension_startup_window_raw_id",
            (
                FIXTURE_ROOT / "cases" / "extension_startup_window_raw_id.rs"
            ).resolve(),
            "E0308",
            "mismatched types",
        ),
        (
            "case-testing-test-app-clone",
            "testing_test_app_clone",
            (
                FIXTURE_ROOT / "cases" / "testing_test_app_clone.rs"
            ).resolve(),
            "E0599",
            "no method named `clone` found for struct `TestApp`",
        ),
        (
            "case-testing-test-exit-clone",
            "testing_test_exit_clone",
            (
                FIXTURE_ROOT / "cases" / "testing_test_exit_clone.rs"
            ).resolve(),
            "E0599",
            "no method named `clone` found for struct `TestExit`",
        ),
        (
            "case-testing-test-window-construct",
            "testing_test_window_construct",
            (
                FIXTURE_ROOT / "cases" / "testing_test_window_construct.rs"
            ).resolve(),
            "E0451",
            "fields `key` and `id` of struct `TestWindow` are private",
        ),
    )
    for feature, binary, source, error_code, expected in negative_cases:
        rejected = run_cargo(
            "check",
            "--offline",
            "--message-format=json",
            "--features",
            feature,
            "--bin",
            binary,
        )
        diagnostics = compiler_messages(rejected, source, error_code)
        if rejected.returncode == 0 or expected not in diagnostics:
            fail(
                f"facade fixture did not reject {binary} with the expected ownership diagnostic",
                rejected,
            )

    print("vNext facade-only downstream authoring contract passed")


if __name__ == "__main__":
    main()
