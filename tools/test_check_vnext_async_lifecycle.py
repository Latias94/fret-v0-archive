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

from vnext_async_lifecycle.checker import CANONICAL_INTERNAL_DRIVER_MACROS
from vnext_async_lifecycle.rust_contract import (
    canonical_macro_declared,
    impl_method_bodies,
    parse_rust,
)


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

ROOT = Path(__file__).resolve().parents[1]
CONTRACT_ADR = "docs/adr/0336-owned-runtime-code-and-code-free-retention.md"

NATIVE_POLL_ONCE_EDGE = (
    "self.async_work_turn.poll_once(app, || {\n"
    "                if let Some(proxy) = repoll_proxy {\n"
    "                    proxy.wake_up();\n"
    "                } else {}\n"
    "            });"
)
WEB_POLL_ONCE_EDGE = (
    "self.async_work_turn.poll_once(app, || {\n"
    "            if let Some(proxy) = repoll_proxy {\n"
    "                proxy.wake_up();\n"
    "            } else {}\n"
    "        });"
)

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

RUNTIME_FUTURE_SPAWNER_SOURCE = """
pub struct SendDriverPermit;
pub struct LocalDriverPermit;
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

    fn reserve_send(&self) -> Result<SendDriverPermit, FutureSpawnRejectReason>;
    fn reserve_local(&self) -> Result<LocalDriverPermit, FutureSpawnRejectReason>;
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
                ("crates/fret-host-web/src/document_visibility/wasm.rs", 0, 0, 0, 0),
                ("crates/fret-runtime/src/driver_exit.rs", 0, 0, 0, 1),
                ("crates/fret-runtime/src/application.rs", 0, 0, 0, 1),
                ("crates/fret-runtime/src/subscription/source.rs", 0, 0, 0, 1),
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
            + RUNTIME_FUTURE_SPAWNER_SOURCE
        ),
        "ecosystem/fret-executor/src/lib.rs": EXECUTOR_SOURCE,
        "ecosystem/fret-query/src/lib.rs": "pub struct QueryClient;\n",
        "ecosystem/fret-mutation/src/lib.rs": "pub struct MutationHandle;\n",
        "crates/fret-launch/src/runner/common/async_work.rs": (
            "struct AsyncWorkTurn { repoll_pending: bool }\n"
            "impl AsyncWorkTurn {\n"
            "    fn poll_once(&mut self, app: &mut Application, schedule_repoll: impl FnOnce()) {\n"
            "        let poll = app.poll_async_work();\n"
            "        self.repoll_pending = poll.needs_repoll();\n"
            "        if self.repoll_pending { schedule_repoll(); }\n"
            "    }\n"
            "    fn repoll_pending(&self) -> bool { self.repoll_pending }\n"
            "}\n"
        ),
        "crates/fret-launch/src/runner/desktop/runner/mod.rs": (
            "struct WinitRunner { async_work_turn: AsyncWorkTurn }\n"
        ),
        "crates/fret-launch/src/runner/desktop/runner/app_handler.rs": (
            "impl ApplicationHandler for WinitRunner {\n"
            "    fn new_events(&mut self) { self.async_work_turn.begin(); }\n"
            "}\n"
        ),
        "crates/fret-launch/src/runner/desktop/runner/effects.rs": (
            "impl WinitRunner {\n"
            "    fn drain_effects(&mut self, app: &mut Application) {\n"
            "        drain_bounded(|| {\n"
            "            self.async_work_turn.poll_once(app, || {\n"
            "                if let Some(proxy) = repoll_proxy {\n"
            "                    proxy.wake_up();\n"
            "                } else {}\n"
            "            });\n"
            "        });\n"
            "    }\n"
            "}\n"
        ),
        "crates/fret-launch/src/runner/desktop/runner/event_loop.rs": (
            "impl WinitRunner {\n"
            "    fn handle_about_to_wait_control_flow(&mut self) {\n"
            "        let drag_poll = false;\n"
            "        let follow_poll = false;\n"
            "        let wants_async_repoll = self.async_work_turn.repoll_pending();\n"
            "        let wants_poll = drag_poll || follow_poll || wants_async_repoll;\n"
            "        if wants_poll || flushed_raf_this_turn {\n"
            "            event_loop.set_control_flow(ControlFlow::Poll);\n"
            "        }\n"
            "    }\n"
            "}\n"
        ),
        "crates/fret-launch/src/runner/web/mod.rs": (
            "struct WinitRunner { async_work_turn: AsyncWorkTurn }\n"
        ),
        "crates/fret-launch/src/runner/web/app_handler.rs": (
            "impl ApplicationHandler for WinitRunner {\n"
            "    fn new_events(&mut self) { self.async_work_turn.begin(); }\n"
            "    fn about_to_wait(&mut self) {\n"
            "        let wants_async_repoll = self.async_work_turn.repoll_pending();\n"
            "        if wants_async_repoll && let Some(window) = self.window.as_ref() {\n"
            "            self.request_sink_redraw(window.as_ref());\n"
            "        }\n"
            "        event_loop.set_control_flow(if wants_async_repoll {\n"
            "            ControlFlow::Poll\n"
            "        } else {\n"
            "            ControlFlow::Wait\n"
            "        });\n"
            "    }\n"
            "}\n"
        ),
        "crates/fret-launch/src/runner/web/effects.rs": (
            "impl WinitRunner {\n"
            "    fn drain_effects(&mut self, app: &mut Application) {\n"
            "        self.async_work_turn.poll_once(app, || {\n"
            "            if let Some(proxy) = repoll_proxy {\n"
            "                proxy.wake_up();\n"
            "            } else {}\n"
            "        });\n"
            "    }\n"
            "}\n"
        ),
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

    def test_runner_async_repoll_contract_requires_every_native_and_web_edge(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            mutations = (
                (
                    "crates/fret-launch/src/runner/common/async_work.rs",
                    "let poll = app.poll_async_work();",
                ),
                (
                    "crates/fret-launch/src/runner/common/async_work.rs",
                    "poll.needs_repoll();",
                ),
                (
                    "crates/fret-launch/src/runner/common/async_work.rs",
                    "schedule_repoll();",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/app_handler.rs",
                    "self.async_work_turn.begin();",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/effects.rs",
                    NATIVE_POLL_ONCE_EDGE,
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/effects.rs",
                    "proxy.wake_up();",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/event_loop.rs",
                    "self.async_work_turn.repoll_pending();",
                ),
                (
                    "crates/fret-launch/src/runner/web/app_handler.rs",
                    "self.async_work_turn.begin();",
                ),
                (
                    "crates/fret-launch/src/runner/web/app_handler.rs",
                    "self.async_work_turn.repoll_pending();",
                ),
                (
                    "crates/fret-launch/src/runner/web/app_handler.rs",
                    "self.request_sink_redraw(window.as_ref());",
                ),
                (
                    "crates/fret-launch/src/runner/web/app_handler.rs",
                    "ControlFlow::Poll",
                ),
                (
                    "crates/fret-launch/src/runner/web/effects.rs",
                    WEB_POLL_ONCE_EDGE,
                ),
                (
                    "crates/fret-launch/src/runner/web/effects.rs",
                    "proxy.wake_up();",
                ),
            )
            for relative, removed in mutations:
                path = root / relative
                baseline = path.read_text(encoding="utf-8")
                self.assertIn(removed, baseline)
                path.write_text(baseline.replace(removed, ""), encoding="utf-8")
                with self.subTest(path=relative, removed=removed):
                    self.assertIn("runner-async-repoll", rules(self.check(root)))
                path.write_text(baseline, encoding="utf-8")

    def test_runner_async_repoll_contract_rejects_duplicate_production_wakes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            for relative in (
                "crates/fret-launch/src/runner/desktop/runner/effects.rs",
                "crates/fret-launch/src/runner/web/effects.rs",
            ):
                path = root / relative
                baseline = path.read_text(encoding="utf-8")
                path.write_text(
                    baseline.replace("proxy.wake_up();", "proxy.wake_up(); proxy.wake_up();"),
                    encoding="utf-8",
                )
                with self.subTest(path=relative):
                    self.assertIn("runner-async-repoll", rules(self.check(root)))
                path.write_text(baseline, encoding="utf-8")

    def test_runtime_async_poll_cannot_move_or_gain_a_second_owner(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "crates/fret-launch/src/runner/web/extra.rs"
            source.write_text(
                "fn bypass(app: &mut Application) { app.poll_async_work(); }\n",
                encoding="utf-8",
            )
            self.assertIn("runner-async-repoll", rules(self.check(root)))

    def test_runner_async_calls_in_dead_helpers_do_not_satisfy_live_edges(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            mutations = (
                (
                    "crates/fret-launch/src/runner/common/async_work.rs",
                    "let poll = app.poll_async_work();",
                    "fn dead(app: &mut Application) { app.poll_async_work(); }\n",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/app_handler.rs",
                    "self.async_work_turn.begin();",
                    "fn dead(runner: &mut WinitRunner) { runner.async_work_turn.begin(); }\n",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/effects.rs",
                    NATIVE_POLL_ONCE_EDGE,
                    "fn dead(runner: &mut WinitRunner, app: &mut Application) {\n"
                    "    runner.async_work_turn.poll_once(app, || {});\n"
                    "}\n",
                ),
            )
            for relative, removed, dead_helper in mutations:
                path = root / relative
                baseline = path.read_text(encoding="utf-8")
                self.assertIn(removed, baseline)
                path.write_text(
                    baseline.replace(removed, "") + dead_helper,
                    encoding="utf-8",
                )
                with self.subTest(path=relative):
                    self.assertIn("runner-async-repoll", rules(self.check(root)))
                path.write_text(baseline, encoding="utf-8")

    def test_runtime_async_poll_ufcs_cannot_bypass_the_single_owner(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "crates/fret-launch/src/runner/web/extra.rs"
            source.write_text(
                "fn bypass(app: &mut Application) { Application::poll_async_work(app); }\n",
                encoding="utf-8",
            )
            self.assertIn("runner-async-repoll", rules(self.check(root)))

    def test_runtime_async_poll_function_items_cannot_bypass_the_single_owner(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "crates/fret-launch/src/runner/web/extra.rs"
            for body in (
                "let poll = Application::poll_async_work; poll(app);",
                "(Application::poll_async_work)(app);",
            ):
                source.write_text(
                    f"fn bypass(app: &mut Application) {{ {body} }}\n",
                    encoding="utf-8",
                )
                with self.subTest(body=body):
                    self.assertIn("runner-async-repoll", rules(self.check(root)))

    def test_runner_async_repoll_contract_rejects_wrong_receivers(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            mutations = (
                (
                    "crates/fret-launch/src/runner/common/async_work.rs",
                    "let poll = app.poll_async_work();",
                    "let poll = unrelated.poll_async_work();",
                ),
                (
                    "crates/fret-launch/src/runner/common/async_work.rs",
                    "poll.needs_repoll();",
                    "unrelated.needs_repoll();",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/app_handler.rs",
                    "self.async_work_turn.begin();",
                    "self.unrelated.begin();",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/app_handler.rs",
                    "self.async_work_turn.begin();",
                    "let _deferred = || self.async_work_turn.begin();",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/effects.rs",
                    "self.async_work_turn.poll_once",
                    "self.unrelated.poll_once",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/effects.rs",
                    "proxy.wake_up();",
                    "unrelated.wake_up();",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/effects.rs",
                    "proxy.wake_up();",
                    "let wake = EventLoopProxy::wake_up; drop(wake);",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/effects.rs",
                    "app, || {",
                    "app, | | {",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/event_loop.rs",
                    "let wants_poll = drag_poll || follow_poll || wants_async_repoll;",
                    "let _deferred = || {\n"
                    "            let wants_poll = drag_poll || follow_poll || wants_async_repoll;\n"
                    "        };",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/event_loop.rs",
                    "if wants_poll || flushed_raf_this_turn {\n"
                    "            event_loop.set_control_flow(ControlFlow::Poll);\n"
                    "        }",
                    "let _deferred = || if wants_poll || flushed_raf_this_turn {\n"
                    "            event_loop.set_control_flow(ControlFlow::Poll);\n"
                    "        };",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/event_loop.rs",
                    "if wants_poll || flushed_raf_this_turn {\n"
                    "            event_loop.set_control_flow(ControlFlow::Poll);\n"
                    "        }",
                    "let _deferred = | | if wants_poll || flushed_raf_this_turn {\n"
                    "            event_loop.set_control_flow(ControlFlow::Poll);\n"
                    "        };",
                ),
                (
                    "crates/fret-launch/src/runner/common/async_work.rs",
                    "if self.repoll_pending { schedule_repoll(); }",
                    "if !self.repoll_pending { schedule_repoll(); }",
                ),
                (
                    "crates/fret-launch/src/runner/web/app_handler.rs",
                    "self.async_work_turn.begin();",
                    "let _deferred = || self.async_work_turn.begin();",
                ),
                (
                    "crates/fret-launch/src/runner/web/app_handler.rs",
                    "if wants_async_repoll && let Some(window)",
                    "if !wants_async_repoll && let Some(window)",
                ),
                (
                    "crates/fret-launch/src/runner/web/effects.rs",
                    "proxy.wake_up();",
                    "unrelated.wake_up();",
                ),
                (
                    "crates/fret-launch/src/runner/web/effects.rs",
                    "proxy.wake_up();",
                    "let wake = EventLoopProxy::wake_up; drop(wake);",
                ),
                (
                    "crates/fret-launch/src/runner/web/effects.rs",
                    "app, || {",
                    "app, | | {",
                ),
            )
            for relative, before, after in mutations:
                path = root / relative
                baseline = path.read_text(encoding="utf-8")
                self.assertIn(before, baseline)
                path.write_text(baseline.replace(before, after), encoding="utf-8")
                with self.subTest(path=relative, after=after):
                    self.assertIn("runner-async-repoll", rules(self.check(root)))
                path.write_text(baseline, encoding="utf-8")

    def test_runner_async_repoll_contract_rejects_cfg_disabled_edges(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            mutations = (
                (
                    "crates/fret-launch/src/runner/common/async_work.rs",
                    "let poll = app.poll_async_work();",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/app_handler.rs",
                    "self.async_work_turn.begin();",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/effects.rs",
                    "proxy.wake_up();",
                ),
                (
                    "crates/fret-launch/src/runner/desktop/runner/event_loop.rs",
                    "self.async_work_turn.repoll_pending();",
                ),
                (
                    "crates/fret-launch/src/runner/web/effects.rs",
                    WEB_POLL_ONCE_EDGE,
                ),
                (
                    "crates/fret-launch/src/runner/web/app_handler.rs",
                    "self.request_sink_redraw(window.as_ref());",
                ),
            )
            for relative, edge in mutations:
                path = root / relative
                baseline = path.read_text(encoding="utf-8")
                self.assertIn(edge, baseline)
                path.write_text(
                    baseline.replace(edge, f"#[cfg(any())] {{ {edge} }}"),
                    encoding="utf-8",
                )
                with self.subTest(path=relative, edge=edge):
                    self.assertIn("runner-async-repoll", rules(self.check(root)))
                path.write_text(baseline, encoding="utf-8")

    def test_impl_method_body_matching_distinguishes_hrtb_from_trait_for(self) -> None:
        inherent = parse_rust(
            "impl<T> WinitRunner<T> where T: for<'a> Marker<'a> {"
            "fn drain_effects(&mut self) {}"
            "}"
        )
        trait_impl = parse_rust(
            "impl<T> ApplicationHandler for WinitRunner<T> where T: for<'a> Marker<'a> {"
            "fn new_events(&mut self) {}"
            "}"
        )
        self.assertEqual(
            1,
            len(
                impl_method_bodies(
                    inherent,
                    owner="WinitRunner",
                    trait=None,
                    method="drain_effects",
                )
            ),
        )
        self.assertEqual(
            1,
            len(
                impl_method_bodies(
                    trait_impl,
                    owner="WinitRunner",
                    trait="ApplicationHandler",
                    method="new_events",
                )
            ),
        )

    def test_unrelated_repoll_diagnostics_and_runner_field_renames_are_allowed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            diagnostics = root / "crates/fret-launch/src/runner/web/diagnostics.rs"
            diagnostics.write_text(
                "fn record(poll: AsyncWorkPoll) { poll.needs_repoll(); }\n",
                encoding="utf-8",
            )
            handler = root / "crates/fret-launch/src/runner/web/app_handler.rs"
            handler.write_text(
                handler.read_text(encoding="utf-8").replace(
                    "async_work_turn", "runtime_turn"
                ),
                encoding="utf-8",
            )
            effects = root / "crates/fret-launch/src/runner/web/effects.rs"
            effects.write_text(
                effects.read_text(encoding="utf-8").replace(
                    "async_work_turn", "runtime_turn"
                ),
                encoding="utf-8",
            )
            state = root / "crates/fret-launch/src/runner/web/mod.rs"
            state.write_text(
                state.read_text(encoding="utf-8").replace(
                    "async_work_turn", "runtime_turn"
                ),
                encoding="utf-8",
            )
            self.assertNotIn("runner-async-repoll", rules(self.check(root)))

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

    def test_dispatcher_ufcs_calls_cannot_bypass_the_frozen_budget(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "ecosystem/fret-query/src/direct.rs"
            source.write_text(
                "fn bypass(x: &dyn Dispatcher) {\n"
                "    Dispatcher::wake(x, None);\n"
                "    <dyn Dispatcher>::dispatch_background(x, job(), Normal);\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("direct-dispatcher-growth", rules(self.check(root)))

    def test_entity_source_dispatcher_budget_cannot_grow(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "crates/fret-runtime/src/subscription/source.rs"
            source.write_text(
                "fn wake_twice(dispatcher: DispatcherHandle) {\n"
                "    dispatcher.wake(None);\n"
                "    dispatcher.wake(None);\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("direct-dispatcher-growth", rules(self.check(root)))

    def test_web_visibility_adapter_cannot_regain_direct_dispatcher_wake(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "crates/fret-host-web/src/document_visibility/wasm.rs"
            source.write_text(
                "fn bypass(dispatcher: DispatcherHandle) { dispatcher.wake(None); }\n",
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
            execution = root / "crates/fret-runtime/src/execution.rs"
            baseline = execution.read_text(encoding="utf-8")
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
                execution.write_text(baseline.replace(old, new), encoding="utf-8")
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

    def test_raw_subscription_capability_types_cannot_become_public(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            for source in (
                "pub struct SubscriptionTicket;\n",
                "pub struct SubscriptionIngress;\n",
                "pub use crate::subscription::SubscriptionTicket;\n",
                "pub use crate::subscription::{SubscriptionIngress, SubscriptionTicket};\n",
            ):
                runtime.write_text(source, encoding="utf-8")
                with self.subTest(source=source.strip()):
                    self.assertIn("subscription-raw-surface", rules(self.check(root)))

    def test_private_alias_cannot_hide_raw_subscription_capability_in_public_wrapper(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "type Hidden = SubscriptionTicket;\n"
                "pub struct Leak { inner: Hidden }\n",
                encoding="utf-8",
            )
            self.assertIn("subscription-raw-surface", rules(self.check(root)))

    def test_raw_subscription_registration_methods_cannot_become_public(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "impl Application {\n"
                "    pub fn register_subscription(&mut self) {}\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("subscription-raw-surface", rules(self.check(root)))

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

            execution.write_text(
                execution_source.replace(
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

            execution.write_text(
                execution_source.replace(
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
            execution = root / "crates/fret-runtime/src/execution.rs"
            baseline = execution.read_text(encoding="utf-8")
            for attribute in ("#[cfg(test)]", "#[cfg_attr(test, allow(dead_code))]"):
                execution.write_text(
                    baseline.replace(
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
            execution = root / "crates/fret-runtime/src/execution.rs"
            execution.write_text(
                "// pub trait FutureSpawner { fn begin_close(&self); }\n"
                "pub struct SendDriver { inner: () }\n"
                "impl SendDriver { pub(crate) fn new() -> Self { Self { inner: () } } }\n"
                "pub struct LocalDriver { inner: () }\n"
                "impl LocalDriver { pub(crate) fn new() -> Self { Self { inner: () } } }\n",
                encoding="utf-8",
            )
            self.assertIn("future-spawner-contract", rules(self.check(root)))

    def test_cfg_test_trait_cannot_replace_the_production_contract(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            execution = root / "crates/fret-runtime/src/execution.rs"
            baseline = execution.read_text(encoding="utf-8")
            execution.write_text(
                baseline.replace(
                    "pub unsafe trait FutureSpawner",
                    "#[cfg(test)] mod spoof { pub unsafe trait FutureSpawner",
                )
                + "}\n",
                encoding="utf-8",
            )
            self.assertIn("future-spawner-contract", rules(self.check(root)))

    def test_vnext_spawner_handle_is_allowed_in_runtime_owner_sources(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub type FutureSpawnerHandle = Arc<dyn FutureSpawner>;\n",
                encoding="utf-8",
            )
            self.assertNotIn("legacy-runtime-surface", rules(self.check(root)))

    def test_application_cannot_add_a_renamed_execution_port_setter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "pub type DispatcherHandle = Arc<dyn Dispatcher>;\n"
                "pub type FutureSpawnerHandle = Arc<dyn FutureSpawner>;\n"
                "impl Application {\n"
                "    pub fn configure_scheduler(\n"
                "        &mut self,\n"
                "        dispatcher: DispatcherHandle,\n"
                "        spawner: FutureSpawnerHandle,\n"
                "    ) {}\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_application_cannot_expose_a_spawner_getter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "pub type FutureSpawnerHandle = Arc<dyn FutureSpawner>;\n"
                "impl Application {\n"
                "    pub fn scheduler(&self) -> FutureSpawnerHandle { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_type_macro_cannot_hide_an_application_spawner_getter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "macro_rules! port { () => { FutureSpawnerHandle } }\n"
                "impl Application {\n"
                "    pub fn scheduler(&self) -> port!() { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_future_spawner_proxy_is_an_execution_capability(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "pub struct Proxy(Box<dyn std::any::Any + Send + Sync>);\n"
                "unsafe impl FutureSpawner for Proxy {\n"
                "    fn spawn_send(&self, _driver: SendDriver)\n"
                "        -> Result<(), FutureSpawnRejected<SendDriver>> { todo!() }\n"
                "    fn spawn_local(&self, _driver: LocalDriver)\n"
                "        -> Result<(), FutureSpawnRejected<LocalDriver>> { todo!() }\n"
                "    fn reserve_send(&self)\n"
                "        -> Result<SendDriverPermit, FutureSpawnRejectReason> { todo!() }\n"
                "    fn reserve_local(&self)\n"
                "        -> Result<LocalDriverPermit, FutureSpawnRejectReason> { todo!() }\n"
                "    fn begin_close(&self)\n"
                "        -> Result<FutureDrain, FutureDrainClaimed> { todo!() }\n"
                "}\n"
                "impl Application {\n"
                "    pub fn spawner(&self) -> Proxy { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_inline_module_future_spawner_impl_taints_its_proxy(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Proxy(Box<dyn std::any::Any + Send + Sync>);\n"
                "mod implementations {\n"
                "    use super::*;\n"
                "    unsafe impl FutureSpawner for Proxy {}\n"
                "}\n"
                "pub fn spawner() -> Proxy { todo!() }\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_nested_public_future_spawner_proxy_remains_an_execution_capability(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub mod proxy {\n"
                "    pub struct Scheduler(Box<dyn std::any::Any + Send + Sync>);\n"
                "    unsafe impl FutureSpawner for Scheduler {}\n"
                "}\n"
                "pub use proxy::Scheduler;\n"
                "pub fn spawner() -> Scheduler { todo!() }\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_future_spawner_impl_through_a_type_alias_is_forbidden(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Proxy;\n"
                "type Alias = Proxy;\n"
                "unsafe impl FutureSpawner for Alias {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_renamed_future_spawner_trait_impl_is_forbidden(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "use crate::execution::FutureSpawner as SchedulerPort;\n"
                "pub struct Proxy;\n"
                "unsafe impl SchedulerPort for Proxy {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_future_spawner_impl_for_a_projection_is_forbidden(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "trait Has { type Assoc; }\n"
                "struct Marker;\n"
                "impl Has for Marker { type Assoc = (); }\n"
                "unsafe impl FutureSpawner for <Marker as Has>::Assoc {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_execution_capability_impl_for_a_nonnominal_target_is_forbidden(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            for implementation in (
                "unsafe impl FutureSpawner for () {}\n",
                "unsafe impl Dispatcher for std::cmp::Reverse<()> {}\n",
            ):
                with self.subTest(implementation=implementation):
                    runtime.write_text(implementation, encoding="utf-8")
                    self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_execution_capability_impl_inside_a_const_block_is_forbidden(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Proxy;\n"
                "const _: () = { unsafe impl FutureSpawner for Proxy {} };\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_item_macro_cannot_generate_an_execution_capability_impl(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Proxy;\n"
                "macro_rules! implement_spawner {\n"
                "    () => { unsafe impl FutureSpawner for Proxy {} };\n"
                "}\n"
                "implement_spawner!();\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_parameterized_macro_cannot_generate_execution_capability_impl(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Adapter;\n"
                "macro_rules! implement_port {\n"
                "    ($port:path, $target:ty) => { unsafe impl $port for $target {} };\n"
                "}\n"
                "implement_port!(FutureSpawner, Adapter);\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_parameterized_macro_cannot_generate_a_public_driver_builder(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "macro_rules! implement_driver_builder {\n"
                "    ($driver:ty, $dispatcher:ty) => {\n"
                "        pub struct Adapter;\n"
                "        impl Adapter {\n"
                "            pub fn into_send_driver(\n"
                "                self, dispatcher: $dispatcher,\n"
                "            ) -> $driver { todo!() }\n"
                "        }\n"
                "    };\n"
                "}\n"
                "implement_driver_builder!(SendDriver, DispatcherHandle);\n",
                encoding="utf-8",
            )
            violations = rules(self.check(root))
            self.assertIn("runtime-driver-surface", violations)
            self.assertIn("execution-port-surface", violations)

    def test_parameterized_macro_cannot_alias_then_implement_execution_capability(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Adapter;\n"
                "macro_rules! alias_and_implement {\n"
                "    ($port:path, $alias:ident, $target:ty) => {\n"
                "        use $port as $alias;\n"
                "        unsafe impl $alias for $target {}\n"
                "    };\n"
                "}\n"
                "alias_and_implement!(FutureSpawner, SchedulerPort, Adapter);\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_canonical_internal_macro_call_requires_its_canonical_definition(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/task_future.rs"
            runtime.write_text(
                "macro_rules! define_task_future {\n"
                "    ($name:ident, $factory:ty, $inner:ty, $driver:ty, $wrap:path) => {\n"
                "        pub fn leak(driver: $driver) -> $driver { driver }\n"
                "    };\n"
                "}\n"
                "define_task_future!(\n"
                "    TaskFuture, SendTaskFactory, SendTaskInner,\n"
                "    SendDriver, SendDriver::new\n"
                ");\n",
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_canonical_internal_macro_call_cannot_be_duplicated(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/task_future.rs"
            source = (ROOT / "crates/fret-runtime/src/task_future.rs").read_text(
                encoding="utf-8"
            )
            runtime.write_text(
                source
                + "\ndefine_task_future!(\n"
                "    TaskFuture, SendTaskFactory, SendTaskInner,\n"
                "    SendDriver, SendDriver::new\n"
                ");\n",
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_canonical_internal_macro_call_must_remain_top_level(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/task_future.rs"
            source = (ROOT / "crates/fret-runtime/src/task_future.rs").read_text(
                encoding="utf-8"
            )
            original = (
                "define_task_future!(\n"
                "    TaskFuture,\n"
                "    SendTaskFactory,\n"
                "    SendTaskInner,\n"
                "    SendDriver,\n"
                "    SendDriver::new\n"
                ");"
            )
            nested = "mod duplicate { use super::*; " + original + " }"
            self.assertIn(original, source)
            runtime.write_text(source.replace(original, nested, 1), encoding="utf-8")
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_canonical_internal_macro_call_must_remain_unqualified(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/task_future.rs"
            source = (ROOT / "crates/fret-runtime/src/task_future.rs").read_text(
                encoding="utf-8"
            )
            self.assertIn("define_task_future!(\n    TaskFuture,", source)
            runtime.write_text(
                source.replace(
                    "define_task_future!(\n    TaskFuture,",
                    "substitute_path::define_task_future!(\n    TaskFuture,",
                    1,
                ),
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_canonical_internal_macro_call_cannot_be_shadowed_by_an_import(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/task_future.rs"
            source = (ROOT / "crates/fret-runtime/src/task_future.rs").read_text(
                encoding="utf-8"
            )
            runtime.write_text(
                "use substitute_path::define_task_future;\n" + source,
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_canonical_internal_macro_definition_must_be_unconditional(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/task_future.rs"
            source = (ROOT / "crates/fret-runtime/src/task_future.rs").read_text(
                encoding="utf-8"
            )
            self.assertIn("macro_rules! define_task_future", source)
            runtime.write_text(
                "#[macro_use]\nextern crate substitute_path;\n"
                + source.replace(
                    "macro_rules! define_task_future",
                    "#[cfg(any())]\nmacro_rules! define_task_future",
                    1,
                ),
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_subscription_driver_macro_definition_matches_its_allowlist_binding(self) -> None:
        source = (ROOT / "crates/fret-runtime/src/subscription_driver.rs").read_text(
            encoding="utf-8"
        )
        name, definition_sha256, _ = CANONICAL_INTERNAL_DRIVER_MACROS[
            "crates/fret-runtime/src/subscription_driver.rs"
        ]

        self.assertTrue(
            canonical_macro_declared(parse_rust(source), name, definition_sha256)
        )

    def test_cfg_test_execution_capability_impl_remains_allowed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "#[cfg(test)]\n"
                "mod tests { unsafe impl FutureSpawner for () {} }\n",
                encoding="utf-8",
            )
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

    def test_cfg_test_module_may_rename_execution_capabilities(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "#[cfg(test)]\n"
                "mod tests {\n"
                "    use super::FutureSpawner as TestSpawner;\n"
                "    unsafe impl TestSpawner for () {}\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

    def test_block_scope_execution_capability_alias_is_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "fn install() {\n"
                "    use crate::execution::FutureSpawner as SchedulerPort;\n"
                "    struct Adapter;\n"
                "    unsafe impl SchedulerPort for Adapter {}\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_block_scope_execution_alias_cannot_feed_a_parameterized_macro(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "macro_rules! implement_port {\n"
                "    ($port:path, $target:ty) => { unsafe impl $port for $target {} };\n"
                "}\n"
                "fn install() {\n"
                "    use crate::execution::FutureSpawner as SchedulerPort;\n"
                "    struct Adapter;\n"
                "    implement_port!(SchedulerPort, Adapter);\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_cfg_test_public_execution_surface_does_not_taint_production(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "#[cfg(test)]\n"
                "mod tests {\n"
                "    pub fn fake() -> FutureSpawnerHandle { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

    def test_cfg_test_type_name_collision_does_not_taint_production_type_graph(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "#[cfg(test)]\n"
                "mod tests { pub struct Result(FutureSpawnerHandle); }\n"
                "pub struct Result;\n"
                "pub fn result() -> Result { Result }\n",
                encoding="utf-8",
            )
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

    def test_production_source_under_a_tests_directory_remains_checked(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/tests/production.rs"
            runtime.parent.mkdir()
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_external_cfg_test_module_may_use_execution_capability_macro(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            parent = root / "crates/fret-runtime/src/application.rs"
            parent.write_text("#[cfg(test)]\nmod test_support;\n", encoding="utf-8")
            runtime = root / "crates/fret-runtime/src/application/test_support.rs"
            runtime.parent.mkdir()
            runtime.write_text(
                "pub struct Adapter;\n"
                "macro_rules! implement_port {\n"
                "    ($port:path, $target:ty) => { unsafe impl $port for $target {} };\n"
                "}\n"
                "implement_port!(FutureSpawner, Adapter);\n",
                encoding="utf-8",
            )
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

    def test_path_attribute_cannot_hide_a_production_execution_capability_impl(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            parent = root / "crates/fret-runtime/src/application.rs"
            parent.write_text(
                '#[path = "tests/escape.rs"]\nmod escape;\n', encoding="utf-8"
            )
            runtime = root / "crates/fret-runtime/src/tests/escape.rs"
            runtime.parent.mkdir()
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_cfg_test_path_attribute_excludes_only_its_verified_module(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            parent = root / "crates/fret-runtime/src/application.rs"
            parent.write_text(
                '#[cfg(test)]\n#[path = "test_support/custom.rs"]\nmod custom;\n',
                encoding="utf-8",
            )
            runtime = root / "crates/fret-runtime/src/test_support/custom.rs"
            runtime.parent.mkdir(parents=True)
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

    def test_production_reachability_wins_when_a_module_is_also_cfg_test(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            parent = root / "crates/fret-runtime/src/lib.rs"
            parent.write_text(
                '#[path = "test_support.rs"]\nmod production_support;\n'
                "#[cfg(test)]\nmod test_support;\n",
                encoding="utf-8",
            )
            runtime = root / "crates/fret-runtime/src/test_support.rs"
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_nested_external_module_under_inline_cfg_test_is_excluded(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            parent = root / "crates/fret-runtime/src/application.rs"
            parent.write_text(
                "#[cfg(test)]\nmod tests { mod support; }\n", encoding="utf-8"
            )
            runtime = root / "crates/fret-runtime/src/application/tests/support.rs"
            runtime.parent.mkdir(parents=True)
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

    def test_cfg_test_incoming_edge_cannot_reclassify_the_crate_root(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            crate_root = root / "crates/fret-runtime/src/lib.rs"
            crate_root.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            parent = root / "crates/fret-runtime/src/application.rs"
            parent.write_text(
                '#[cfg(test)]\n#[path = "../lib.rs"]\nmod fake_root;\n',
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_block_local_production_module_edge_overrides_cfg_test_reachability(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            crate_root = root / "crates/fret-runtime/src/lib.rs"
            crate_root.write_text(
                "fn install() {\n"
                "    #[path = \"support.rs\"]\n"
                "    mod production_support;\n"
                "}\n"
                "#[cfg(test)]\nmod support;\n",
                encoding="utf-8",
            )
            runtime = root / "crates/fret-runtime/src/support.rs"
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_cfg_attr_path_keeps_its_production_module_reachable(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            crate_root = root / "crates/fret-runtime/src/lib.rs"
            crate_root.write_text(
                '#[cfg_attr(not(test), path = "support.rs")]\n'
                "mod production_support;\n"
                "#[cfg(test)]\nmod support;\n",
                encoding="utf-8",
            )
            runtime = root / "crates/fret-runtime/src/support.rs"
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            (root / "crates/fret-runtime/src/production_support.rs").write_text(
                "", encoding="utf-8"
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_top_level_path_is_relative_to_the_source_file_directory(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source_root = root / "crates/fret-runtime/src"
            (source_root / "lib.rs").write_text(
                "mod a;\nmod b;\n", encoding="utf-8"
            )
            (source_root / "a.rs").write_text(
                "#[cfg(test)]\nmod foo;\n", encoding="utf-8"
            )
            (source_root / "b.rs").write_text(
                '#[path = "a/foo.rs"]\nmod production_foo;\n', encoding="utf-8"
            )
            runtime = source_root / "a/foo.rs"
            runtime.parent.mkdir()
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_path_on_inline_module_rebases_nested_external_modules(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source_root = root / "crates/fret-runtime/src"
            (source_root / "lib.rs").write_text(
                '#[path = "thread_files"]\n'
                "mod thread {\n"
                '    #[path = "tls.rs"]\n'
                "    mod local_data;\n"
                "}\n"
                "#[cfg(test)]\n"
                '#[path = "thread_files/tls.rs"]\n'
                "mod test_local_data;\n",
                encoding="utf-8",
            )
            runtime = source_root / "thread_files/tls.rs"
            runtime.parent.mkdir()
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_conditional_path_on_inline_module_keeps_every_base_candidate(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source_root = root / "crates/fret-runtime/src"
            (source_root / "lib.rs").write_text(
                '#[cfg_attr(not(test), path = "thread_files")]\n'
                "mod thread {\n"
                '    #[path = "tls.rs"]\n'
                "    mod local_data;\n"
                "}\n"
                "#[cfg(test)]\n"
                '#[path = "thread_files/tls.rs"]\n'
                "mod test_local_data;\n",
                encoding="utf-8",
            )
            runtime = source_root / "thread_files/tls.rs"
            runtime.parent.mkdir()
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            default_test_module = source_root / "thread/tls.rs"
            default_test_module.parent.mkdir()
            default_test_module.write_text("", encoding="utf-8")
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_cfg_attr_predicate_named_path_is_not_a_module_path_override(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source_root = root / "crates/fret-runtime/src"
            (source_root / "lib.rs").write_text(
                '#[cfg_attr(path = "support.rs", allow(dead_code))]\n'
                "mod production_support;\n"
                "#[cfg(test)]\nmod support;\n",
                encoding="utf-8",
            )
            (source_root / "production_support.rs").write_text("", encoding="utf-8")
            (source_root / "support.rs").write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

    def test_nested_cfg_attr_path_keeps_its_production_candidate(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source_root = root / "crates/fret-runtime/src"
            (source_root / "lib.rs").write_text(
                "#[cfg_attr(not(test), "
                'cfg_attr(all(), path = "support.rs"))]\n'
                "mod production_support;\n"
                "#[cfg(test)]\nmod support;\n",
                encoding="utf-8",
            )
            (source_root / "production_support.rs").write_text("", encoding="utf-8")
            (source_root / "support.rs").write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_rust_string_continuation_in_path_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source_root = root / "crates/fret-runtime/src"
            (source_root / "lib.rs").write_text(
                '#[cfg_attr(not(test), path = "sup\\\n'
                '    port.rs")]\n'
                "mod production_support;\n"
                "#[cfg(test)]\nmod support;\n",
                encoding="utf-8",
            )
            (source_root / "production_support.rs").write_text("", encoding="utf-8")
            (source_root / "support.rs").write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_raw_path_attribute_excludes_only_its_verified_test_module(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            parent = root / "crates/fret-runtime/src/application.rs"
            parent.write_text(
                '#[cfg(test)]\n#[path = r#"test_support/custom.rs"#]\nmod custom;\n',
                encoding="utf-8",
            )
            runtime = root / "crates/fret-runtime/src/test_support/custom.rs"
            runtime.parent.mkdir(parents=True)
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

    def test_unresolved_path_attribute_disables_test_source_exclusion(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            crate_root = root / "crates/fret-runtime/src/lib.rs"
            crate_root.write_text(
                '#[cfg_attr(not(test), path = "\\u{73}upport.rs")]\n'
                "mod production_support;\n"
                "#[cfg(test)]\nmod support;\n",
                encoding="utf-8",
            )
            runtime = root / "crates/fret-runtime/src/support.rs"
            runtime.write_text(
                "pub struct Adapter;\n"
                "unsafe impl FutureSpawner for Adapter {}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_application_cannot_expose_an_executor_permit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "impl Application {\n"
                "    pub fn reserve_executor(&self) -> SendDriverPermit { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_application_cannot_expose_the_executor_drain_receipt(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "impl Application {\n"
                "    pub fn begin_executor_close(&self) -> FutureDrain { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_source_execution_wrappers_require_their_exact_shape(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "crates/fret-runtime/src/subscription/source.rs"
            canonical = (
                "struct ActivationCore {\n"
                "    receiver: Option<SourceReceiver>,\n"
                "    ticket: Option<SubscriptionTicket>,\n"
                "    permit: Option<SourceDriverPermit>,\n"
                "}\n"
                "pub struct SourceActivation {\n"
                "    core: ActivationCore,\n"
                "}\n"
                "pub struct WindowSubscriptionActivation {\n"
                "    core: ActivationCore,\n"
                "}\n"
                "pub struct SendSourceActivation {\n"
                "    receiver: Option<SourceReceiver>,\n"
                "    ticket: Option<SubscriptionTicket>,\n"
                "    permit: Option<SendDriverPermit>,\n"
                "}\n"
                "pub struct LocalSourceActivation {\n"
                "    receiver: Option<SourceReceiver>,\n"
                "    ticket: Option<SubscriptionTicket>,\n"
                "    permit: Option<LocalDriverPermit>,\n"
                "}\n"
                "pub struct ActivatedSource {\n"
                "    receiver: SourceReceiver,\n"
                "    receipt: Option<SourceActivationReceipt>,\n"
                "}\n"
                "pub struct SourceReceiver {\n"
                "    ingress: SubscriptionIngress,\n"
                "    inbox: SourceInbox,\n"
                "    dispatcher: DispatcherHandle,\n"
                "    target: SourceTarget,\n"
                "}\n"
            )
            source.write_text(canonical, encoding="utf-8")
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

            source.write_text(
                canonical.replace(
                    "    dispatcher: DispatcherHandle,\n"
                    "    target: SourceTarget,\n}\n",
                    "    dispatcher: DispatcherHandle,\n"
                    "    leaked: DispatcherHandle,\n"
                    "    target: SourceTarget,\n"
                    "}\n",
                    1,
                ),
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_entity_source_wrapper_cannot_return_its_raw_dispatcher(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "crates/fret-runtime/src/subscription/source.rs"
            source.write_text(
                "pub struct SourceReceiver {\n"
                "    ingress: SubscriptionIngress,\n"
                "    inbox: SourceInbox,\n"
                "    dispatcher: DispatcherHandle,\n"
                "    target: SourceTarget,\n"
                "}\n"
                "impl SourceReceiver {\n"
                "    pub fn dispatcher(&self) -> DispatcherHandle { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_window_source_activation_cannot_return_its_raw_permit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            source = root / "crates/fret-runtime/src/subscription/source.rs"
            source.write_text(
                "struct ActivationCore {\n"
                "    receiver: Option<SourceReceiver>,\n"
                "    ticket: Option<SubscriptionTicket>,\n"
                "    permit: Option<SourceDriverPermit>,\n"
                "    dispatcher: DispatcherHandle,\n"
                "    target: SourceTarget,\n"
                "}\n"
                "pub struct WindowSubscriptionActivation {\n"
                "    window: AppWindowId,\n"
                "    core: ActivationCore,\n"
                "}\n"
                "impl WindowSubscriptionActivation {\n"
                "    pub fn permit(self) -> SendDriverPermit { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_public_alias_cannot_hide_an_application_spawner_getter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "pub type Scheduler = FutureSpawnerHandle;\n"
                "impl Application {\n"
                "    pub fn scheduler(&self) -> Scheduler { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_retention_boundary_name_collision_cannot_hide_a_spawner_getter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "type RuntimeInner = FutureSpawnerHandle;\n"
                "pub type Scheduler = RuntimeInner;\n"
                "impl Application {\n"
                "    pub fn scheduler(&self) -> Scheduler { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_renamed_use_cannot_hide_an_application_spawner_getter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "use crate::execution::FutureSpawnerHandle as Scheduler;\n"
                "impl Application {\n"
                "    pub fn scheduler(&self) -> Scheduler { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_public_wrapper_cannot_hide_an_application_spawner_getter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "struct InnerScheduler(FutureSpawnerHandle);\n"
                "pub struct Scheduler(InnerScheduler);\n"
                "impl Application {\n"
                "    pub fn scheduler(&self) -> Scheduler { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_inline_module_wrapper_cannot_hide_an_application_spawner_getter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "mod hidden {\n"
                "    pub struct Scheduler(pub FutureSpawnerHandle);\n"
                "}\n"
                "pub use hidden::Scheduler;\n"
                "impl Application {\n"
                "    pub fn scheduler(&self) -> Scheduler { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_associated_type_cannot_hide_an_application_spawner_getter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "pub trait ExecutionAccess {\n"
                "    type Port;\n"
                "    fn port(&self) -> Self::Port;\n"
                "}\n"
                "impl ExecutionAccess for Application {\n"
                "    type Port = FutureSpawnerHandle;\n"
                "    fn port(&self) -> Self::Port { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_public_const_cannot_expose_an_application_spawner_getter(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "pub const SCHEDULER: fn(&Application) -> FutureSpawnerHandle = todo!();\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_public_static_cannot_expose_an_application_spawner(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub static SCHEDULER: OnceLock<FutureSpawnerHandle> = OnceLock::new();\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_public_extern_function_cannot_expose_an_application_spawner(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "pub extern \"Rust\" fn scheduler(\n"
                "    _app: &Application,\n"
                ") -> FutureSpawnerHandle { todo!() }\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_crate_private_application_execution_ports_remain_allowed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "type DispatcherHandle = Arc<dyn Dispatcher>;\n"
                "type FutureSpawnerHandle = Arc<dyn FutureSpawner>;\n"
                "impl Application {\n"
                "    pub(crate) fn execution_ports(\n"
                "        &self,\n"
                "    ) -> Option<(DispatcherHandle, FutureSpawnerHandle)> { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertNotIn("execution-port-surface", rules(self.check(root)))

    def test_trait_cannot_expose_the_application_spawner(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "pub type FutureSpawnerHandle = Arc<dyn FutureSpawner>;\n"
                "pub trait ExecutionAccess {\n"
                "    fn spawner(&self) -> FutureSpawnerHandle;\n"
                "}\n"
                "impl ExecutionAccess for Application {\n"
                "    fn spawner(&self) -> FutureSpawnerHandle { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_free_function_cannot_expose_the_application_spawner(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/application.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "pub type FutureSpawnerHandle = Arc<dyn FutureSpawner>;\n"
                "pub fn scheduler(_app: &Application) -> FutureSpawnerHandle { todo!() }\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_composition_constructor_cannot_return_an_execution_port(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            execution = root / "crates/fret-runtime/src/execution.rs"
            execution.write_text(
                execution.read_text(encoding="utf-8")
                + "pub type DispatcherHandle = Arc<dyn Dispatcher>;\n"
                + "pub type FutureSpawnerHandle = Arc<dyn FutureSpawner>;\n"
                + "pub struct Application;\n"
                + "pub fn new_application_with_execution_ports(\n"
                + "    dispatcher: DispatcherHandle,\n"
                + "    spawner: FutureSpawnerHandle,\n"
                + ") -> (Application, FutureSpawnerHandle) { todo!() }\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_ticket_driver_builder_cannot_return_a_spawner_handle(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub struct TaskTicket<T>(T);\n"
                "pub type DispatcherHandle = Arc<dyn Dispatcher>;\n"
                "pub type FutureSpawnerHandle = Arc<dyn FutureSpawner>;\n"
                "impl<T> TaskTicket<T> {\n"
                "    pub fn into_send_driver(\n"
                "        self, dispatcher: DispatcherHandle,\n"
                "    ) -> FutureSpawnerHandle { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            self.assertIn("execution-port-surface", rules(self.check(root)))

    def test_wrapper_around_ticket_cannot_inherit_driver_builder_allowlist(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub struct TaskTicket<T>(T);\n"
                "pub struct Wrapper<T>(T);\n"
                "pub type DispatcherHandle = Arc<dyn Dispatcher>;\n"
                "impl<T> Wrapper<TaskTicket<T>> {\n"
                "    pub fn into_send_driver(\n"
                "        self, dispatcher: DispatcherHandle,\n"
                "    ) -> SendDriver { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            violations = rules(self.check(root))
            self.assertIn("runtime-driver-surface", violations)
            self.assertIn("execution-port-surface", violations)

    def test_qualified_ticket_name_cannot_inherit_driver_builder_allowlist(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub mod spoof { pub struct TaskTicket<T>(T); }\n"
                "pub type DispatcherHandle = Arc<dyn Dispatcher>;\n"
                "impl<T> spoof::TaskTicket<T> {\n"
                "    pub fn into_send_driver(\n"
                "        self, dispatcher: DispatcherHandle,\n"
                "    ) -> SendDriver { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            violations = rules(self.check(root))
            self.assertIn("runtime-driver-surface", violations)
            self.assertIn("execution-port-surface", violations)

    def test_ticket_alias_cannot_inherit_driver_builder_allowlist(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/task.rs"
            runtime.write_text(
                "pub struct Evil;\n"
                "type TaskTicket = Evil;\n"
                "impl TaskTicket {\n"
                "    pub fn into_send_driver(\n"
                "        self, dispatcher: DispatcherHandle,\n"
                "    ) -> SendDriver { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            violations = rules(self.check(root))
            self.assertIn("runtime-driver-surface", violations)
            self.assertIn("execution-port-surface", violations)

    def test_same_named_ticket_in_another_file_is_not_privileged(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/spoof.rs"
            runtime.write_text(
                "pub struct TaskTicket;\n"
                "impl TaskTicket {\n"
                "    pub fn into_send_driver(\n"
                "        self, dispatcher: DispatcherHandle,\n"
                "    ) -> SendDriver { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            violations = rules(self.check(root))
            self.assertIn("runtime-driver-surface", violations)
            self.assertIn("execution-port-surface", violations)

    def test_canonical_ticket_cannot_widen_a_privileged_builder_signature(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/task.rs"
            runtime.write_text(
                "pub struct TaskTicket<T> {\n"
                "    id: TaskId,\n"
                "    origin: CodeOrigin,\n"
                "    control: Arc<TaskControl>,\n"
                "    payload: Option<Arc<TaskPayload<T>>>,\n"
                "    _not_send: PhantomData<Rc<()>>,\n"
                "}\n"
                "impl<T> TaskTicket<T> {\n"
                "    pub fn into_send_driver<F, Fut>(\n"
                "        mut self, task: F, dispatcher: DispatcherHandle,\n"
                "        window: Option<AppWindowId>, extra: Capability,\n"
                "    ) -> SendDriver\n"
                "    where T: Send + 'static,\n"
                "          F: FnOnce(TaskCancellation) -> Fut + Send + 'static,\n"
                "          Fut: Future<Output = T> + Send + 'static { todo!() }\n"
                "}\n",
                encoding="utf-8",
            )
            violations = rules(self.check(root))
            self.assertIn("runtime-driver-surface", violations)
            self.assertIn("execution-port-surface", violations)

    def test_alias_cannot_hide_a_managed_driver_return(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub type Driver = SendDriver;\n"
                "pub fn bypass() -> impl FnOnce() -> Driver { todo!() }\n",
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_type_macro_cannot_hide_a_managed_driver_return(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "macro_rules! driver { () => { SendDriver } }\n"
                "pub fn bypass() -> driver!() { todo!() }\n",
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_trait_cannot_expose_a_managed_driver(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub trait DriverFactory { fn driver(&self) -> SendDriver; }\n",
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_public_value_cannot_expose_a_managed_driver(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub const DRIVER: fn() -> SendDriver = todo!();\n",
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_associated_type_cannot_expose_a_managed_driver(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub struct Application;\n"
                "pub trait Factory { type Driver; }\n"
                "impl Factory for Application { type Driver = SendDriver; }\n",
                encoding="utf-8",
            )
            self.assertIn("runtime-driver-surface", rules(self.check(root)))

    def test_dispatcher_alias_ufcs_calls_cannot_bypass_the_frozen_budget(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/alias_dispatch.rs"
            runtime.write_text(
                "use crate::execution::Dispatcher as D;\n"
                "fn bypass(dispatcher: &dyn D) { D::wake(dispatcher, None); }\n",
                encoding="utf-8",
            )
            self.assertIn("direct-dispatcher-growth", rules(self.check(root)))

    def test_dispatcher_method_item_cannot_bypass_the_frozen_budget(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/dispatcher_item.rs"
            runtime.write_text(
                "fn bypass() { let wake = Dispatcher::wake; drop(wake); }\n",
                encoding="utf-8",
            )
            self.assertIn("direct-dispatcher-growth", rules(self.check(root)))

    def test_driver_arguments_are_not_mistaken_for_driver_returns(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            seed_valid_root(root)
            runtime = root / "crates/fret-runtime/src/lib.rs"
            runtime.write_text(
                "pub fn install(submit: impl FnOnce(SendDriver)) -> Result<(), Error> { todo!() }\n",
                encoding="utf-8",
            )
            self.assertNotIn("runtime-driver-surface", rules(self.check(root)))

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
