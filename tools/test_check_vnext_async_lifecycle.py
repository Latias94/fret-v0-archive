#!/usr/bin/env python3

from __future__ import annotations

import importlib.util
import os
import sys
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path
from types import ModuleType
from typing import Any


def load_checker() -> ModuleType:
    path = Path(__file__).with_name("check_vnext_async_lifecycle.py")
    spec = importlib.util.spec_from_file_location("check_vnext_async_lifecycle", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


CHECKER = load_checker()

CONTRACT_ADR = "docs/adr/0336-owned-runtime-code-and-code-free-retention.md"

EXECUTOR_SOURCE = """
pub struct TaskTicket;
pub struct BackgroundTask;
pub struct InboxSender<T>(T);
pub struct SendDriver;
pub struct LocalDriver;
pub type LegacySendFutureDriver = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;
pub type LegacyLocalFutureDriver = Pin<Box<dyn Future<Output = ()> + 'static>>;
pub type FutureDrain = Pin<Box<dyn Future<Output = Result<(), FutureDriverFailure>> + Send>>;
pub struct FutureDriverFailure;
pub struct FutureDrainClaimed;
pub struct FutureSpawnRejectReason;

#[must_use = "a rejected spawn retains its driver"]
pub struct FutureSpawnRejected<F> {
    reason: FutureSpawnRejectReason,
    driver: F,
}

impl<F> FutureSpawnRejected<F> {
    pub fn into_driver(self) -> F {
        self.driver
    }
}

pub unsafe trait FutureSpawner: Send + Sync + 'static {
    fn spawn_send(
        &self,
        driver: SendDriver,
    ) -> Result<(), FutureSpawnRejected<SendDriver>>;

    fn spawn_local(
        &self,
        driver: LocalDriver,
    ) -> Result<(), FutureSpawnRejected<LocalDriver>> {
        Err(FutureSpawnRejected { reason: FutureSpawnRejectReason, driver })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed>;
}

pub trait LegacyFutureSpawner: Send + Sync + 'static {
    fn spawn_send(
        &self,
        driver: LegacySendFutureDriver,
    ) -> Result<(), FutureSpawnRejected<LegacySendFutureDriver>>;

    fn spawn_local(
        &self,
        driver: LegacyLocalFutureDriver,
    ) -> Result<(), FutureSpawnRejected<LegacyLocalFutureDriver>> {
        Err(FutureSpawnRejected { reason: FutureSpawnRejectReason, driver })
    }

    fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed>;
}
"""


def valid_policy() -> dict[str, Any]:
    return {
        "schema_version": 2,
        "contract_adr": CONTRACT_ADR,
        "runtime_owner_roots": ["crates/fret-runtime/src"],
        "legacy_patchable_surface": [
            {
                "package": "fret-query",
                "path": "ecosystem/fret-query",
                "remove_by": "U21",
                "reason": "Legacy query state is forbidden from the patchable vNext runtime.",
            },
            {
                "package": "fret-mutation",
                "path": "ecosystem/fret-mutation",
                "remove_by": "U21",
                "reason": "Legacy mutation state is forbidden from the patchable vNext runtime.",
            },
        ],
        "mixed_legacy_adapter": [
            {
                "package": "fret-executor",
                "path": "ecosystem/fret-executor",
                "source_root": "ecosystem/fret-executor/src",
                "remove_by": "U21",
                "reason": "Owner-bound adapters coexist with legacy inbox helpers until U21.",
            }
        ],
        "legacy_future_caller": [
            {
                "path": "ecosystem/fret-query/src/lib.rs",
                "send_calls": 1,
                "local_calls": 1,
            },
            {
                "path": "ecosystem/fret-mutation/src/lib.rs",
                "send_calls": 1,
                "local_calls": 1,
            },
        ],
        "direct_dispatcher_caller": [
            {
                "path": path,
                "dispatch_on_main_thread": main,
                "dispatch_background": background,
                "dispatch_after": after,
                "wake": wake,
            }
            for path, main, background, after, wake in (
                ("apps/fret-cookbook/examples/async_inbox_basics.rs", 0, 0, 0, 3),
                ("apps/fret-minimal/src/main.rs", 0, 0, 1, 0),
                ("crates/fret-launch/src/runner/desktop/runner/dispatcher.rs", 3, 0, 3, 2),
                ("crates/fret-launch/src/runner/desktop/runner/mod.rs", 0, 1, 0, 1),
                ("crates/fret-launch/src/runner/desktop/runner/text_effects.rs", 0, 1, 0, 1),
                ("crates/fret-launch/src/runner/web/dispatcher.rs", 0, 0, 0, 1),
                ("crates/fret-runtime/src/driver_exit.rs", 0, 0, 0, 1),
                ("ecosystem/fret-code-editor/src/editor/paint/rich.rs", 0, 1, 0, 1),
                ("ecosystem/fret-code-editor/src/editor/syntax.rs", 0, 1, 0, 1),
                ("ecosystem/fret-executor/src/lib.rs", 0, 3, 1, 2),
                ("ecosystem/fret-ui-assets/src/image_source.rs", 0, 1, 0, 2),
            )
        ],
    }


def metadata_for(root: Path) -> dict[str, Any]:
    packages = []
    members = []
    for name, relative, dependencies in (
        ("fret-runtime", "crates/fret-runtime", []),
        ("fret-executor", "ecosystem/fret-executor", ["fret-runtime"]),
        ("fret-query", "ecosystem/fret-query", ["fret-executor"]),
        ("fret-mutation", "ecosystem/fret-mutation", ["fret-executor"]),
    ):
        package_id = f"path+file://{root / relative}#0.1.0"
        members.append(package_id)
        packages.append(
            {
                "id": package_id,
                "name": name,
                "manifest_path": str(root / relative / "Cargo.toml"),
                "dependencies": [{"name": dependency} for dependency in dependencies],
            }
        )
    return {"workspace_members": members, "packages": packages}


def seed_valid_root(root: Path) -> None:
    adr = root / CONTRACT_ADR
    adr.parent.mkdir(parents=True)
    adr.write_text(
        "# ADR 0336\n\n"
        "<!-- fret-adr-metadata\n"
        "{\n"
        '  "schema_version": 1,\n'
        '  "status": "accepted-vnext-contract-freeze",\n'
        '  "alignment": "partially-aligned",\n'
        '  "vnext_contract_domains": ["runtime-code-ownership"]\n'
        "}\n"
        "-->\n",
        encoding="utf-8",
    )
    sources = {
        "crates/fret-runtime/src/lib.rs": "pub struct TaskTicket;\n",
        "crates/fret-runtime/src/execution.rs": (
            "pub unsafe trait Dispatcher {\n"
            "fn dispatch_on_main_thread(&self, task: Runnable);\n"
            "fn dispatch_background(&self, task: Runnable, priority: DispatchPriority);\n"
            "fn dispatch_after(&self, delay: Duration, task: Runnable);\n"
            "fn wake(&self, window: Option<AppWindowId>);\n"
            "fn exec_capabilities(&self) -> ExecCapabilities;\n"
            "}\n"
            "pub struct SendDriver { inner: () }\n"
            "impl SendDriver { pub(crate) fn new() -> Self { Self { inner: () } } }\n"
            "pub struct LocalDriver { inner: () }\n"
            "impl LocalDriver { pub(crate) fn new() -> Self { Self { inner: () } } }\n"
        ),
        "ecosystem/fret-executor/src/lib.rs": EXECUTOR_SOURCE,
        "ecosystem/fret-query/src/lib.rs": "pub struct QueryClient;\n",
        "ecosystem/fret-mutation/src/lib.rs": "pub struct MutationHandle;\n",
    }
    for baseline in valid_policy()["direct_dispatcher_caller"]:
        sources.setdefault(baseline["path"], "")
    for relative, source in sources.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")
        path.parent.parent.joinpath("Cargo.toml").write_text(
            f'[package]\nname = "{path.parent.parent.name}"\nversion = "0.1.0"\n',
            encoding="utf-8",
        )


def rules(violations: list[Any]) -> set[str]:
    return {violation.rule for violation in violations}


class AsyncLifecycleCheckerTests(unittest.TestCase):
    def check(
        self,
        root: Path,
        policy: dict[str, Any] | None = None,
        metadata: dict[str, Any] | None = None,
    ) -> list[Any]:
        return CHECKER.check_repository(
            root,
            policy or valid_policy(),
            metadata or metadata_for(root),
        )

    def test_valid_repository_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            self.assertEqual([], self.check(root))

    def test_schema_is_exact_and_checker_owned_entries_cannot_be_removed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            for mutate in (
                lambda policy: policy.update(extra="self-authorized"),
                lambda policy: policy.pop("contract_adr"),
                lambda policy: policy.__setitem__("runtime_owner_roots", []),
                lambda policy: policy.__setitem__("legacy_patchable_surface", []),
                lambda policy: policy.__setitem__("mixed_legacy_adapter", []),
                lambda policy: policy.__setitem__("legacy_future_caller", []),
                lambda policy: policy.__setitem__("direct_dispatcher_caller", []),
            ):
                policy = valid_policy()
                mutate(policy)
                with self.subTest(policy=policy):
                    self.assertIn("policy-schema", rules(self.check(root, policy)))

    def test_entry_fields_reason_and_u21_assignment_are_strict(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            mutations = (
                ("unknown", "value"),
                ("reason", ""),
                ("remove_by", "U99"),
            )
            for field, value in mutations:
                policy = valid_policy()
                policy["legacy_patchable_surface"][0][field] = value
                with self.subTest(field=field):
                    self.assertIn("policy-schema", rules(self.check(root, policy)))

    def test_paths_reject_parent_absolute_windows_and_alias_spellings(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            for value in (
                "../outside",
                "/tmp/outside",
                r"C:\outside",
                "crates/./fret-runtime/src",
                "crates/fret-runtime/src/",
            ):
                policy = valid_policy()
                policy["runtime_owner_roots"] = [value]
                with self.subTest(value=value):
                    self.assertIn("path-confinement", rules(self.check(root, policy)))

    def test_symlink_escape_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp, tempfile.TemporaryDirectory() as outside:
            root = Path(tmp)
            seed_valid_root(root)
            link = root / "escaped"
            os.symlink(outside, link)
            policy = valid_policy()
            policy["runtime_owner_roots"] = ["escaped"]
            self.assertIn("path-confinement", rules(self.check(root, policy)))

    def test_package_name_and_path_must_match_cargo_metadata(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            metadata = metadata_for(root)
            package = next(
                package
                for package in metadata["packages"]
                if package["name"] == "fret-query"
            )
            package["manifest_path"] = str(root / "ecosystem/fret-mutation/Cargo.toml")
            self.assertIn("package-path", rules(self.check(root, metadata=metadata)))

    def test_contract_adr_must_be_accepted_and_own_runtime_code(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            adr = root / CONTRACT_ADR
            source = adr.read_text(encoding="utf-8")
            adr.write_text(
                source.replace("accepted-vnext-contract-freeze", "superseded"),
                encoding="utf-8",
            )
            self.assertIn("contract-adr", rules(self.check(root)))

    def test_nested_runtime_files_are_scanned_without_banning_unrelated_detach_calls(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            nested = root / "crates/fret-runtime/src/nested/owner.rs"
            nested.parent.mkdir()
            nested.write_text(
                'const NOTE: &str = "BackgroundTask .detach()";\n'
                "// FutureSpawnerHandle .detach()\n"
                "pub fn leak(value: BackgroundTask) { value\n.detach\n(); }\n",
                encoding="utf-8",
            )
            observed = rules(self.check(root))
            self.assertIn("legacy-runtime-surface", observed)
            self.assertNotIn("detached-work", observed)

    def test_malformed_rust_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            (root / "crates/fret-runtime/src/broken.rs").write_text(
                "pub fn broken( {\n", encoding="utf-8"
            )
            self.assertIn("rust-parse", rules(self.check(root)))

    def test_multiline_explicit_spawn_discard_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            executor = root / "ecosystem/fret-executor/src/lib.rs"
            executor.write_text(
                EXECUTOR_SOURCE
                + "fn discard(spawner: &dyn FutureSpawner, driver: SendDriver) {\n"
                + "    let _ = spawner\n"
                + "        .spawn_send(driver);\n"
                + "}\n",
                encoding="utf-8",
            )
            self.assertIn("discarded-spawn", rules(self.check(root)))

    def test_named_underscore_spawn_discard_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            executor = root / "ecosystem/fret-executor/src/lib.rs"
            executor.write_text(
                EXECUTOR_SOURCE
                + "fn discard(spawner: &dyn FutureSpawner, driver: SendDriver) {\n"
                + "    let _ignored = spawner.spawn_send(driver);\n"
                + "}\n",
                encoding="utf-8",
            )
            self.assertIn("discarded-spawn", rules(self.check(root)))

    def test_discarded_spawn_is_rejected_outside_the_mixed_adapter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            query = root / "ecosystem/fret-query/src/lib.rs"
            query.write_text(
                "fn discard(spawner: &dyn LegacyFutureSpawner, driver: Driver) {\n"
                "    let _ = spawner.spawn_send(driver);\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("discarded-spawn", rules(self.check(root)))

    def test_late_driver_wake_binding_is_forbidden(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text("fn bind(driver: Driver) { driver.with_wake(); }\n", encoding="utf-8")
            self.assertIn("late-driver-binding", rules(self.check(root)))

    def test_legacy_future_callers_cannot_grow_or_move(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            query = root / "ecosystem/fret-query/src/lib.rs"
            query.write_text(
                "fn grow(exec: Exec) {\n"
                "    exec.spawn_future_to_inbox();\n"
                "    exec.spawn_future_to_inbox();\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("legacy-future-growth", rules(self.check(root)))

    def test_direct_dispatcher_calls_cannot_grow_in_a_new_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "ecosystem/fret-query/src/direct.rs"
            source.write_text(
                "fn bypass(dispatcher: Dispatcher) { dispatcher.wake(None); }\n",
                encoding="utf-8",
            )
            self.assertIn("direct-dispatcher-growth", rules(self.check(root)))

    def test_dispatcher_counting_does_not_depend_on_receiver_name(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "ecosystem/fret-query/src/direct.rs"
            source.write_text(
                "fn bypass(x: Dispatcher) { x.dispatch_background(job(), Normal); x.wake(None); }\n",
                encoding="utf-8",
            )
            self.assertIn("direct-dispatcher-growth", rules(self.check(root)))

    def test_zero_argument_waker_wake_is_not_counted_as_dispatcher_use(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "ecosystem/fret-query/src/waker.rs"
            source.write_text("fn wake(waker: Waker) { waker.wake(); }\n", encoding="utf-8")
            self.assertNotIn("direct-dispatcher-growth", rules(self.check(root)))

    def test_future_spawner_requires_owned_rejection_and_close_receipt(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            executor = root / "ecosystem/fret-executor/src/lib.rs"
            mutations = (
                (" -> Result<(), FutureSpawnRejected<SendDriver>>", " -> bool"),
                (
                    "fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed>;",
                    "// begin_close is intentionally omitted",
                ),
                ("driver: F,", "driver_removed: PhantomData<F>,"),
                ("#[must_use = \"a rejected spawn retains its driver\"]", ""),
                ("pub fn into_driver(self) -> F", "pub fn discard_driver(self) -> F"),
            )
            for old, new in mutations:
                executor.write_text(EXECUTOR_SOURCE.replace(old, new), encoding="utf-8")
                with self.subTest(old=old):
                    self.assertTrue(
                        rules(self.check(root))
                        & {"future-spawner-contract", "rejection-ownership"}
                    )

    def test_managed_driver_constructors_remain_opaque(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            execution = root / "crates/fret-runtime/src/execution.rs"
            source = execution.read_text(encoding="utf-8")
            execution.write_text(
                source.replace("pub(crate) fn new", "pub fn new", 1),
                encoding="utf-8",
            )
            self.assertIn("opaque-driver-contract", rules(self.check(root)))

    def test_all_driver_impls_are_checked_for_public_methods_and_constructor_traits(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            execution = root / "crates/fret-runtime/src/execution.rs"
            baseline = execution.read_text(encoding="utf-8")
            mutations = (
                baseline + "impl SendDriver { pub fn expose() -> Self { Self { inner: () } } }\n",
                baseline
                + "impl Default for LocalDriver { fn default() -> Self { Self { inner: () } } }\n",
            )
            for source in mutations:
                execution.write_text(source, encoding="utf-8")
                with self.subTest(source=source[-100:]):
                    self.assertIn("opaque-driver-contract", rules(self.check(root)))

    def test_public_driver_return_is_limited_to_ticket_entry_points(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub fn bypass() -> SendDriver { todo!() }\n",
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_task_subscription_and_managed_drivers_cannot_expose_detach(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/task.rs"
            runtime.write_text(
                "pub struct Task<T>(T);\n"
                "impl<T> Task<T> { pub fn detach(self) {} }\n",
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_dispatcher_and_future_spawner_are_unsafe_trust_boundaries(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            execution = root / "crates/fret-runtime/src/execution.rs"
            execution_source = execution.read_text(encoding="utf-8")
            execution.write_text(
                execution_source.replace(
                    "pub unsafe trait Dispatcher", "pub trait Dispatcher"
                ),
                encoding="utf-8",
            )
            self.assertIn("dispatcher-contract", rules(self.check(root)))

            execution.write_text(execution_source, encoding="utf-8")
            executor = root / "ecosystem/fret-executor/src/lib.rs"
            executor.write_text(
                EXECUTOR_SOURCE.replace(
                    "pub unsafe trait FutureSpawner", "pub trait FutureSpawner"
                ),
                encoding="utf-8",
            )
            self.assertIn("future-spawner-contract", rules(self.check(root)))

    def test_trusted_execution_traits_reject_additional_escape_methods(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            execution = root / "crates/fret-runtime/src/execution.rs"
            execution_source = execution.read_text(encoding="utf-8")
            execution.write_text(
                execution_source.replace(
                    "fn exec_capabilities(&self) -> ExecCapabilities;",
                    "fn exec_capabilities(&self) -> ExecCapabilities;\n"
                    "fn dispatch_unmanaged(&self, task: Runnable);",
                ),
                encoding="utf-8",
            )
            self.assertIn("dispatcher-contract", rules(self.check(root)))

            execution.write_text(execution_source, encoding="utf-8")
            executor = root / "ecosystem/fret-executor/src/lib.rs"
            executor.write_text(
                EXECUTOR_SOURCE.replace(
                    "fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed>;",
                    "fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed>;\n"
                    "fn spawn_unmanaged(&self);",
                    1,
                ),
                encoding="utf-8",
            )
            self.assertIn("future-spawner-contract", rules(self.check(root)))

    def test_required_contract_items_cannot_be_cfg_gated(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            executor = root / "ecosystem/fret-executor/src/lib.rs"
            for attribute in ("#[cfg(test)]", "#[cfg_attr(test, allow(dead_code))]"):
                executor.write_text(
                    EXECUTOR_SOURCE.replace(
                        "pub unsafe trait FutureSpawner",
                        f"{attribute}\npub unsafe trait FutureSpawner",
                    ),
                    encoding="utf-8",
                )
                with self.subTest(attribute=attribute):
                    self.assertIn("future-spawner-contract", rules(self.check(root)))

    def test_comments_cannot_replace_the_future_spawner_trait_contract(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            executor = root / "ecosystem/fret-executor/src/lib.rs"
            executor.write_text(
                "// pub trait FutureSpawner { fn begin_close(&self); }\n"
                "pub struct TaskTicket; pub struct BackgroundTask; pub struct InboxSender;\n",
                encoding="utf-8",
            )
            self.assertIn("future-spawner-contract", rules(self.check(root)))

    def test_cfg_test_trait_cannot_replace_the_production_contract(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            executor = root / "ecosystem/fret-executor/src/lib.rs"
            executor.write_text(
                EXECUTOR_SOURCE.replace(
                    "pub unsafe trait FutureSpawner",
                    "#[cfg(test)] mod spoof { pub unsafe trait FutureSpawner",
                )
                + "}\n",
                encoding="utf-8",
            )
            self.assertIn("future-spawner-contract", rules(self.check(root)))

    def test_comments_and_literals_do_not_create_false_runtime_violations(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                '// BackgroundTask value.detach()\n'
                'const NOTE: &str = r#"FutureSpawnerHandle .detach()"#;\n'
                "pub struct TaskTicket;\n",
                encoding="utf-8",
            )
            self.assertEqual([], self.check(root))

    def test_mixed_adapter_must_contain_both_vnext_and_legacy_surfaces(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            executor = root / "ecosystem/fret-executor/src/lib.rs"
            executor.write_text(
                EXECUTOR_SOURCE.replace("pub struct BackgroundTask;", ""),
                encoding="utf-8",
            )
            self.assertIn("mixed-adapter-contract", rules(self.check(root)))

    def test_runtime_metadata_cannot_depend_on_legacy_packages(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            metadata = deepcopy(metadata_for(root))
            runtime = next(
                package
                for package in metadata["packages"]
                if package["name"] == "fret-runtime"
            )
            runtime["dependencies"].append({"name": "fret-query"})
            self.assertIn(
                "runtime-legacy-dependency",
                rules(self.check(root, metadata=metadata)),
            )


if __name__ == "__main__":
    unittest.main()
