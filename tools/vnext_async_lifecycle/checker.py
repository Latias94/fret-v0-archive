"""Repository-wide facts for the vNext asynchronous lifecycle contract."""

from __future__ import annotations

import json
import re
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from typing import Any, Mapping

from vnext_topology.workspace import relative_package_path, workspace_packages

from .policy import CONTRACT_ADR, PolicyContract, validate_policy
from .rust_contract import (
    LEGACY_RUNTIME_IDENTIFIERS,
    MIXED_LEGACY_IDENTIFIERS,
    MIXED_VNEXT_IDENTIFIERS,
    canonical_macro_declared,
    canonical_owner_declared,
    conditional_compilation_attribute_count,
    contains_discarded_spawn,
    contains_with_wake,
    direct_statement_sequence_count_at_brace_depth,
    direct_dispatcher_call_counts,
    dispatcher_contract_errors,
    execution_capability_alias_errors,
    execution_capability_impl_errors,
    execution_port_surface_errors,
    execution_port_type_names,
    external_module_declarations,
    future_spawner_contract_errors,
    identifiers,
    impl_method_bodies,
    legacy_future_call_counts,
    legacy_future_spawner_contract_errors,
    managed_driver_type_names,
    method_reference_count,
    opaque_driver_contract_errors,
    parse_rust,
    production_contract_tokens,
    protected_macro_invocation_errors,
    rejection_ownership_errors,
    runtime_driver_surface_errors,
    self_field_let_method_bindings,
    self_field_method_call_arguments,
    simple_let_method_bindings,
    struct_fields_with_type,
    subscription_raw_surface_errors,
    subscription_raw_type_names,
    token_sequence_count,
    token_sequence_count_at_brace_depth,
    top_level_arguments,
)


CURRENT_SOURCE_ROOTS = ("crates", "ecosystem", "apps")
ADR_METADATA_PATTERN = re.compile(
    r"<!--\s*fret-adr-metadata\s*(\{.*?\})\s*-->", re.DOTALL
)
TASK_TICKET_DECLARATION = (
    "pubstructTaskTicket<T>{id:TaskId,origin:CodeOrigin,control:Arc<TaskControl>,"
    "payload:Option<Arc<TaskPayload<T>>>,_not_send:PhantomData<Rc<()>>,}"
)
TASK_RUNNABLE_SIGNATURE = (
    "pubfninto_runnable<F>(mutself,task:F,dispatcher:DispatcherHandle,"
    "window:Option<AppWindowId>)->RunnablewhereT:Send+'static,"
    "F:FnOnce(TaskCancellation)->T+Send+'static,"
)
TASK_LOCAL_DRIVER_SIGNATURE = (
    "pubfninto_local_driver<F,Fut>(mutself,task:F,dispatcher:DispatcherHandle,"
    "window:Option<AppWindowId>)->LocalDriverwhereT:'static,"
    "F:FnOnce(TaskCancellation)->Fut+'static,Fut:Future<Output=T>+'static,"
)
TASK_SEND_DRIVER_SIGNATURE = (
    "pubfninto_send_driver<F,Fut>(mutself,task:F,dispatcher:DispatcherHandle,"
    "window:Option<AppWindowId>)->SendDriverwhereT:Send+'static,"
    "F:FnOnce(TaskCancellation)->Fut+Send+'static,"
    "Fut:Future<Output=T>+Send+'static,"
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
        "20c3e5539892737eaadec53352ce7e1c1abbfffe5707ca9f985e2f3e83a3f8dc",
        (
            "define_subscription_driver!(SubscriptionDriver,SendUnregisterFactory,"
            "SendUnregisterFuture,SendDriver,SendDriver::new)",
            "define_subscription_driver!(LocalSubscriptionDriver,"
            "LocalUnregisterFactory,LocalUnregisterFuture,LocalDriver,LocalDriver::new)",
        ),
    ),
}
RUNNER_ASYNC_REPOLL_ROOT = PurePosixPath("crates/fret-" "launch/src/runner")


def _runner_path(*parts: str) -> str:
    return str(RUNNER_ASYNC_REPOLL_ROOT.joinpath(*parts))


RUNNER_ASYNC_REPOLL_OWNER = _runner_path("common", "async_work.rs")
RUNNER_ASYNC_REPOLL_TARGETS = {
    "native": (
        _runner_path("desktop", "runner", "mod.rs"),
        _runner_path("desktop", "runner", "app_handler.rs"),
        _runner_path("desktop", "runner", "effects.rs"),
        1,
    ),
    "web": (
        _runner_path("web", "mod.rs"),
        _runner_path("web", "app_handler.rs"),
        _runner_path("web", "effects.rs"),
        0,
    ),
}
RUNNER_ASYNC_REPOLL_NATIVE_CONTROL_FLOW = (
    _runner_path("desktop", "runner", "event_loop.rs"),
    "handle_about_to_wait_control_flow",
)
RUNNER_ASYNC_REPOLL_WEB_CONTROL_FLOW = (
    _runner_path("web", "app_handler.rs"),
    "about_to_wait",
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


def _runner_method_body(
    root: Path,
    cache: dict[Path, list[Any] | None],
    collector: Collector,
    *,
    relative: str,
    owner: str,
    trait: str | None,
    method: str,
) -> tuple[Any, ...] | None:
    path = root / relative
    if not path.is_file():
        collector.add(
            "runner-async-repoll",
            f"missing async repoll integration method {owner}::{method}",
            relative,
        )
        return None
    tokens = _tokens(root, path, cache, collector)
    if tokens is None:
        return None
    bodies = impl_method_bodies(
        production_contract_tokens(tokens),
        owner=owner,
        trait=trait,
        method=method,
    )
    if len(bodies) != 1:
        collector.add(
            "runner-async-repoll",
            f"expected exactly one {owner}::{method} body, observed {len(bodies)}",
            relative,
        )
        return None
    return bodies[0]


def _check_runner_async_repoll(
    root: Path,
    cache: dict[Path, list[Any] | None],
    collector: Collector,
) -> None:
    runner_root = root / str(RUNNER_ASYNC_REPOLL_ROOT)
    observed_poll_owners: dict[str, int] = {}
    if runner_root.is_dir():
        for path in _rust_files(root, runner_root, collector):
            tokens = _tokens(root, path, cache, collector)
            if tokens is None:
                continue
            production = production_contract_tokens(tokens)
            count = method_reference_count(production, "poll_async_work")
            if count:
                observed_poll_owners[_relative(root, path)] = count

    expected_poll_owners = {RUNNER_ASYNC_REPOLL_OWNER: 1}
    if observed_poll_owners != expected_poll_owners:
        collector.add(
            "runner-async-repoll",
            "legacy launch runners must delegate exactly one runtime poll "
            f"to {RUNNER_ASYNC_REPOLL_OWNER}; observed {observed_poll_owners}",
            str(RUNNER_ASYNC_REPOLL_ROOT),
        )

    coordinator = _runner_method_body(
        root,
        cache,
        collector,
        relative=RUNNER_ASYNC_REPOLL_OWNER,
        owner="AsyncWorkTurn",
        trait=None,
        method="poll_once",
    )
    if coordinator is not None:
        if conditional_compilation_attribute_count(coordinator):
            collector.add(
                "runner-async-repoll",
                "AsyncWorkTurn::poll_once must not conditionally compile its contract",
                RUNNER_ASYNC_REPOLL_OWNER,
            )
        if simple_let_method_bindings(
            coordinator, "poll_async_work", depth=0
        ) != (("poll", "app"),):
            collector.add(
                "runner-async-repoll",
                "AsyncWorkTurn::poll_once must bind exactly one app.poll_async_work result",
                RUNNER_ASYNC_REPOLL_OWNER,
            )
        repoll_decision = (
            "self",
            ".",
            "repoll_pending",
            "=",
            "poll",
            ".",
            "needs_repoll",
            "(",
            ")",
            ";",
            "if",
            "self",
            ".",
            "repoll_pending",
            "{",
            "schedule_repoll",
            "(",
            ")",
            ";",
            "}",
        )
        has_deferred_closure = token_sequence_count(coordinator, ("||",)) > 0 or any(
            token.text == "|" for token in coordinator
        )
        if (
            token_sequence_count_at_brace_depth(
                coordinator, repoll_decision, depth=0
            )
            != 1
            or has_deferred_closure
        ):
            collector.add(
                "runner-async-repoll",
                "AsyncWorkTurn::poll_once must derive pending state from the exact poll result "
                "and invoke the host repoll callback under that direct guard",
                RUNNER_ASYNC_REPOLL_OWNER,
            )

    target_fields: dict[str, tuple[str, ...]] = {}
    for target, (state_relative, handler_relative, effects_relative, poll_depth) in (
        RUNNER_ASYNC_REPOLL_TARGETS.items()
    ):
        state_path = root / state_relative
        fields: tuple[str, ...] = ()
        if not state_path.is_file():
            collector.add(
                "runner-async-repoll",
                f"missing {target} runner state",
                state_relative,
            )
        else:
            tokens = _tokens(root, state_path, cache, collector)
            if tokens is not None:
                fields = struct_fields_with_type(
                    production_contract_tokens(tokens),
                    owner="WinitRunner",
                    type_name="AsyncWorkTurn",
                )
            if len(fields) != 1:
                collector.add(
                    "runner-async-repoll",
                    f"{target} WinitRunner must own exactly one unconditional AsyncWorkTurn field; "
                    f"observed {fields}",
                    state_relative,
                )
        target_fields[target] = fields

        handler = _runner_method_body(
            root,
            cache,
            collector,
            relative=handler_relative,
            owner="WinitRunner",
            trait="ApplicationHandler",
            method="new_events",
        )
        if handler is not None:
            expected_handler = (
                ("self", ".", fields[0], ".", "begin", "(", ")", ";")
                if len(fields) == 1
                else ()
            )
            observed_handler = tuple(token.text for token in handler)
            if (
                conditional_compilation_attribute_count(handler)
                or observed_handler != expected_handler
            ):
                collector.add(
                    "runner-async-repoll",
                    f"{target} new_events must directly open its declared AsyncWorkTurn exactly once",
                    handler_relative,
                )

        effects = _runner_method_body(
            root,
            cache,
            collector,
            relative=effects_relative,
            owner="WinitRunner",
            trait=None,
            method="drain_effects",
        )
        if effects is None:
            continue
        poll_calls = self_field_method_call_arguments(
            effects, "poll_once", depth=poll_depth
        )
        if len(poll_calls) != 1 or not fields or poll_calls[0][0] != fields[0]:
            collector.add(
                "runner-async-repoll",
                f"{target} drain_effects must poll its declared AsyncWorkTurn exactly once",
                effects_relative,
            )
            continue
        arguments = top_level_arguments(poll_calls[0][1])
        callback = arguments[1] if len(arguments) == 2 else ()
        callback_closures = token_sequence_count(callback, ("||",))
        callback_single_pipes = sum(token.text == "|" for token in callback)
        wake_guard = (
            "if",
            "let",
            "Some",
            "(",
            "proxy",
            ")",
            "=",
            "repoll_proxy",
            "{",
            "proxy",
            ".",
            "wake_up",
            "(",
            ")",
            ";",
            "}",
            "else",
            "{",
        )
        callback_wakes = token_sequence_count_at_brace_depth(
            callback, wake_guard, depth=1
        )
        if (
            callback_wakes != 1
            or callback_closures != 1
            or callback_single_pipes != 0
            or conditional_compilation_attribute_count(callback)
        ):
            collector.add(
                "runner-async-repoll",
                f"{target} poll_once callback must directly invoke exactly one proxy wake; "
                f"observed wakes={callback_wakes}, closures={callback_closures}, "
                f"single_pipes={callback_single_pipes}",
                effects_relative,
            )

    fallback_relative, fallback_method = RUNNER_ASYNC_REPOLL_NATIVE_CONTROL_FLOW
    fallback = _runner_method_body(
        root,
        cache,
        collector,
        relative=fallback_relative,
        owner="WinitRunner",
        trait=None,
        method=fallback_method,
    )
    native_fields = target_fields.get("native", ())
    if fallback is not None:
        pending = self_field_let_method_bindings(
            fallback, "repoll_pending", depth=0
        )
        expected_pending = (
            (("wants_async_repoll", native_fields[0]),)
            if len(native_fields) == 1
            else ()
        )
        joined = token_sequence_count_at_brace_depth(
            fallback,
            (
                "let",
                "wants_poll",
                "=",
                "drag_poll",
                "||",
                "follow_poll",
                "||",
                "wants_async_repoll",
                ";",
            ),
            depth=0,
        )
        drives_poll = direct_statement_sequence_count_at_brace_depth(
            fallback,
            (
                "if",
                "wants_poll",
                "||",
                "flushed_raf_this_turn",
                "{",
                "event_loop",
                ".",
                "set_control_flow",
                "(",
                "ControlFlow",
                "::",
                "Poll",
                ")",
                ";",
            ),
            depth=0,
        )
        if pending != expected_pending or joined != 1 or drives_poll != 1:
            collector.add(
                "runner-async-repoll",
                "native control flow must stay polling while the AsyncWorkTurn repoll is pending",
                fallback_relative,
            )

    web_relative, web_method = RUNNER_ASYNC_REPOLL_WEB_CONTROL_FLOW
    web_fallback = _runner_method_body(
        root,
        cache,
        collector,
        relative=web_relative,
        owner="WinitRunner",
        trait="ApplicationHandler",
        method=web_method,
    )
    web_fields = target_fields.get("web", ())
    if web_fallback is not None:
        pending = self_field_let_method_bindings(
            web_fallback, "repoll_pending", depth=0
        )
        expected_pending = (
            (("wants_async_repoll", web_fields[0]),)
            if len(web_fields) == 1
            else ()
        )
        queues_redraw = token_sequence_count_at_brace_depth(
            web_fallback,
            (
                "if",
                "wants_async_repoll",
                "&&",
                "let",
                "Some",
                "(",
                "window",
                ")",
                "=",
                "self",
                ".",
                "window",
                ".",
                "as_ref",
                "(",
                ")",
                "{",
                "self",
                ".",
                "request_sink_redraw",
                "(",
                "window",
                ".",
                "as_ref",
                "(",
                ")",
                ")",
                ";",
                "}",
            ),
            depth=0,
        )
        selects_poll = token_sequence_count_at_brace_depth(
            web_fallback,
            (
                "event_loop",
                ".",
                "set_control_flow",
                "(",
                "if",
                "wants_async_repoll",
                "{",
                "ControlFlow",
                "::",
                "Poll",
                "}",
                "else",
                "{",
                "ControlFlow",
                "::",
                "Wait",
                "}",
                ")",
                ";",
            ),
            depth=0,
        )
        has_deferred_closure = token_sequence_count(web_fallback, ("||",)) > 0 or any(
            token.text == "|" for token in web_fallback
        )
        if (
            conditional_compilation_attribute_count(web_fallback)
            or pending != expected_pending
            or queues_redraw != 1
            or selects_poll != 1
            or has_deferred_closure
        ):
            collector.add(
                "runner-async-repoll",
                "web control flow must queue a redraw and schedule a later event-loop turn while "
                "the AsyncWorkTurn repoll is pending",
                web_relative,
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

    _check_runner_async_repoll(root, cache, collector)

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
    raw_subscription_types = subscription_raw_type_names(
        [tokens for _path, tokens in runtime_contract_sources]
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
        for error in subscription_raw_surface_errors(
            tokens,
            raw_subscription_types=raw_subscription_types,
        ):
            collector.add("subscription-raw-surface", error, relative)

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
