"""Repository-wide facts for the vNext asynchronous lifecycle contract."""

from __future__ import annotations

import json
import re
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Mapping

from vnext_topology.workspace import relative_package_path, workspace_packages

from .policy import CONTRACT_ADR, PolicyContract, validate_policy
from .rust_contract import (
    LEGACY_RUNTIME_IDENTIFIERS,
    MIXED_LEGACY_IDENTIFIERS,
    MIXED_VNEXT_IDENTIFIERS,
    canonical_macro_declared,
    canonical_owner_declared,
    contains_discarded_spawn,
    contains_with_wake,
    direct_dispatcher_call_counts,
    dispatcher_contract_errors,
    execution_capability_alias_errors,
    execution_capability_impl_errors,
    execution_port_surface_errors,
    execution_port_type_names,
    external_module_declarations,
    future_spawner_contract_errors,
    identifiers,
    legacy_future_call_counts,
    legacy_future_spawner_contract_errors,
    managed_driver_type_names,
    opaque_driver_contract_errors,
    parse_rust,
    production_contract_tokens,
    protected_macro_invocation_errors,
    rejection_ownership_errors,
    runtime_driver_surface_errors,
)


CURRENT_SOURCE_ROOTS = ("crates", "ecosystem", "apps")
ADR_METADATA_PATTERN = re.compile(
    r"<!--\s*fret-adr-metadata\s*(\{.*?\})\s*-->", re.DOTALL
)
TASK_TICKET_DECLARATION = (
    "pubstructTaskTicket<T>{id:TaskId,origin:CodeOrigin,control:Arc<TaskControl>,"
    "payload:Option<Arc<TaskPayload<T>>>,_not_send:PhantomData<Rc<()>>,}"
)
SUBSCRIPTION_TICKET_DECLARATION = (
    "pubstructSubscriptionTicket{id:SubscriptionId,origin:CodeOrigin,"
    "control:Arc<SubscriptionControl>,armed:bool,_not_send:PhantomData<Rc<()>>,}"
)
TASK_RUNNABLE_SIGNATURE = (
    "pubfninto_runnable<F>(mutself,task:F,dispatcher:DispatcherHandle,"
    "window:Option<AppWindowId>)->RunnablewhereT:Send+'static,"
    "F:FnOnce(TaskCancellation)->T+Send+'static,"
)
TASK_LOCAL_DRIVER_SIGNATURE = (
    "pubfninto_local_driver<F,Fut>(mutself,task:F,dispatcher:DispatcherHandle,"
    "window:Option<AppWindowId>)->LocalDriverwhereT:Send+'static,"
    "F:FnOnce(TaskCancellation)->Fut+'static,Fut:Future<Output=T>+'static,"
)
TASK_SEND_DRIVER_SIGNATURE = (
    "pubfninto_send_driver<F,Fut>(mutself,task:F,dispatcher:DispatcherHandle,"
    "window:Option<AppWindowId>)->SendDriverwhereT:Send+'static,"
    "F:FnOnce(TaskCancellation)->Fut+Send+'static,"
    "Fut:Future<Output=T>+Send+'static,"
)
SUBSCRIPTION_LOCAL_DRIVER_SIGNATURE = (
    "pubfninto_local_driver<F,Fut>(mutself,unregister:F,dispatcher:DispatcherHandle,"
    "window:Option<AppWindowId>)->LocalDriverwhereF:FnOnce()->Fut+'static,"
    "Fut:Future<Output=Result<(),SubscriptionUnregisterError>>+'static,"
)
SUBSCRIPTION_SEND_DRIVER_SIGNATURE = (
    "pubfninto_send_driver<F,Fut>(mutself,unregister:F,dispatcher:DispatcherHandle,"
    "window:Option<AppWindowId>)->SendDriverwhereF:FnOnce()->Fut+Send+'static,"
    "Fut:Future<Output=Result<(),SubscriptionUnregisterError>>+Send+'static,"
)
VIEW_SUBSCRIPTION_SIGNATURE = (
    "pubunsafefnwindow_subscription<V:'static>(&self,key:WindowSubscriptionKey,"
    "descriptor:WindowSubscriptionSourceDescriptor,activate:implFnOnce("
    "fret_core::AppWindowId,WindowSubscriptionReceiver,SubscriptionTicket,"
    "WindowSubscriptionDriverPermit,DispatcherHandle)->Result<(),"
    "WindowSubscriptionSourceError>+'static,callback:implfor<'a>FnMut(&mutV,Arc<[u8]>,"
    "&mutcrate::entity::UpdateCx<'a,V>)+'static)->PendingWindowSubscription"
)
CANONICAL_DRIVER_BUILDERS = {
    "crates/fret-runtime/src/task.rs": (
        "TaskTicket",
        TASK_TICKET_DECLARATION,
        frozenset(
            {
                ("into_local_driver", TASK_LOCAL_DRIVER_SIGNATURE),
                ("into_send_driver", TASK_SEND_DRIVER_SIGNATURE),
            }
        ),
    ),
    "crates/fret-runtime/src/subscription.rs": (
        "SubscriptionTicket",
        SUBSCRIPTION_TICKET_DECLARATION,
        frozenset(
            {
                ("into_local_driver", SUBSCRIPTION_LOCAL_DRIVER_SIGNATURE),
                ("into_send_driver", SUBSCRIPTION_SEND_DRIVER_SIGNATURE),
            }
        ),
    ),
}
CANONICAL_DISPATCHER_INPUTS = {
    "crates/fret-runtime/src/task.rs": (
        "TaskTicket",
        TASK_TICKET_DECLARATION,
        frozenset(
            {
                ("into_runnable", TASK_RUNNABLE_SIGNATURE),
                ("into_local_driver", TASK_LOCAL_DRIVER_SIGNATURE),
                ("into_send_driver", TASK_SEND_DRIVER_SIGNATURE),
            }
        ),
    ),
    "crates/fret-runtime/src/subscription.rs": (
        "SubscriptionTicket",
        SUBSCRIPTION_TICKET_DECLARATION,
        frozenset(
            {
                ("into_local_driver", SUBSCRIPTION_LOCAL_DRIVER_SIGNATURE),
                ("into_send_driver", SUBSCRIPTION_SEND_DRIVER_SIGNATURE),
            }
        ),
    ),
}
CANONICAL_INTERNAL_DRIVER_MACROS = {
    "crates/fret-runtime/src/task_future.rs": (
        "define_task_future",
        "a11dcf0062b1a225086d36920b1358d14b7b37bef0fb3e69911b223d58bef7c9",
        (
            "define_task_future!(TaskFuture,SendTaskFactory,SendTaskInner,"
            "SendDriver,SendDriver::new)",
            "define_task_future!(LocalTaskFuture,LocalTaskFactory,LocalTaskInner,"
            "LocalDriver,LocalDriver::new)",
        ),
    ),
    "crates/fret-runtime/src/subscription_driver.rs": (
        "define_subscription_driver",
        "c8213e93662f2aed9dbd3135060f413773bf537ab7cfb796db031c444666b318",
        (
            "define_subscription_driver!(SubscriptionDriver,SendUnregisterFactory,"
            "SendUnregisterFuture,SendDriver,SendDriver::new)",
            "define_subscription_driver!(LocalSubscriptionDriver,"
            "LocalUnregisterFactory,LocalUnregisterFuture,LocalDriver,LocalDriver::new)",
        ),
    ),
}
VIEW_ATTEMPT_DECLARATION = "crates/fret-runtime/src/window_publication/attempt.rs"
VIEW_SUBSCRIPTION_DECLARATION = (
    "crates/fret-runtime/src/window_publication/subscription_binding/declaration.rs"
)


@dataclass(frozen=True, order=True)
class Violation:
    rule: str
    message: str
    path: str | None = None


class Collector:
    def __init__(self) -> None:
        self.violations: list[Violation] = []

    def add(self, rule: str, message: str, path: str | None = None) -> None:
        self.violations.append(Violation(rule, message, path))


def _relative(root: Path, path: Path) -> str:
    return path.resolve().relative_to(root.resolve()).as_posix()


def _rust_files(root: Path, source_root: Path, collector: Collector) -> list[Path]:
    files: list[Path] = []
    resolved_repo = root.resolve()
    resolved_source = source_root.resolve()
    for path in source_root.rglob("*.rs"):
        try:
            resolved = path.resolve(strict=True)
            resolved.relative_to(resolved_repo)
            resolved.relative_to(resolved_source)
        except (OSError, RuntimeError, ValueError):
            collector.add(
                "path-confinement",
                "Rust source escaped its declared repository root",
                path.as_posix(),
            )
            continue
        if not resolved.is_file():
            collector.add("path-confinement", "Rust source is not a file", _relative(root, path))
            continue
        files.append(path)
    return sorted(files)


def _tokens(
    root: Path,
    path: Path,
    cache: dict[Path, list[Any] | None],
    collector: Collector,
) -> list[Any] | None:
    resolved = path.resolve()
    if resolved in cache:
        return cache[resolved]
    relative = _relative(root, path)
    try:
        source = path.read_text(encoding="utf-8")
        parsed = parse_rust(source)
    except (OSError, UnicodeError, ValueError) as error:
        collector.add("rust-parse", str(error), relative)
        cache[resolved] = None
        return None
    cache[resolved] = parsed
    return parsed


def _verified_external_cfg_test_sources(
    runtime_sources: list[tuple[Path, list[Any]]],
    runtime_owner_roots: tuple[Path, ...],
) -> frozenset[Path]:
    available = {path.resolve() for path, _tokens in runtime_sources}
    edges: dict[Path, list[tuple[Path, bool]]] = {}
    incoming: set[Path] = set()
    for parent, tokens in runtime_sources:
        resolved_parent = parent.resolve()
        module_directory = (
            parent.parent
            if parent.name in {"lib.rs", "main.rs", "mod.rs"}
            else parent.with_suffix("")
        )
        for declaration in external_module_declarations(tokens):
            if declaration.unresolved_path_attribute:
                return frozenset()
            candidates = []
            for path_candidate in declaration.path_candidates:
                candidate = (
                    parent.parent
                    if path_candidate.source_file_relative
                    else module_directory
                )
                candidate = candidate.joinpath(*path_candidate.components)
                candidates.append(candidate)
            matches = {
                candidate.resolve()
                for candidate in candidates
                if candidate.resolve() in available
            }
            for child in sorted(matches):
                edges.setdefault(resolved_parent, []).append(
                    (child, declaration.cfg_test)
                )
                incoming.add(child)

    crate_roots = {
        candidate.resolve()
        for source_root in runtime_owner_roots
        for candidate in (source_root / "lib.rs", source_root / "main.rs")
        if candidate.resolve() in available
    }
    production_reachable = set(available - incoming) | crate_roots
    test_reachable: set[Path] = set()
    changed = True
    while changed:
        changed = False
        for parent, declarations in edges.items():
            for child, cfg_test in declarations:
                if parent in production_reachable and not cfg_test:
                    if child not in production_reachable:
                        production_reachable.add(child)
                        changed = True
                if parent in test_reachable or (
                    parent in production_reachable and cfg_test
                ):
                    if child not in test_reachable:
                        test_reachable.add(child)
                        changed = True
    return frozenset(test_reachable - production_reachable)


def _check_adr(root: Path, policy: PolicyContract, collector: Collector) -> None:
    if policy.contract_adr is None:
        return
    relative = _relative(root, policy.contract_adr)
    try:
        source = policy.contract_adr.read_text(encoding="utf-8")
        matched = ADR_METADATA_PATTERN.search(source)
        if matched is None:
            raise ValueError("missing fret-adr-metadata block")
        metadata = json.loads(matched.group(1))
    except (OSError, UnicodeError, ValueError, json.JSONDecodeError) as error:
        collector.add("contract-adr", str(error), relative)
        return
    if metadata.get("status") != "accepted-vnext-contract-freeze":
        collector.add("contract-adr", "contract ADR must remain an accepted vNext freeze", relative)
    domains = metadata.get("vnext_contract_domains")
    if not isinstance(domains, list) or "runtime-code-ownership" not in domains:
        collector.add("contract-adr", "contract ADR must own runtime-code-ownership", relative)


def _check_packages(
    root: Path,
    policy: PolicyContract,
    metadata: Mapping[str, Any],
    collector: Collector,
) -> None:
    packages = workspace_packages(dict(metadata))
    for entry in (*policy.legacy, *policy.mixed):
        package = packages.get(entry.package)
        if package is None:
            collector.add("package-path", f"workspace package {entry.package!r} is missing", entry.path)
            continue
        observed = relative_package_path(root, package)
        if observed != entry.path:
            collector.add(
                "package-path",
                f"package {entry.package!r} resolves to {observed!r}, expected {entry.path!r}",
                entry.path,
            )

    runtime = packages.get("fret-runtime")
    if runtime is None:
        collector.add("package-path", "workspace package 'fret-runtime' is missing", "crates/fret-runtime")
        return
    legacy_names = {entry.package for entry in policy.legacy}
    dependencies = {
        dependency.get("name")
        for dependency in runtime.get("dependencies", [])
        if isinstance(dependency, dict)
    }
    for package in sorted(legacy_names & dependencies):
        collector.add(
            "runtime-legacy-dependency",
            f"fret-runtime must not depend on legacy patchable package {package}",
            "crates/fret-runtime/Cargo.toml",
        )


def _check_sources(root: Path, policy: PolicyContract, collector: Collector) -> int:
    cache: dict[Path, list[Any] | None] = {}
    scanned: set[Path] = set()
    legacy_calls: dict[str, tuple[int, int]] = {}
    dispatcher_calls: dict[str, tuple[int, int, int, int]] = {}
    mixed_roots = tuple(
        entry.resolved_source_root.resolve()
        for entry in policy.mixed
        if entry.resolved_source_root is not None
    )
    for root_name in CURRENT_SOURCE_ROOTS:
        source_root = root / root_name
        if not source_root.is_dir():
            continue
        for path in _rust_files(root, source_root, collector):
            scanned.add(path.resolve())
            tokens = _tokens(root, path, cache, collector)
            if tokens is None:
                continue
            relative = _relative(root, path)
            if contains_with_wake(tokens):
                collector.add(
                    "late-driver-binding",
                    "with_wake permits late or repeated runtime notifier binding",
                    relative,
                )
            if contains_discarded_spawn(tokens):
                collector.add(
                    "discarded-spawn",
                    "spawner Result must not be explicitly discarded",
                    relative,
                )

            is_test_source = "tests" in path.relative_to(root).parts
            if is_test_source:
                continue
            resolved = path.resolve()
            inside_mixed = any(
                resolved == mixed_root or mixed_root in resolved.parents
                for mixed_root in mixed_roots
            )
            if not inside_mixed:
                send_calls, local_calls = legacy_future_call_counts(tokens)
                if send_calls or local_calls:
                    legacy_calls[relative] = (send_calls, local_calls)
            direct = direct_dispatcher_call_counts(tokens)
            if any(direct):
                dispatcher_calls[relative] = direct

    expected_legacy = {
        entry.path: (entry.send_calls, entry.local_calls)
        for entry in policy.legacy_callers
    }
    for path in sorted(set(legacy_calls) | set(expected_legacy)):
        observed = legacy_calls.get(path, (0, 0))
        ceiling = expected_legacy.get(path)
        if ceiling is None or any(value > limit for value, limit in zip(observed, ceiling)):
            collector.add(
                "legacy-future-growth",
                f"legacy send/local calls {observed} exceed frozen ceiling {ceiling}",
                path,
            )

    expected_dispatcher = {
        entry.path: (
            entry.dispatch_on_main_thread,
            entry.dispatch_background,
            entry.dispatch_after,
            entry.wake,
        )
        for entry in policy.dispatcher_callers
    }
    for path in sorted(set(dispatcher_calls) | set(expected_dispatcher)):
        observed = dispatcher_calls.get(path, (0, 0, 0, 0))
        ceiling = expected_dispatcher.get(path)
        if ceiling is None or any(value > limit for value, limit in zip(observed, ceiling)):
            collector.add(
                "direct-dispatcher-growth",
                "direct Dispatcher calls "
                f"{observed} exceed frozen main/background/after/wake ceiling {ceiling}",
                path,
            )

    runtime_sources: list[tuple[Path, list[Any]]] = []
    for source_root in policy.runtime_owner_roots:
        for path in _rust_files(root, source_root, collector):
            scanned.add(path.resolve())
            tokens = _tokens(root, path, cache, collector)
            if tokens is None:
                continue
            runtime_sources.append((path, tokens))

    external_cfg_test_sources = _verified_external_cfg_test_sources(
        runtime_sources, tuple(policy.runtime_owner_roots)
    )
    runtime_contract_sources = [
        (
            path,
            ()
            if path.resolve() in external_cfg_test_sources
            else production_contract_tokens(tokens),
        )
        for path, tokens in runtime_sources
    ]
    execution_port_types = execution_port_type_names(
        [tokens for _path, tokens in runtime_contract_sources]
    )
    managed_driver_types = managed_driver_type_names(
        [tokens for _path, tokens in runtime_contract_sources]
    )
    runtime_by_relative = {
        _relative(root, path): tokens for path, tokens in runtime_contract_sources
    }
    view_attempt_tokens = runtime_by_relative.get(VIEW_ATTEMPT_DECLARATION)
    canonical_view_attempt = view_attempt_tokens is not None and canonical_owner_declared(
        view_attempt_tokens,
        "ViewRenderAttempt",
        "pubstructViewRenderAttempt{pub(super)runtime:Weak<RuntimeInner>,"
        "pub(super)publication:WindowPublicationId,pub(super)window:ScopeId,"
        "pub(super)id:RenderAttemptId,pub(super)owner:EntityId,"
        "pub(super)owner_revision:u64,pub(super)scope_stamp:u64,"
        "pub(super)resource_dependencies:Vec<ResourceDependency>,"
        "pub(super)entity_dependencies:Vec<(EntityId,u64)>,"
        "pub(super)pins:RenderPinBatch,pub(super)handler_site_sequence:Rc<Cell<u32>>,}",
    )
    for path, tokens in runtime_contract_sources:
        relative = _relative(root, path)
        leaked = sorted(identifiers(tokens) & LEGACY_RUNTIME_IDENTIFIERS)
        if leaked:
            collector.add(
                "legacy-runtime-surface",
                f"vNext runtime owner source uses legacy async identifiers: {leaked}",
                relative,
            )
        expected_macro_invocations: tuple[str, ...] = ()
        internal_macro = CANONICAL_INTERNAL_DRIVER_MACROS.get(relative)
        if internal_macro is not None:
            name, definition_sha256, invocations = internal_macro
            if canonical_macro_declared(tokens, name, definition_sha256):
                expected_macro_invocations = invocations
        driver_builders: frozenset[tuple[str, str, str]] = frozenset()
        driver_owner = CANONICAL_DRIVER_BUILDERS.get(relative)
        if driver_owner is not None:
            owner, prefix, methods = driver_owner
            if canonical_owner_declared(tokens, owner, prefix):
                driver_builders = frozenset(
                    (owner, method, signature) for method, signature in methods
                )
        for error in runtime_driver_surface_errors(
            tokens,
            managed_driver_types=managed_driver_types,
            allowed_driver_builders=driver_builders,
        ):
            collector.add(
                "runtime-driver-surface",
                error,
                relative,
            )
        for error in protected_macro_invocation_errors(
            tokens,
            protected_types=managed_driver_types,
            protected_kind="managed-driver",
            expected_top_level_invocations=expected_macro_invocations,
        ):
            collector.add("runtime-driver-surface", error, relative)
        dispatcher_inputs: frozenset[tuple[str, str, str]] = frozenset()
        dispatcher_owner = CANONICAL_DISPATCHER_INPUTS.get(relative)
        if dispatcher_owner is not None:
            owner, prefix, methods = dispatcher_owner
            if canonical_owner_declared(tokens, owner, prefix):
                dispatcher_inputs = frozenset(
                    (owner, method, signature) for method, signature in methods
                )
        elif relative == VIEW_SUBSCRIPTION_DECLARATION and canonical_view_attempt:
            dispatcher_inputs = frozenset(
                {
                    (
                        "ViewRenderAttempt",
                        "window_subscription",
                        VIEW_SUBSCRIPTION_SIGNATURE,
                    )
                }
            )
        for error in execution_port_surface_errors(
            tokens,
            execution_port_types=execution_port_types,
            allowed_dispatcher_inputs=dispatcher_inputs,
            allow_composition_constructor=(
                relative == "crates/fret-runtime/src/execution.rs"
            ),
        ):
            collector.add(
                "execution-port-surface",
                error,
                relative,
            )
        for error in protected_macro_invocation_errors(
            tokens,
            protected_types=execution_port_types,
            protected_kind="execution-capability",
        ):
            collector.add("execution-port-surface", error, relative)
        for error in execution_capability_alias_errors(tokens):
            collector.add("execution-port-surface", error, relative)
        for error in execution_capability_impl_errors(tokens):
            collector.add("execution-port-surface", error, relative)

    execution = root / "crates/fret-runtime/src/execution.rs"
    if not execution.is_file():
        collector.add(
            "opaque-driver-contract",
            "missing runtime execution contract source",
            "crates/fret-runtime/src/execution.rs",
        )
    else:
        tokens = _tokens(root, execution, cache, collector)
        if tokens is not None:
            for error in dispatcher_contract_errors(tokens):
                collector.add(
                    "dispatcher-contract",
                    error,
                    _relative(root, execution),
                )
            for error in opaque_driver_contract_errors(tokens):
                collector.add(
                    "opaque-driver-contract",
                    error,
                    _relative(root, execution),
                )
            for error in future_spawner_contract_errors(tokens):
                collector.add(
                    "future-spawner-contract",
                    error,
                    _relative(root, execution),
                )
            for error in rejection_ownership_errors(tokens):
                collector.add(
                    "rejection-ownership",
                    error,
                    _relative(root, execution),
                )

    for entry in policy.mixed:
        source_root = entry.resolved_source_root
        if source_root is None:
            continue
        all_identifiers: set[str] = set()
        source_tokens: list[Any] = []
        for path in _rust_files(root, source_root, collector):
            scanned.add(path.resolve())
            tokens = _tokens(root, path, cache, collector)
            if tokens is None:
                continue
            all_identifiers.update(identifiers(tokens))
            source_tokens.extend(tokens)
        missing_vnext = sorted(MIXED_VNEXT_IDENTIFIERS - all_identifiers)
        missing_legacy = sorted(MIXED_LEGACY_IDENTIFIERS - all_identifiers)
        if missing_vnext or missing_legacy:
            collector.add(
                "mixed-adapter-contract",
                f"mixed adapter is missing vNext {missing_vnext} or legacy {missing_legacy} identifiers",
                entry.source_root,
            )
        for error in legacy_future_spawner_contract_errors(source_tokens):
            collector.add("legacy-future-spawner-contract", error, entry.source_root)

    return len(scanned)


def check_repository(
    root: Path,
    raw_policy: Mapping[str, Any],
    metadata: Mapping[str, Any],
) -> list[Violation]:
    root = root.resolve()
    collector = Collector()
    policy = validate_policy(root, raw_policy, collector.add)
    _check_adr(root, policy, collector)
    _check_packages(root, policy, metadata, collector)
    _check_sources(root, policy, collector)
    return sorted(set(collector.violations), key=lambda item: (item.path or "", item.rule, item.message))
