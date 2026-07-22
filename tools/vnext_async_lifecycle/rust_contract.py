"""Token-based Rust lifecycle and executor contract checks."""

from __future__ import annotations

import hashlib
from collections import Counter
from collections.abc import Sequence
from dataclasses import dataclass

from vnext_mechanism_baseline.rust_tests import RustToken, lex_rust


OPEN_TO_CLOSE = {"(": ")", "[": "]", "{": "}"}
CLOSE = frozenset(OPEN_TO_CLOSE.values())
LEGACY_RUNTIME_IDENTIFIERS = frozenset(
    {
        "BackgroundTask",
        "CancellationToken",
        "InboxSender",
        "LegacyFutureSpawner",
        "LegacyFutureSpawnerHandle",
        "LegacySendFutureDriver",
        "LegacyLocalFutureDriver",
    }
)
MIXED_VNEXT_IDENTIFIERS = frozenset(
    {"TaskTicket", "FutureSpawner", "FutureSpawnRejected", "SendDriver", "LocalDriver"}
)
MIXED_LEGACY_IDENTIFIERS = frozenset(
    {"BackgroundTask", "InboxSender", "LegacyFutureSpawner"}
)
SPAWN_METHODS = frozenset({"spawn_send", "spawn_local"})
LEGACY_FUTURE_METHODS = frozenset(
    {"spawn_future_to_inbox", "spawn_local_future_to_inbox"}
)
DISPATCHER_METHODS = (
    "dispatch_on_main_thread",
    "dispatch_background",
    "dispatch_after",
    "wake",
)
EXECUTION_PORT_SURFACE_IDENTIFIERS = frozenset(
    {
        "ApplicationExecutionPorts",
        "Dispatcher",
        "DispatcherHandle",
        "FutureDrain",
        "FutureSpawner",
        "FutureSpawnerHandle",
        "LocalDriverPermit",
        "SendDriverPermit",
    }
)
APPLICATION_COMPOSITION_CONSTRUCTOR = (
    "pubfnnew_application_with_execution_ports("
    "dispatcher:DispatcherHandle,spawner:FutureSpawnerHandle)->Application"
)
CANONICAL_EXECUTION_PORT_ALIASES = {
    "pubtypeDispatcherHandle=Arc<dynDispatcher>;",
    "pubtypeFutureSpawnerHandle=Arc<dynFutureSpawner>;",
}
DIRECT_SOURCE_EXECUTION_CAPABILITY_WRAPPER_PREFIXES = {
    "LocalSourceActivation": (
        "pubstructLocalSourceActivation{receiver:Option<SourceReceiver>,"
        "ticket:Option<SubscriptionTicket>,permit:Option<LocalDriverPermit>,}"
    ),
    "SendSourceActivation": (
        "pubstructSendSourceActivation{receiver:Option<SourceReceiver>,"
        "ticket:Option<SubscriptionTicket>,permit:Option<SendDriverPermit>,}"
    ),
    "SourceReceiver": (
        "pubstructSourceReceiver{ingress:SubscriptionIngress,"
        "inbox:SourceInbox,dispatcher:DispatcherHandle,target:SourceTarget,}"
    ),
}
CANONICAL_EXECUTION_CAPABILITY_WRAPPER_PREFIXES = {
    **DIRECT_SOURCE_EXECUTION_CAPABILITY_WRAPPER_PREFIXES,
}
EXECUTION_PORT_RETENTION_PREFIXES = {
    **DIRECT_SOURCE_EXECUTION_CAPABILITY_WRAPPER_PREFIXES,
    "ActivationCore": (
        "structActivationCore{receiver:Option<SourceReceiver>,"
        "ticket:Option<SubscriptionTicket>,permit:Option<SourceDriverPermit>,}"
    ),
    "ApplicationExecutionPorts": "pub(crate)structApplicationExecutionPorts{",
    "ExitWakeTarget": "structExitWakeTarget{",
    "RuntimeInner": "pub(crate)structRuntimeInner{",
    "WindowSubscriptionActivator": "typeWindowSubscriptionActivator=dynFnOnce(",
}
MANAGED_DRIVER_SURFACE_IDENTIFIERS = frozenset({"LocalDriver", "SendDriver"})
MANAGED_DRIVER_RETENTION_PREFIXES = {
    "LocalDriverPermit": "pubstructLocalDriverPermit{",
    "SendDriverPermit": "pubstructSendDriverPermit{",
}
RAW_SUBSCRIPTION_IDENTIFIERS = frozenset(
    {
        "SubscriptionIngress",
        "SubscriptionTicket",
    }
)
RAW_SUBSCRIPTION_METHODS = frozenset(
    {
        "register_subscription",
        "register_subscription_from",
        "invoke_subscription",
        "cancel_subscription_from",
    }
)
RAW_SUBSCRIPTION_RETENTION_PREFIXES = {
    **DIRECT_SOURCE_EXECUTION_CAPABILITY_WRAPPER_PREFIXES,
    "ActivationCore": (
        "structActivationCore{receiver:Option<SourceReceiver>,"
        "ticket:Option<SubscriptionTicket>,permit:Option<SourceDriverPermit>,}"
    ),
    "SourceActivationReceipt": (
        "pubstructSourceActivationReceipt{ingress:SubscriptionIngress,}"
    ),
    "TakenEntitySubscriptionRoute": (
        "pub(crate)structTakenEntitySubscriptionRoute{pub(crate)origin:CodeOrigin,"
        "pub(crate)ingress:SubscriptionIngress,"
        "pub(crate)capability:ManagedSubscriptionCapability,"
        "pub(crate)route:EntitySubscriptionRoute,}"
    ),
}


@dataclass(frozen=True)
class NamedTypeItem:
    name: str
    dependencies: frozenset[str]
    public: bool
    canonical: str
    signature: tuple[RustToken, ...]


@dataclass(frozen=True)
class RenamedUseEdge:
    name: str
    dependencies: frozenset[str]
    public: bool
    signature: tuple[RustToken, ...]


@dataclass(frozen=True)
class ModulePathCandidate:
    source_file_relative: bool
    components: tuple[str, ...]


@dataclass(frozen=True)
class ExternalModuleDeclaration:
    cfg_test: bool
    path_candidates: tuple[ModulePathCandidate, ...]
    unresolved_path_attribute: bool


@dataclass(frozen=True)
class PublicSurfaceExposure:
    kind: str
    name: str
    dependencies: frozenset[str]
    signature: tuple[RustToken, ...]
    index: int | None = None
    owner: str | None = None
    canonical: str = ""


def parse_rust(source: str) -> list[RustToken]:
    tokens = lex_rust(source)
    stack: list[str] = []
    for token in tokens:
        if token.text in OPEN_TO_CLOSE:
            stack.append(OPEN_TO_CLOSE[token.text])
        elif token.text in CLOSE:
            if not stack or stack.pop() != token.text:
                raise ValueError(f"mismatched Rust delimiter {token.text!r}")
    if stack:
        raise ValueError(f"unterminated Rust delimiter; expected {stack[-1]!r}")
    return tokens


def identifiers(tokens: Sequence[RustToken]) -> frozenset[str]:
    return frozenset(token.text for token in tokens if token.kind == "ident")


def contains_with_wake(tokens: Sequence[RustToken]) -> bool:
    return any(
        tokens[index].text == "."
        and tokens[index + 1].text == "with_wake"
        and tokens[index + 2].text == "("
        for index in range(len(tokens) - 2)
    )


def _matching(tokens: Sequence[RustToken], opening: int) -> int:
    expected = OPEN_TO_CLOSE.get(tokens[opening].text)
    if expected is None:
        raise ValueError(f"token {tokens[opening].text!r} is not an opening delimiter")
    stack = [expected]
    for index in range(opening + 1, len(tokens)):
        text = tokens[index].text
        if text in OPEN_TO_CLOSE:
            stack.append(OPEN_TO_CLOSE[text])
        elif text in CLOSE:
            if not stack or stack.pop() != text:
                raise ValueError(f"mismatched Rust delimiter {text!r}")
            if not stack:
                return index
    raise ValueError(f"unterminated Rust delimiter at token {opening}")


def token_sequence_count(tokens: Sequence[RustToken], expected: Sequence[str]) -> int:
    """Count an exact Rust token sequence without matching comments or literals."""
    width = len(expected)
    if width == 0:
        return 0
    needle = tuple(expected)
    return sum(
        tuple(token.text for token in tokens[index : index + width]) == needle
        for index in range(len(tokens) - width + 1)
    )


def token_sequence_count_at_brace_depth(
    tokens: Sequence[RustToken], expected: Sequence[str], *, depth: int
) -> int:
    """Count an exact token sequence whose first token is at one brace depth."""
    width = len(expected)
    if width == 0:
        return 0
    needle = tuple(expected)
    depths = _brace_depths(tokens)
    return sum(
        depths[index] == depth
        and tuple(token.text for token in tokens[index : index + width]) == needle
        for index in range(len(tokens) - width + 1)
    )


def direct_statement_sequence_count_at_brace_depth(
    tokens: Sequence[RustToken], expected: Sequence[str], *, depth: int
) -> int:
    """Count a sequence that starts directly at a statement boundary."""
    width = len(expected)
    if width == 0:
        return 0
    needle = tuple(expected)
    depths = _brace_depths(tokens)
    return sum(
        depths[index] == depth
        and (index == 0 or tokens[index - 1].text in {";", "{", "}"})
        and tuple(token.text for token in tokens[index : index + width]) == needle
        for index in range(len(tokens) - width + 1)
    )


def _contains_sequence(tokens: Sequence[RustToken], expected: Sequence[str]) -> bool:
    return not expected or token_sequence_count(tokens, expected) > 0


def contains_discarded_spawn(tokens: Sequence[RustToken]) -> bool:
    for call in range(len(tokens) - 2):
        if not (
            tokens[call].text == "."
            and tokens[call + 1].text in SPAWN_METHODS
            and tokens[call + 2].text == "("
        ):
            continue
        boundary = call - 1
        while boundary >= 0 and tokens[boundary].text not in {";", "{", "}"}:
            boundary -= 1
        prefix = tokens[boundary + 1 : call]
        let_positions = [
            index for index, token in enumerate(prefix) if token.text == "let"
        ]
        if let_positions:
            let_index = let_positions[-1]
            equals = next(
                (
                    index
                    for index in range(let_index + 1, len(prefix))
                    if prefix[index].text == "="
                ),
                None,
            )
            if equals is not None:
                binding = next(
                    (
                        token.text
                        for token in prefix[let_index + 1 : equals]
                        if token.kind == "ident" and token.text != "mut"
                    ),
                    None,
                )
                if binding is not None and binding.startswith("_"):
                    return True
        for index in range(boundary + 1, call):
            if tokens[index].text != "drop" or index + 1 >= len(tokens):
                continue
            if tokens[index + 1].text == "(" and _matching(tokens, index + 1) > call:
                return True
    return False


def method_call_counts(
    tokens: Sequence[RustToken], methods: frozenset[str]
) -> dict[str, int]:
    counts = {method: 0 for method in methods}
    for index in range(len(tokens) - 2):
        if (
            tokens[index].text == "."
            and tokens[index + 1].text in methods
            and tokens[index + 2].text == "("
        ):
            counts[tokens[index + 1].text] += 1
    return counts


def method_reference_count(tokens: Sequence[RustToken], method: str) -> int:
    """Count receiver and path references, including non-invoked function items."""
    return sum(
        token.text == method and index > 0 and tokens[index - 1].text in {".", "::"}
        for index, token in enumerate(tokens)
    )


def self_field_method_call_arguments(
    tokens: Sequence[RustToken], method: str, *, depth: int | None = None
) -> tuple[tuple[str, tuple[RustToken, ...]], ...]:
    """Return receiver fields and argument tokens for direct self-field calls."""
    depths = _brace_depths(tokens)
    calls: list[tuple[str, tuple[RustToken, ...]]] = []
    for index in range(len(tokens) - 5):
        if not (
            tokens[index].text == "self"
            and tokens[index + 1].text == "."
            and tokens[index + 2].kind == "ident"
            and tokens[index + 3].text == "."
            and tokens[index + 4].text == method
            and tokens[index + 5].text == "("
            and (depth is None or depths[index] == depth)
            and not _has_conditional_outer_attribute(tokens, index)
        ):
            continue
        closing = _matching(tokens, index + 5)
        calls.append(
            (tokens[index + 2].text, tuple(tokens[index + 6 : closing]))
        )
    return tuple(calls)


def top_level_arguments(
    tokens: Sequence[RustToken],
) -> tuple[tuple[RustToken, ...], ...]:
    """Split one delimiter-free argument list at top-level commas."""
    arguments: list[tuple[RustToken, ...]] = []
    start = 0
    stack: list[str] = []
    for index, token in enumerate(tokens):
        if token.text in OPEN_TO_CLOSE:
            stack.append(OPEN_TO_CLOSE[token.text])
        elif token.text in CLOSE:
            if not stack or stack.pop() != token.text:
                raise ValueError(f"mismatched Rust delimiter {token.text!r}")
        elif token.text == "," and not stack:
            arguments.append(tuple(tokens[start:index]))
            start = index + 1
    if start < len(tokens):
        arguments.append(tuple(tokens[start:]))
    return tuple(arguments)


def simple_let_method_bindings(
    tokens: Sequence[RustToken], method: str, *, depth: int | None = None
) -> tuple[tuple[str, str], ...]:
    """Return `(binding, receiver)` for direct `let binding = receiver.method(...)`."""
    depths = _brace_depths(tokens)
    return tuple(
        (tokens[index - 4].text, tokens[index - 2].text)
        for index in range(5, len(tokens) - 1)
        if tokens[index - 5].text == "let"
        and tokens[index - 4].kind == "ident"
        and tokens[index - 3].text == "="
        and tokens[index - 2].kind == "ident"
        and tokens[index - 1].text == "."
        and tokens[index].text == method
        and tokens[index + 1].text == "("
        and (depth is None or depths[index - 5] == depth)
        and not _has_conditional_outer_attribute(tokens, index - 5)
    )


def self_field_let_method_bindings(
    tokens: Sequence[RustToken], method: str, *, depth: int | None = None
) -> tuple[tuple[str, str], ...]:
    """Return `(binding, field)` for `let binding = self.field.method(...)`."""
    depths = _brace_depths(tokens)
    return tuple(
        (tokens[index - 6].text, tokens[index - 2].text)
        for index in range(7, len(tokens) - 1)
        if tokens[index - 7].text == "let"
        and tokens[index - 6].kind == "ident"
        and tokens[index - 5].text == "="
        and tokens[index - 4].text == "self"
        and tokens[index - 3].text == "."
        and tokens[index - 2].kind == "ident"
        and tokens[index - 1].text == "."
        and tokens[index].text == method
        and tokens[index + 1].text == "("
        and (depth is None or depths[index - 7] == depth)
        and not _has_conditional_outer_attribute(tokens, index - 7)
    )


def conditional_compilation_attribute_count(tokens: Sequence[RustToken]) -> int:
    """Count source-level `cfg` and `cfg_attr` attributes."""
    return token_sequence_count(tokens, ("#", "[", "cfg")) + token_sequence_count(
        tokens, ("#", "[", "cfg_attr")
    )


def _has_conditional_outer_attribute(
    tokens: Sequence[RustToken], item: int
) -> bool:
    cursor = item
    while cursor > 0 and tokens[cursor - 1].text in {
        "async",
        "const",
        "default",
        "unsafe",
    }:
        cursor -= 1
    if cursor > 0 and tokens[cursor - 1].text == ")":
        opening = _matching_reverse(tokens, cursor - 1)
        if opening > 0 and tokens[opening - 1].text == "pub":
            cursor = opening - 1
    elif cursor > 0 and tokens[cursor - 1].text == "pub":
        cursor -= 1

    while cursor > 1 and tokens[cursor - 1].text == "]":
        opening = _matching_reverse(tokens, cursor - 1)
        if opening == 0 or tokens[opening - 1].text != "#":
            break
        attribute = tokens[opening + 1 : cursor - 1]
        if attribute and attribute[0].text in {"cfg", "cfg_attr"}:
            return True
        cursor = opening - 1
    return False


def struct_fields_with_type(
    tokens: Sequence[RustToken], *, owner: str, type_name: str
) -> tuple[str, ...]:
    """Return named fields whose declared type mentions one exact type identifier."""
    item = _find_named_item(tokens, ("struct", owner))
    if item is None:
        return ()
    _, opening, closing = item
    fields: list[str] = []
    for declaration in top_level_arguments(tokens[opening + 1 : closing]):
        if conditional_compilation_attribute_count(declaration):
            continue
        colon = next(
            (index for index, token in enumerate(declaration) if token.text == ":"),
            None,
        )
        if colon is None or type_name not in identifiers(declaration[colon + 1 :]):
            continue
        name = next(
            (
                token.text
                for token in reversed(declaration[:colon])
                if token.kind == "ident" and token.text not in {"crate", "pub", "self", "super"}
            ),
            None,
        )
        if name is not None:
            fields.append(name)
    return tuple(fields)


def impl_method_bodies(
    tokens: Sequence[RustToken],
    *,
    owner: str,
    method: str,
    trait: str | None = None,
) -> tuple[tuple[RustToken, ...], ...]:
    """Return exact method bodies from matching top-level inherent or trait impls."""
    depths = _brace_depths(tokens)
    bodies: list[tuple[RustToken, ...]] = []
    index = 0
    while index < len(tokens):
        if depths[index] != 0 or tokens[index].text != "impl":
            index += 1
            continue
        if _has_conditional_outer_attribute(tokens, index):
            index += 1
            continue

        opening = index + 1
        while opening < len(tokens) and tokens[opening].text != "{":
            opening += 1
        if opening == len(tokens):
            break
        closing = _matching(tokens, opening)
        header = tokens[index:opening]
        owner_matches = _impl_target_owner(header) == owner
        trait_matches = _impl_trait_root(header) == trait
        if not owner_matches or not trait_matches:
            index = closing + 1
            continue

        cursor = opening + 1
        while cursor < closing:
            if depths[cursor] != depths[opening] + 1 or tokens[cursor].text != "fn":
                cursor += 1
                continue
            if cursor + 1 >= closing or tokens[cursor + 1].text != method:
                cursor += 1
                continue
            if _has_conditional_outer_attribute(tokens, cursor):
                cursor += 1
                continue

            body_opening = cursor + 2
            stack: list[str] = []
            while body_opening < closing:
                text = tokens[body_opening].text
                if text in OPEN_TO_CLOSE:
                    if text == "{" and not stack:
                        break
                    stack.append(OPEN_TO_CLOSE[text])
                elif text in CLOSE and stack:
                    stack.pop()
                elif text == ";" and not stack:
                    break
                body_opening += 1
            if body_opening < closing and tokens[body_opening].text == "{":
                body_closing = _matching(tokens, body_opening)
                bodies.append(tuple(tokens[body_opening + 1 : body_closing]))
                cursor = body_closing + 1
            else:
                cursor = body_opening + 1
        index = closing + 1
    return tuple(bodies)


def legacy_future_call_counts(tokens: Sequence[RustToken]) -> tuple[int, int]:
    counts = method_call_counts(tokens, LEGACY_FUTURE_METHODS)
    return counts["spawn_future_to_inbox"], counts["spawn_local_future_to_inbox"]


def direct_dispatcher_call_counts(tokens: Sequence[RustToken]) -> tuple[int, int, int, int]:
    counts = {method: 0 for method in DISPATCHER_METHODS}
    methods = frozenset(DISPATCHER_METHODS)
    dispatcher_names = {"Dispatcher"}
    dispatcher_names.update(
        edge.name
        for edge in _renamed_use_edges(tokens)
        if "Dispatcher" in edge.dependencies
    )
    for index in range(len(tokens) - 2):
        method = tokens[index + 1].text
        if not (
            tokens[index].text == "."
            and method in methods
            and tokens[index + 2].text == "("
        ):
            continue
        if method == "wake" and _matching(tokens, index + 2) == index + 3:
            continue
        counts[method] += 1
    for index in range(2, len(tokens) - 1):
        method = tokens[index].text
        if not (
            method in methods
            and tokens[index - 1].text == "::"
        ):
            continue
        boundary = index - 2
        while boundary >= 0 and tokens[boundary].text not in {";", "{", "}"}:
            boundary -= 1
        qualifier = tokens[boundary + 1 : index - 1]
        if identifiers(qualifier) & dispatcher_names:
            counts[method] += 1
    return tuple(counts[method] for method in DISPATCHER_METHODS)


def _brace_depths(tokens: Sequence[RustToken]) -> list[int]:
    depths: list[int] = []
    depth = 0
    for token in tokens:
        depths.append(depth)
        if token.text == "{":
            depth += 1
        elif token.text == "}":
            depth -= 1
    return depths


def _matching_reverse(tokens: Sequence[RustToken], closing: int) -> int:
    opening_for = {value: key for key, value in OPEN_TO_CLOSE.items()}
    expected = opening_for.get(tokens[closing].text)
    if expected is None:
        raise ValueError(f"token {tokens[closing].text!r} is not a closing delimiter")
    stack = [expected]
    for index in range(closing - 1, -1, -1):
        text = tokens[index].text
        if text in opening_for:
            stack.append(opening_for[text])
        elif text in OPEN_TO_CLOSE:
            if not stack or stack.pop() != text:
                raise ValueError(f"mismatched Rust delimiter {text!r}")
            if not stack:
                return index
    raise ValueError(f"unterminated Rust delimiter ending at token {closing}")


def _has_cfg_attribute(tokens: Sequence[RustToken], item: int) -> bool:
    cursor = item - 1
    while cursor >= 0 and tokens[cursor].text == "]":
        opening = _matching_reverse(tokens, cursor)
        if opening == 0 or tokens[opening - 1].text != "#":
            break
        attribute = tokens[opening + 1 : cursor]
        first_ident = next(
            (token.text for token in attribute if token.kind == "ident"), None
        )
        if first_ident in {"cfg", "cfg_attr"}:
            return True
        cursor = opening - 2
    return False


def _find_named_item(
    tokens: Sequence[RustToken], prefix: Sequence[str]
) -> tuple[int, int, int] | None:
    width = len(prefix)
    depths = _brace_depths(tokens)
    for index in range(len(tokens) - width + 1):
        if depths[index] != 0:
            continue
        if tuple(token.text for token in tokens[index : index + width]) != tuple(prefix):
            continue
        opening = index + width
        while opening < len(tokens) and tokens[opening].text != "{":
            opening += 1
        if opening < len(tokens):
            return index, opening, _matching(tokens, opening)
    return None


def _find_named_block(
    tokens: Sequence[RustToken], prefix: Sequence[str]
) -> tuple[int, int] | None:
    item = _find_named_item(tokens, prefix)
    return None if item is None else item[1:]


def _top_level_impls(
    tokens: Sequence[RustToken],
) -> list[tuple[list[RustToken], int, int]]:
    depths = _brace_depths(tokens)
    blocks: list[tuple[list[RustToken], int, int]] = []
    index = 0
    while index < len(tokens):
        if depths[index] != 0 or tokens[index].text != "impl":
            index += 1
            continue
        opening = index + 1
        while opening < len(tokens) and tokens[opening].text != "{":
            opening += 1
        if opening == len(tokens):
            break
        closing = _matching(tokens, opening)
        blocks.append((list(tokens[index:opening]), opening, closing))
        index = closing + 1
    return blocks


def _top_level_type_items(
    tokens: Sequence[RustToken], *, recurse_modules: bool = True
) -> list[NamedTypeItem]:
    """Return named top-level type items and their conservative dependencies."""

    depths = _brace_depths(tokens)
    items: list[NamedTypeItem] = []
    index = 0
    while index < len(tokens):
        if depths[index] != 0:
            index += 1
            continue

        start = index
        public = False
        cursor = index
        if tokens[cursor].text == "pub":
            public = cursor + 1 >= len(tokens) or tokens[cursor + 1].text != "("
            cursor += 1
            if cursor < len(tokens) and tokens[cursor].text == "(":
                cursor = _matching(tokens, cursor) + 1
        if cursor >= len(tokens) or tokens[cursor].text not in {
            "enum",
            "mod",
            "struct",
            "type",
            "union",
        }:
            index += 1
            continue

        keyword = tokens[cursor].text
        name_index = next(
            (
                candidate
                for candidate in range(cursor + 1, len(tokens))
                if tokens[candidate].kind == "ident"
            ),
            None,
        )
        if name_index is None:
            break
        name = tokens[name_index].text

        if keyword == "mod":
            opening = name_index + 1
            while opening < len(tokens) and tokens[opening].text not in {"{", ";"}:
                opening += 1
            if opening < len(tokens) and tokens[opening].text == "{":
                closing = _matching(tokens, opening)
                if recurse_modules:
                    items.extend(_top_level_type_items(tokens[opening + 1 : closing]))
                index = closing + 1
            else:
                index = opening + 1
            continue

        end = name_index + 1
        stack: list[str] = []
        while end < len(tokens):
            text = tokens[end].text
            if text in OPEN_TO_CLOSE:
                if text == "{" and not stack and keyword in {"enum", "struct", "union"}:
                    end = _matching(tokens, end) + 1
                    if end < len(tokens) and tokens[end].text == ";":
                        end += 1
                    break
                stack.append(OPEN_TO_CLOSE[text])
            elif text in CLOSE:
                if stack:
                    stack.pop()
            elif text == ";" and not stack:
                end += 1
                break
            end += 1
        definition = list(tokens[start:end])
        dependencies = set(identifiers(definition))
        dependencies.discard(name)
        canonical = "".join(token.text for token in definition).replace(",)", ")")
        items.append(
            NamedTypeItem(
                name,
                frozenset(dependencies),
                public,
                canonical,
                tuple(definition),
            )
        )
        index = max(end, index + 1)
    return items


def _renamed_use_edges(
    tokens: Sequence[RustToken],
) -> list[RenamedUseEdge]:
    depths = _brace_depths(tokens)
    edges: list[RenamedUseEdge] = []
    index = 0
    while index < len(tokens):
        if depths[index] != 0:
            index += 1
            continue
        public = False
        cursor = index
        if tokens[cursor].text == "pub":
            public = cursor + 1 >= len(tokens) or tokens[cursor + 1].text != "("
            cursor += 1
            if cursor < len(tokens) and tokens[cursor].text == "(":
                cursor = _matching(tokens, cursor) + 1
        if cursor >= len(tokens) or tokens[cursor].text != "use":
            if cursor < len(tokens) and tokens[cursor].text == "mod":
                name_index = next(
                    (
                        candidate
                        for candidate in range(cursor + 1, len(tokens))
                        if tokens[candidate].kind == "ident"
                    ),
                    None,
                )
                if name_index is not None:
                    opening = name_index + 1
                    while opening < len(tokens) and tokens[opening].text not in {"{", ";"}:
                        opening += 1
                    if opening < len(tokens) and tokens[opening].text == "{":
                        closing = _matching(tokens, opening)
                        edges.extend(_renamed_use_edges(tokens[opening + 1 : closing]))
                        index = closing + 1
                        continue
            index += 1
            continue
        end = cursor + 1
        while end < len(tokens) and tokens[end].text != ";":
            end += 1
        declaration = tokens[cursor + 1 : end]
        for alias in range(len(declaration) - 1):
            if declaration[alias].text != "as":
                continue
            alias_name = declaration[alias + 1]
            if alias_name.kind != "ident":
                continue
            edges.append(
                RenamedUseEdge(
                    alias_name.text,
                    identifiers(declaration[:alias]),
                    public,
                    tuple(tokens[index : end + 1]),
                )
            )
        index = end + 1
    return edges


def _all_renamed_use_edges(tokens: Sequence[RustToken]) -> list[RenamedUseEdge]:
    edges: list[RenamedUseEdge] = []
    for index, token in enumerate(tokens):
        if token.text != "use":
            continue
        start = index
        public = False
        if index > 0 and tokens[index - 1].text == "pub":
            start = index - 1
            public = True
        elif index > 0 and tokens[index - 1].text == ")":
            opening = _matching_reverse(tokens, index - 1)
            if opening > 0 and tokens[opening - 1].text == "pub":
                start = opening - 1
        end = index + 1
        while end < len(tokens) and tokens[end].text != ";":
            end += 1
        declaration = tokens[index + 1 : end]
        for alias in range(len(declaration) - 1):
            if declaration[alias].text != "as":
                continue
            alias_name = declaration[alias + 1]
            if alias_name.kind != "ident":
                continue
            edges.append(
                RenamedUseEdge(
                    alias_name.text,
                    identifiers(declaration[:alias]),
                    public,
                    tuple(tokens[start : end + 1]),
                )
            )
    return edges


def _transitive_type_names(
    token_groups: Sequence[Sequence[RustToken]],
    seeds: frozenset[str],
    retention_prefixes: dict[str, str],
) -> frozenset[str]:
    dependencies: dict[str, set[str]] = {}
    declarations: dict[str, list[str]] = {}
    for tokens in token_groups:
        for item in _top_level_type_items(tokens):
            dependencies.setdefault(item.name, set()).update(item.dependencies)
            declarations.setdefault(item.name, []).append(item.canonical)
        for edge in _renamed_use_edges(tokens):
            dependencies.setdefault(edge.name, set()).update(edge.dependencies)

    valid_retention_boundaries = {
        name
        for name, prefix in retention_prefixes.items()
        if len(declarations.get(name, ())) == 1
        and declarations[name][0].startswith(prefix)
    }

    tainted = set(seeds)
    changed = True
    while changed:
        changed = False
        for name, item_dependencies in dependencies.items():
            if (
                name not in tainted
                and name not in valid_retention_boundaries
                and item_dependencies & tainted
            ):
                tainted.add(name)
                changed = True
    return frozenset(tainted)


def execution_port_type_names(
    token_groups: Sequence[Sequence[RustToken]],
) -> frozenset[str]:
    """Resolve named wrappers that transitively contain an execution capability type.

    The graph deliberately over-approximates Rust name resolution across runtime modules. A name
    collision can therefore require an explicit rename, but a private or cross-module wrapper
    cannot hide a construction-bound port from the public-surface check.
    """

    return _transitive_type_names(
        token_groups,
        EXECUTION_PORT_SURFACE_IDENTIFIERS,
        EXECUTION_PORT_RETENTION_PREFIXES,
    )


def managed_driver_type_names(
    token_groups: Sequence[Sequence[RustToken]],
) -> frozenset[str]:
    """Resolve named wrappers that transitively contain an opaque managed driver."""

    return _transitive_type_names(
        token_groups,
        MANAGED_DRIVER_SURFACE_IDENTIFIERS,
        MANAGED_DRIVER_RETENTION_PREFIXES,
    )


def subscription_raw_type_names(
    token_groups: Sequence[Sequence[RustToken]],
) -> frozenset[str]:
    """Resolve wrappers that transitively retain raw Subscription capabilities."""

    return _transitive_type_names(
        token_groups,
        RAW_SUBSCRIPTION_IDENTIFIERS,
        RAW_SUBSCRIPTION_RETENTION_PREFIXES,
    )


def _after_impl_generics(header: Sequence[RustToken]) -> int:
    cursor = 1
    if cursor >= len(header) or header[cursor].text != "<":
        return cursor
    depth = 1
    cursor += 1
    while cursor < len(header) and depth:
        if header[cursor].text == "<":
            depth += 1
        elif header[cursor].text == ">":
            depth -= 1
        cursor += 1
    return cursor


def _impl_trait_separator(header: Sequence[RustToken]) -> int | None:
    angle_depth = 0
    for index in range(_after_impl_generics(header), len(header)):
        text = header[index].text
        if text == "<":
            angle_depth += 1
        elif text == ">" and angle_depth:
            angle_depth -= 1
        elif angle_depth == 0 and text == "where":
            return None
        elif angle_depth == 0 and text == "for":
            return index
    return None


def _impl_target_start(header: Sequence[RustToken]) -> int | None:
    if not header or header[0].text != "impl":
        return None
    separator = _impl_trait_separator(header)
    cursor = separator + 1 if separator is not None else _after_impl_generics(header)
    while cursor < len(header) and header[cursor].text in {"const", "unsafe"}:
        cursor += 1
    return cursor


def _impl_target_path(header: Sequence[RustToken]) -> tuple[str, ...] | None:
    cursor = _impl_target_start(header)
    if cursor is None:
        return None
    if cursor < len(header) and header[cursor].text == "::":
        cursor += 1
    path: list[str] = []
    while cursor < len(header):
        token = header[cursor]
        if token.text in {"<", "where"}:
            break
        if token.kind != "ident" or token.text in {"dyn", "mut"}:
            return None
        path.append(token.text)
        cursor += 1
        if cursor >= len(header) or header[cursor].text in {"<", "where"}:
            break
        if header[cursor].text != "::":
            return None
        cursor += 1
    return tuple(path) if path else None


def _impl_target_owner(header: Sequence[RustToken]) -> str | None:
    path = _impl_target_path(header)
    return "::".join(path) if path is not None else None


def _impl_targets(header: Sequence[RustToken], name: str) -> bool:
    return _impl_target_path(header) == (name,)


def _impl_trait_root(header: Sequence[RustToken]) -> str | None:
    separator = _impl_trait_separator(header)
    if separator is None:
        return None
    cursor = _after_impl_generics(header)
    while cursor < separator and header[cursor].text in {"!", "const", "unsafe"}:
        cursor += 1
    path: list[str] = []
    while cursor < separator:
        token = header[cursor]
        if token.text == "<":
            break
        if token.kind == "ident" and token.text not in {"dyn", "mut"}:
            path.append(token.text)
        cursor += 1
    return path[-1] if path else None


def _module_attributes(
    tokens: Sequence[RustToken], index: int
) -> tuple[tuple[str, ...], ...]:
    if tokens[index].text != "mod":
        return ()
    cursor = index - 1
    if cursor >= 0 and tokens[cursor].text == "pub":
        cursor -= 1
    elif cursor >= 0 and tokens[cursor].text == ")":
        opening = _matching_reverse(tokens, cursor)
        if opening > 0 and tokens[opening - 1].text == "pub":
            cursor = opening - 2
    attributes: list[tuple[str, ...]] = []
    while cursor >= 0 and tokens[cursor].text == "]":
        opening = _matching_reverse(tokens, cursor)
        if opening == 0 or tokens[opening - 1].text != "#":
            break
        attributes.append(
            tuple(candidate.text for candidate in tokens[opening + 1 : cursor])
        )
        cursor = opening - 2
    attributes.reverse()
    return tuple(attributes)


def _module_has_exact_cfg_test_attribute(
    tokens: Sequence[RustToken], index: int
) -> bool:
    return ("cfg", "(", "test", ")") in _module_attributes(tokens, index)


def _rust_string_literal_value(literal: str) -> str | None:
    if literal.startswith('"'):
        if not literal.endswith('"') or "\\" in literal[1:-1]:
            return None
        return literal[1:-1]

    if not literal.startswith("r"):
        return None
    opening_quote = literal.find('"', 1)
    if opening_quote == -1:
        return None
    hashes = literal[1:opening_quote]
    if any(character != "#" for character in hashes):
        return None
    suffix = f'"{hashes}'
    if not literal.endswith(suffix):
        return None
    return literal[opening_quote + 1 : -len(suffix)]


def _split_top_level_meta_items(tokens: Sequence[str]) -> tuple[tuple[str, ...], ...]:
    items: list[tuple[str, ...]] = []
    current: list[str] = []
    stack: list[str] = []
    for token in tokens:
        if token == "," and not stack:
            items.append(tuple(current))
            current = []
            continue
        current.append(token)
        if token in OPEN_TO_CLOSE:
            stack.append(OPEN_TO_CLOSE[token])
        elif token in CLOSE and stack and token == stack[-1]:
            stack.pop()
    items.append(tuple(current))
    return tuple(items)


def _path_meta_value(meta: Sequence[str]) -> tuple[bool, str | None, bool]:
    if not meta or meta[0] != "path":
        return False, None, False
    if len(meta) != 3 or meta[1] != "=":
        return True, None, True
    value = _rust_string_literal_value(meta[2])
    return True, value, value is None


def _conditional_path_attributes(
    attribute: Sequence[str],
) -> tuple[tuple[str, ...], bool]:
    if (
        len(attribute) < 4
        or attribute[0] != "cfg_attr"
        or attribute[1] != "("
        or attribute[-1] != ")"
    ):
        return (), False

    meta_items = _split_top_level_meta_items(attribute[2:-1])
    if len(meta_items) < 2:
        return (), False
    path_overrides: list[str] = []
    unresolved_path_attribute = False
    for meta in meta_items[1:]:
        found, value, unresolved = _path_meta_value(meta)
        if found:
            unresolved_path_attribute |= unresolved
            if value is not None:
                path_overrides.append(value)
            continue
        if meta and meta[0] == "cfg_attr":
            nested, nested_unresolved = _conditional_path_attributes(meta)
            path_overrides.extend(nested)
            unresolved_path_attribute |= nested_unresolved
    return tuple(path_overrides), unresolved_path_attribute


def _module_path_attributes(
    attributes: Sequence[tuple[str, ...]],
) -> tuple[tuple[str, ...], bool, bool]:
    path_overrides: list[str] = []
    unconditional_path = False
    unresolved_path_attribute = False

    for attribute in attributes:
        found, value, unresolved = _path_meta_value(attribute)
        if found:
            unconditional_path = True
            unresolved_path_attribute |= unresolved
            if value is not None:
                path_overrides.append(value)
            continue

        if not attribute or attribute[0] != "cfg_attr":
            continue
        conditional_paths, conditional_unresolved = _conditional_path_attributes(
            attribute
        )
        path_overrides.extend(conditional_paths)
        unresolved_path_attribute |= conditional_unresolved

    return (
        tuple(dict.fromkeys(path_overrides)),
        not unconditional_path,
        unresolved_path_attribute,
    )


def _append_module_path(
    bases: Sequence[ModulePathCandidate], *components: str
) -> tuple[ModulePathCandidate, ...]:
    return tuple(
        ModulePathCandidate(
            base.source_file_relative,
            (*base.components, *components),
        )
        for base in bases
    )


def _deduplicate_module_paths(
    candidates: Sequence[ModulePathCandidate],
) -> tuple[ModulePathCandidate, ...]:
    return tuple(dict.fromkeys(candidates))


def _module_path_origins(
    inline_bases: tuple[ModulePathCandidate, ...] | None,
    *,
    explicit_path: bool,
) -> tuple[ModulePathCandidate, ...]:
    if inline_bases is not None:
        return inline_bases
    return (ModulePathCandidate(explicit_path, ()),)


def _external_module_path_candidates(
    name: str,
    path_overrides: Sequence[str],
    default_path_possible: bool,
    inline_bases: tuple[ModulePathCandidate, ...] | None,
) -> tuple[ModulePathCandidate, ...]:
    candidates: list[ModulePathCandidate] = []
    explicit_origins = _module_path_origins(
        inline_bases, explicit_path=True
    )
    for path_override in path_overrides:
        candidates.extend(_append_module_path(explicit_origins, path_override))
    if default_path_possible:
        default_origins = _module_path_origins(
            inline_bases, explicit_path=False
        )
        candidates.extend(_append_module_path(default_origins, f"{name}.rs"))
        candidates.extend(_append_module_path(default_origins, name, "mod.rs"))
    return _deduplicate_module_paths(candidates)


def _inline_module_bases(
    name: str,
    path_overrides: Sequence[str],
    default_path_possible: bool,
    unresolved_path_attribute: bool,
    inline_bases: tuple[ModulePathCandidate, ...] | None,
) -> tuple[ModulePathCandidate, ...]:
    bases: list[ModulePathCandidate] = []
    explicit_origins = _module_path_origins(
        inline_bases, explicit_path=True
    )
    for path_override in path_overrides:
        bases.extend(_append_module_path(explicit_origins, path_override))
    if default_path_possible or unresolved_path_attribute:
        default_origins = _module_path_origins(
            inline_bases, explicit_path=False
        )
        bases.extend(_append_module_path(default_origins, name))
    return _deduplicate_module_paths(bases)


def _cfg_test_module_ranges(tokens: Sequence[RustToken]) -> tuple[tuple[int, int], ...]:
    ranges: list[tuple[int, int]] = []
    for index, token in enumerate(tokens):
        if token.text != "mod" or not _module_has_exact_cfg_test_attribute(tokens, index):
            continue
        opening = index + 1
        while opening < len(tokens) and tokens[opening].text not in {"{", ";"}:
            opening += 1
        if opening < len(tokens) and tokens[opening].text == "{":
            ranges.append((opening, _matching(tokens, opening)))
    return tuple(ranges)


def external_module_declarations(
    tokens: Sequence[RustToken],
) -> tuple[ExternalModuleDeclaration, ...]:
    """Return out-of-line edges, including those nested below inline modules."""

    declarations: list[ExternalModuleDeclaration] = []

    def visit(
        scope: Sequence[RustToken],
        inline_bases: tuple[ModulePathCandidate, ...] | None,
        inherited_cfg_test: bool,
        inherited_unresolved_path: bool,
    ) -> None:
        depths = _brace_depths(scope)
        inline_module_openings: set[int] = set()
        for index, token in enumerate(scope):
            if (
                token.text != "mod"
                or depths[index] != 0
                or index + 2 >= len(scope)
                or scope[index + 1].kind != "ident"
            ):
                continue
            attributes = _module_attributes(scope, index)
            cfg_test = inherited_cfg_test or (
                ("cfg", "(", "test", ")") in attributes
            )
            (
                path_overrides,
                default_path_possible,
                unresolved_path_attribute,
            ) = _module_path_attributes(attributes)
            name = scope[index + 1].text
            boundary = index + 2
            while boundary < len(scope) and scope[boundary].text not in {"{", ";"}:
                boundary += 1
            if boundary == len(scope):
                continue
            if scope[boundary].text == ";":
                declarations.append(
                    ExternalModuleDeclaration(
                        cfg_test,
                        _external_module_path_candidates(
                            name,
                            path_overrides,
                            default_path_possible,
                            inline_bases,
                        ),
                        inherited_unresolved_path
                        or unresolved_path_attribute,
                    )
                )
            else:
                inline_module_openings.add(boundary)
            if scope[boundary].text == "{":
                closing = _matching(scope, boundary)
                visit(
                    scope[boundary + 1 : closing],
                    _inline_module_bases(
                        name,
                        path_overrides,
                        default_path_possible,
                        unresolved_path_attribute,
                        inline_bases,
                    ),
                    cfg_test,
                    inherited_unresolved_path
                    or unresolved_path_attribute,
                )

        for index, token in enumerate(scope):
            if (
                token.text != "{"
                or depths[index] != 0
                or index in inline_module_openings
            ):
                continue
            closing = _matching(scope, index)
            visit(
                scope[index + 1 : closing],
                inline_bases,
                inherited_cfg_test,
                inherited_unresolved_path,
            )

    visit(tokens, None, False, False)
    return tuple(declarations)


def _without_cfg_test_module_bodies(
    tokens: Sequence[RustToken],
) -> tuple[RustToken, ...]:
    ignored = _cfg_test_module_ranges(tokens)
    if not ignored:
        return tuple(tokens)
    return tuple(
        token
        for index, token in enumerate(tokens)
        if not any(start < index < end for start, end in ignored)
    )


def production_contract_tokens(tokens: Sequence[RustToken]) -> tuple[RustToken, ...]:
    """Remove exact inline `cfg(test)` bodies before production contract analysis."""

    return _without_cfg_test_module_bodies(tokens)


def _macro_rules_definitions(
    tokens: Sequence[RustToken],
) -> tuple[tuple[str, str, int, int], ...]:
    depths = _brace_depths(tokens)
    definitions: list[tuple[str, str, int, int]] = []
    for index in range(len(tokens) - 3):
        if not (
            tokens[index].text == "macro_rules"
            and tokens[index + 1].text == "!"
            and tokens[index + 2].kind == "ident"
            and tokens[index + 3].text in OPEN_TO_CLOSE
        ):
            continue
        closing = _matching(tokens, index + 3)
        canonical = "".join(token.text for token in tokens[index : closing + 1])
        definitions.append((tokens[index + 2].text, canonical, depths[index], index))
    return tuple(definitions)


def _has_outer_attribute(tokens: Sequence[RustToken], item: int) -> bool:
    if item == 0 or tokens[item - 1].text != "]":
        return False
    opening = _matching_reverse(tokens, item - 1)
    return opening > 0 and tokens[opening - 1].text == "#"


def _has_macro_shadowing_import(tokens: Sequence[RustToken], name: str) -> bool:
    for index, token in enumerate(tokens):
        if token.text != "use":
            continue
        end = index + 1
        while end < len(tokens) and tokens[end].text != ";":
            end += 1
        declaration = tokens[index + 1 : end]
        if name in identifiers(declaration) or any(
            candidate.text == "*" for candidate in declaration
        ):
            return True
    return False


def canonical_macro_declared(
    tokens: Sequence[RustToken], name: str, expected_sha256: str
) -> bool:
    """Bind an internal macro exception to one exact, whitespace-insensitive definition."""

    production = _without_cfg_test_module_bodies(tokens)
    matches = [
        (canonical, depth, index)
        for candidate, canonical, depth, index in _macro_rules_definitions(production)
        if candidate == name
    ]
    if (
        len(matches) != 1
        or matches[0][1] != 0
        or _has_outer_attribute(production, matches[0][2])
    ):
        return False
    observed = hashlib.sha256(matches[0][0].encode("utf-8")).hexdigest()
    return observed == expected_sha256 and not _has_macro_shadowing_import(
        production, name
    )


def protected_macro_invocation_errors(
    tokens: Sequence[RustToken],
    *,
    protected_types: frozenset[str],
    protected_kind: str,
    expected_top_level_invocations: tuple[str, ...] = (),
) -> list[str]:
    """Reject source-visible macros that can synthesize a protected contract surface.

    Rust macro expansion is intentionally outside this token checker. Production macro calls that
    carry protected type names therefore fail closed unless both their definition and full call are
    bound by the repository checker. Exact `cfg(test)` module bodies remain available for fakes.
    """

    production = _without_cfg_test_module_bodies(tokens)
    depths = _brace_depths(production)
    expected = Counter(expected_top_level_invocations)
    observed_expected: Counter[str] = Counter()
    errors: list[str] = []
    for index in range(len(production) - 2):
        if not (
            production[index].kind == "ident"
            and production[index + 1].text == "!"
            and production[index + 2].text in OPEN_TO_CLOSE
        ):
            continue
        closing = _matching(production, index + 2)
        invocation = production[index : closing + 1]
        protected = sorted(identifiers(invocation[3:-1]) & protected_types)
        if not protected:
            continue
        canonical = "".join(token.text for token in invocation)
        if canonical in expected:
            observed_expected[canonical] += 1
            if (
                depths[index] == 0
                and (index == 0 or production[index - 1].text != "::")
                and observed_expected[canonical] <= expected[canonical]
            ):
                continue
            errors.append(
                f"canonical internal macro invocation {production[index].text}! must occur "
                "only at its exact top-level span and multiplicity"
            )
            continue
        errors.append(
            f"macro invocation {production[index].text}! carries protected {protected_kind} "
            f"types outside the canonical internal-macro allowlist: {protected}"
        )
    if expected and observed_expected != expected:
        errors.append(
            "canonical internal macro invocation multiset differs from the repository contract"
        )
    return errors


def execution_capability_impl_errors(tokens: Sequence[RustToken]) -> list[str]:
    """Reject executor implementations from production runtime-owner source.

    The runtime consumes construction-bound execution ports; concrete adapters belong outside the
    owner crate. Scanning every token also covers item-bearing const blocks and macro definitions,
    while exact `cfg(test)` module bodies remain available for local fakes.
    """

    ignored = _cfg_test_module_ranges(tokens)
    errors: list[str] = []
    for index, token in enumerate(tokens):
        if token.text != "impl" or any(start < index < end for start, end in ignored):
            continue
        opening = index + 1
        while opening < len(tokens) and tokens[opening].text not in {"{", ";"}:
            opening += 1
        if opening == len(tokens) or tokens[opening].text != "{":
            continue
        header = tokens[index:opening]
        trait_name = _impl_trait_root(header)
        if trait_name in {"Dispatcher", "FutureSpawner"}:
            errors.append(
                f"runtime owner must not implement construction-bound {trait_name}"
            )
    return errors


def canonical_owner_declared(
    tokens: Sequence[RustToken], name: str, canonical_declaration: str
) -> bool:
    matches = [
        item
        for item in _top_level_type_items(tokens, recurse_modules=False)
        if item.name == name and item.canonical == canonical_declaration
    ]
    return len(matches) == 1


def execution_capability_alias_errors(tokens: Sequence[RustToken]) -> list[str]:
    errors: list[str] = []
    for edge in _all_renamed_use_edges(_without_cfg_test_module_bodies(tokens)):
        capability = sorted(edge.dependencies & {"Dispatcher", "FutureSpawner"})
        if capability:
            errors.append(
                f"runtime owner must not rename construction-bound capability {capability} "
                f"as {edge.name}"
            )
    return errors


def _type_position_macro(tokens: Sequence[RustToken]) -> str | None:
    for index in range(len(tokens) - 2):
        if (
            tokens[index].kind == "ident"
            and tokens[index + 1].text == "!"
            and tokens[index + 2].text in OPEN_TO_CLOSE
        ):
            return tokens[index].text
    return None


def _public_trait_signature(
    tokens: Sequence[RustToken], start: int, opening: int, closing: int
) -> tuple[RustToken, ...]:
    signature = list(tokens[start:opening])
    cursor = opening + 1
    while cursor < closing:
        item_start = cursor
        stack: list[str] = []
        saw_function = False
        saw_const = False
        while cursor < closing:
            text = tokens[cursor].text
            if not stack and text == "fn":
                saw_function = True
            elif not stack and text == "const":
                saw_const = True
            if text in OPEN_TO_CLOSE:
                if text == "{" and not stack and tokens[cursor - 1].text != "!":
                    signature.extend(tokens[item_start:cursor])
                    cursor = _matching(tokens, cursor) + 1
                    break
                stack.append(OPEN_TO_CLOSE[text])
            elif text in CLOSE:
                if stack:
                    stack.pop()
            elif text == "=" and not stack and saw_const and not saw_function:
                signature.extend(tokens[item_start:cursor])
                while cursor < closing and tokens[cursor].text != ";":
                    cursor += 1
                cursor += 1
                break
            elif text == ";" and not stack:
                signature.extend(tokens[item_start : cursor + 1])
                cursor += 1
                break
            cursor += 1
        else:
            break
    return tuple(signature)


def _public_surface_exposures(tokens: Sequence[RustToken]) -> list[PublicSurfaceExposure]:
    impls = _top_level_impls(tokens)
    exposures: list[PublicSurfaceExposure] = []
    for item in _top_level_type_items(tokens):
        if item.public:
            exposures.append(
                PublicSurfaceExposure(
                    "type",
                    item.name,
                    item.dependencies,
                    item.signature,
                    canonical=item.canonical,
                )
            )
    for edge in _renamed_use_edges(tokens):
        if edge.public:
            exposures.append(
                PublicSurfaceExposure(
                    "import",
                    edge.name,
                    edge.dependencies,
                    edge.signature,
                )
            )
    for name, signature in _unrestricted_public_values(tokens):
        exposures.append(
            PublicSurfaceExposure(
                "value", name, identifiers(signature), tuple(signature)
            )
        )
    for name, signature, index in _unrestricted_public_functions(tokens):
        owner = next(
            (
                _impl_target_owner(header)
                for header, opening, closing in impls
                if opening < index < closing
            ),
            None,
        )
        exposures.append(
            PublicSurfaceExposure(
                "function",
                name,
                identifiers(signature),
                tuple(signature),
                index=index,
                owner=owner,
                canonical="".join(token.text for token in signature).replace(",)", ")"),
            )
        )

    index = 0
    while index < len(tokens) - 2:
        if tokens[index].text != "pub" or tokens[index + 1].text == "(":
            index += 1
            continue
        cursor = index + 1
        while cursor < len(tokens) and tokens[cursor].text in {"unsafe", "auto"}:
            cursor += 1
        if cursor >= len(tokens) - 1 or tokens[cursor].text != "trait":
            index += 1
            continue
        trait_name = tokens[cursor + 1].text
        opening = cursor + 2
        while opening < len(tokens) and tokens[opening].text != "{":
            opening += 1
        if opening == len(tokens):
            break
        closing = _matching(tokens, opening)
        signature = _public_trait_signature(tokens, index, opening, closing)
        exposures.append(
            PublicSurfaceExposure(
                "trait", trait_name, identifiers(signature), signature
            )
        )
        index = closing + 1

    depths = _brace_depths(tokens)
    for header, opening, closing in impls:
        if "for" not in [token.text for token in header]:
            continue
        body_depth = depths[opening] + 1
        index = opening + 1
        while index < closing:
            if depths[index] != body_depth or tokens[index].text != "type":
                index += 1
                continue
            end = index + 1
            while end < closing and tokens[end].text != ";":
                end += 1
            signature = tuple(tokens[index:end])
            exposures.append(
                PublicSurfaceExposure(
                    "associated type",
                    _impl_trait_root(header) or "<unknown>",
                    identifiers(signature),
                    signature,
                    owner=_impl_target_owner(header),
                )
            )
            index = end + 1
    return exposures


def _public_use_dependencies(
    tokens: Sequence[RustToken],
) -> list[frozenset[str]]:
    """Return conservative dependencies for every unrestricted public use tree."""

    depths = _brace_depths(tokens)
    dependencies: list[frozenset[str]] = []
    index = 0
    while index < len(tokens):
        if depths[index] != 0:
            index += 1
            continue
        if tokens[index].text == "pub" and index + 1 < len(tokens):
            if tokens[index + 1].text == "use":
                end = index + 2
                while end < len(tokens) and tokens[end].text != ";":
                    end += 1
                dependencies.append(identifiers(tokens[index + 2 : end]))
                index = end + 1
                continue
            if tokens[index + 1].text == "mod":
                opening = index + 2
                while opening < len(tokens) and tokens[opening].text not in {"{", ";"}:
                    opening += 1
                if opening < len(tokens) and tokens[opening].text == "{":
                    closing = _matching(tokens, opening)
                    dependencies.extend(
                        _public_use_dependencies(tokens[opening + 1 : closing])
                    )
                    index = closing + 1
                    continue
        index += 1
    return dependencies


def _unrestricted_public_functions(
    tokens: Sequence[RustToken], start: int = 0, end: int | None = None
) -> list[tuple[str, list[RustToken], int]]:
    end = len(tokens) if end is None else end
    functions: list[tuple[str, list[RustToken], int]] = []
    index = start
    while index < end:
        if tokens[index].text != "pub":
            index += 1
            continue
        cursor = index + 1
        if cursor < end and tokens[cursor].text == "(":
            index += 1
            continue
        while cursor < end:
            if tokens[cursor].text in {"async", "const", "default", "unsafe"}:
                cursor += 1
                continue
            if tokens[cursor].text == "extern":
                cursor += 1
                if cursor < end and tokens[cursor].text != "fn":
                    cursor += 1
                continue
            break
        if cursor >= end or tokens[cursor].text != "fn" or cursor + 1 >= end:
            index += 1
            continue
        name = tokens[cursor + 1].text
        signature_end = cursor + 2
        stack: list[str] = []
        while signature_end < end:
            text = tokens[signature_end].text
            if text in OPEN_TO_CLOSE:
                if text == "{" and not stack:
                    break
                stack.append(OPEN_TO_CLOSE[text])
            elif text in CLOSE:
                if stack:
                    stack.pop()
            elif text == ";" and not stack:
                break
            signature_end += 1
        functions.append((name, list(tokens[index:signature_end]), index))
        index = signature_end + 1
    return functions


def _unrestricted_public_values(
    tokens: Sequence[RustToken],
) -> list[tuple[str, list[RustToken]]]:
    values: list[tuple[str, list[RustToken]]] = []
    index = 0
    while index < len(tokens):
        if tokens[index].text != "pub":
            index += 1
            continue
        cursor = index + 1
        if cursor < len(tokens) and tokens[cursor].text == "(":
            index += 1
            continue
        if cursor >= len(tokens) or tokens[cursor].text not in {"const", "static"}:
            index += 1
            continue
        keyword = tokens[cursor].text
        cursor += 1
        if keyword == "const" and cursor < len(tokens) and tokens[cursor].text == "fn":
            index += 1
            continue
        if keyword == "static" and cursor < len(tokens) and tokens[cursor].text == "mut":
            cursor += 1
        if cursor >= len(tokens) or tokens[cursor].kind != "ident":
            index += 1
            continue
        name = tokens[cursor].text
        end = cursor + 1
        stack: list[str] = []
        while end < len(tokens):
            text = tokens[end].text
            if text in OPEN_TO_CLOSE:
                stack.append(OPEN_TO_CLOSE[text])
            elif text in CLOSE:
                if stack:
                    stack.pop()
            elif text in {"=", ";"} and not stack:
                break
            end += 1
        values.append((name, list(tokens[index:end])))
        index = end + 1
    return values


def _method_signatures(tokens: Sequence[RustToken], opening: int, closing: int) -> set[str]:
    signatures: set[str] = set()

    def record(start: int, end: int) -> None:
        canonical = "".join(token.text for token in tokens[start:end]).replace(",)", ")")
        signatures.add(canonical)

    index = opening + 1
    while index < closing:
        is_function = tokens[index].text == "fn" or (
            tokens[index].text == "pub"
            and index + 1 < closing
            and tokens[index + 1].text == "fn"
        )
        if not is_function:
            index += 1
            continue
        start = index
        cursor = index
        stack: list[str] = []
        while cursor < closing:
            text = tokens[cursor].text
            if text in OPEN_TO_CLOSE:
                if text == "{" and not stack:
                    record(start, cursor)
                    cursor = _matching(tokens, cursor)
                    break
                stack.append(OPEN_TO_CLOSE[text])
            elif text in CLOSE:
                if stack:
                    stack.pop()
            elif text == ";" and not stack:
                record(start, cursor)
                break
            cursor += 1
        index = cursor + 1
    return signatures


EXPECTED_SPAWNER_SIGNATURES = {
    "fnspawn_send(&self,driver:SendDriver)->Result<(),FutureSpawnRejected<SendDriver>>",
    "fnspawn_local(&self,driver:LocalDriver)->Result<(),FutureSpawnRejected<LocalDriver>>",
    "fnreserve_send(&self)->Result<SendDriverPermit,FutureSpawnRejectReason>",
    "fnreserve_local(&self)->Result<LocalDriverPermit,FutureSpawnRejectReason>",
    "fnbegin_close(&self)->Result<FutureDrain,FutureDrainClaimed>",
}

EXPECTED_LEGACY_SPAWNER_SIGNATURES = {
    "fnspawn_send(&self,driver:LegacySendFutureDriver)->Result<(),FutureSpawnRejected<LegacySendFutureDriver>>",
    "fnspawn_local(&self,driver:LegacyLocalFutureDriver)->Result<(),FutureSpawnRejected<LegacyLocalFutureDriver>>",
    "fnbegin_close(&self)->Result<FutureDrain,FutureDrainClaimed>",
}

EXPECTED_DISPATCHER_SIGNATURES = {
    "fndispatch_on_main_thread(&self,task:Runnable)",
    "fndispatch_background(&self,task:Runnable,priority:DispatchPriority)",
    "fndispatch_after(&self,delay:Duration,task:Runnable)",
    "fnwake(&self,window:Option<AppWindowId>)",
    "fnexec_capabilities(&self)->ExecCapabilities",
}


def _exact_method_errors(
    owner: str, observed: set[str], expected: set[str]
) -> list[str]:
    missing = sorted(expected - observed)
    unexpected = sorted(observed - expected)
    return [
        *(f"missing exact {owner} signature {signature}" for signature in missing),
        *(f"unexpected {owner} signature {signature}" for signature in unexpected),
    ]


def future_spawner_contract_errors(tokens: Sequence[RustToken]) -> list[str]:
    item = _find_named_item(tokens, ("pub", "unsafe", "trait", "FutureSpawner"))
    if item is None:
        return ["FutureSpawner must be a public unsafe trait"]
    index, opening, closing = item
    errors = []
    if _has_cfg_attribute(tokens, index):
        errors.append("FutureSpawner must not be cfg-gated")
    signatures = _method_signatures(tokens, opening, closing)
    errors.extend(
        _exact_method_errors("FutureSpawner", signatures, EXPECTED_SPAWNER_SIGNATURES)
    )
    return errors


def legacy_future_spawner_contract_errors(tokens: Sequence[RustToken]) -> list[str]:
    item = _find_named_item(tokens, ("pub", "trait", "LegacyFutureSpawner"))
    if item is None:
        return ["missing public LegacyFutureSpawner trait"]
    index, opening, closing = item
    errors = []
    if _has_cfg_attribute(tokens, index):
        errors.append("LegacyFutureSpawner must not be cfg-gated")
    signatures = _method_signatures(tokens, opening, closing)
    errors.extend(
        _exact_method_errors(
            "LegacyFutureSpawner", signatures, EXPECTED_LEGACY_SPAWNER_SIGNATURES
        )
    )
    return errors


def dispatcher_contract_errors(tokens: Sequence[RustToken]) -> list[str]:
    item = _find_named_item(tokens, ("pub", "unsafe", "trait", "Dispatcher"))
    if item is None:
        return ["Dispatcher must be a public unsafe trait"]
    errors = []
    if _has_cfg_attribute(tokens, item[0]):
        errors.append("Dispatcher must not be cfg-gated")
    signatures = _method_signatures(tokens, item[1], item[2])
    errors.extend(
        _exact_method_errors("Dispatcher", signatures, EXPECTED_DISPATCHER_SIGNATURES)
    )
    return errors


def opaque_driver_contract_errors(tokens: Sequence[RustToken]) -> list[str]:
    errors: list[str] = []
    for name in ("SendDriver", "LocalDriver"):
        item = _find_named_item(tokens, ("pub", "struct", name))
        if item is None:
            errors.append(f"missing public opaque {name}")
            continue
        index, opening, closing = item
        if _has_cfg_attribute(tokens, index):
            errors.append(f"{name} must not be cfg-gated")
        body = tokens[opening + 1 : closing]
        if any(token.text == "pub" for token in body):
            errors.append(f"{name} fields must remain private")

        inherent = [
            (header, impl_opening, impl_closing)
            for header, impl_opening, impl_closing in _top_level_impls(tokens)
            if "for" not in [token.text for token in header]
            and _impl_targets(header, name)
        ]
        if not inherent:
            errors.append(f"missing {name} implementation")
        crate_private_constructors = 0
        for _header, impl_opening, impl_closing in inherent:
            impl_body = tokens[impl_opening + 1 : impl_closing]
            public_methods = _unrestricted_public_functions(
                tokens, impl_opening + 1, impl_closing
            )
            for method, _signature, _method_index in public_methods:
                errors.append(f"{name} must not expose public method {method}")
            crate_private_constructors += sum(
                1
                for offset in range(len(impl_body) - 6)
                if tuple(
                    token.text for token in impl_body[offset : offset + 7]
                )
                == ("pub", "(", "crate", ")", "fn", "new", "(")
            )
        if crate_private_constructors != 1:
            errors.append(f"{name} must retain exactly one crate-private constructor")

        for header, _impl_opening, _impl_closing in _top_level_impls(tokens):
            texts = [token.text for token in header]
            if "for" not in texts or not _impl_targets(header, name):
                continue
            trait_name = next(
                (
                    token.text
                    for token in reversed(header[: texts.index("for")])
                    if token.kind == "ident" and token.text != "impl"
                ),
                None,
            )
            if trait_name != "Future":
                errors.append(
                    f"{name} must not gain constructor-capable trait impl {trait_name}"
                )
    return errors


def runtime_driver_surface_errors(
    tokens: Sequence[RustToken],
    *,
    managed_driver_types: frozenset[str] = MANAGED_DRIVER_SURFACE_IDENTIFIERS,
    allowed_driver_builders: frozenset[tuple[str, str, str]] = frozenset(),
) -> list[str]:
    errors: list[str] = []
    exposures = _public_surface_exposures(tokens)
    for exposure in exposures:
        signature = exposure.signature
        exposed = sorted(exposure.dependencies & managed_driver_types)
        macro = _type_position_macro(signature)
        if exposure.kind == "function":
            texts = [token.text for token in signature]
            if "->" not in texts:
                continue
            returned = list(signature[texts.index("->") + 1 :])
            returned_texts = [token.text for token in returned]
            if "where" in returned_texts:
                returned = returned[: returned_texts.index("where")]
            exposed = sorted(identifiers(returned) & managed_driver_types)
            macro = _type_position_macro(returned)
            if macro is not None:
                errors.append(
                    f"public function {exposure.name} uses type macro {macro}! in its return"
                )
                continue
            if not exposed:
                continue
            if (
                exposure.owner,
                exposure.name,
                exposure.canonical,
            ) not in allowed_driver_builders:
                errors.append(
                    f"public function {exposure.name} exposes a managed driver outside "
                    f"TaskTicket/SubscriptionTicket: {exposed}"
                )
            continue
        if macro is not None and exposure.kind in {"type", "value", "trait", "associated type"}:
            errors.append(
                f"public {exposure.kind} {exposure.name} uses type macro {macro}!"
            )
            continue
        if not exposed:
            continue
        if exposure.kind == "type":
            retention_prefix = MANAGED_DRIVER_RETENTION_PREFIXES.get(exposure.name)
            if retention_prefix is not None and exposure.canonical.startswith(retention_prefix):
                continue
            errors.append(
                f"public type {exposure.name} wraps an opaque managed driver: {exposed}"
            )
        elif exposure.kind == "import":
            errors.append(
                f"public import {exposure.name} renames an opaque managed driver: {exposed}"
            )
        elif exposure.kind == "value":
            errors.append(
                f"public value {exposure.name} exposes opaque managed drivers: {exposed}"
            )
        elif exposure.kind == "trait" and exposure.name != "FutureSpawner":
            errors.append(
                f"public trait {exposure.name} exposes opaque managed drivers: {exposed}"
            )
        elif exposure.kind == "associated type":
            errors.append(
                "trait impl exposes an opaque managed driver through an associated "
                f"type: {exposed}"
            )

    protected = {"Task", "Subscription", "SendDriver", "LocalDriver"}
    for exposure in exposures:
        if exposure.kind != "function" or exposure.name != "detach":
            continue
        if exposure.owner in protected:
            errors.append(f"{exposure.owner} must not expose detach")
    return errors


def execution_port_surface_errors(
    tokens: Sequence[RustToken],
    *,
    execution_port_types: frozenset[str] = EXECUTION_PORT_SURFACE_IDENTIFIERS,
    allow_composition_constructor: bool = False,
    allowed_dispatcher_inputs: frozenset[tuple[str, str, str]] = frozenset(),
) -> list[str]:
    """Reject public retrieval or late binding of Application execution capabilities."""

    errors: list[str] = []
    exposures = _public_surface_exposures(tokens)
    for exposure in exposures:
        macro = _type_position_macro(exposure.signature)
        if macro is not None and exposure.kind != "import":
            errors.append(
                f"public {exposure.kind} {exposure.name} uses type macro {macro}!"
            )
            continue
        exposed_names = set(exposure.dependencies & execution_port_types)
        if (
            exposure.kind == "type"
            and exposure.name in execution_port_types
            and exposure.name not in EXECUTION_PORT_SURFACE_IDENTIFIERS
        ):
            exposed_names.add(exposure.name)
        exposed = sorted(exposed_names)
        if not exposed:
            continue
        if exposure.kind == "type":
            if (
                allow_composition_constructor
                and exposure.canonical in CANONICAL_EXECUTION_PORT_ALIASES
            ):
                continue
            wrapper_prefix = CANONICAL_EXECUTION_CAPABILITY_WRAPPER_PREFIXES.get(
                exposure.name
            )
            if wrapper_prefix is not None and exposure.canonical.startswith(wrapper_prefix):
                continue
            errors.append(
                f"public type {exposure.name} wraps a construction-bound execution capability: "
                f"{exposed}"
            )
            continue
        if exposure.kind == "import":
            errors.append(
                f"public import {exposure.name} renames a construction-bound execution "
                f"capability: {exposed}"
            )
            continue
        if exposure.kind == "value":
            errors.append(
                f"public value {exposure.name} exposes construction-bound execution "
                f"capability types: {exposed}"
            )
            continue
        if exposure.kind == "function":
            texts = [token.text for token in exposure.signature]
            returned_tokens = (
                exposure.signature[texts.index("->") + 1 :] if "->" in texts else ()
            )
            returned_texts = [token.text for token in returned_tokens]
            if "where" in returned_texts:
                returned_tokens = returned_tokens[: returned_texts.index("where")]
            returned_ports = identifiers(returned_tokens) & execution_port_types
            allowed_exposure = {"DispatcherHandle"}
            if (
                (
                    exposure.owner,
                    exposure.name,
                    exposure.canonical,
                )
                in allowed_dispatcher_inputs
                and set(exposed) == allowed_exposure
                and not returned_ports
            ):
                continue
            if (
                allow_composition_constructor
                and exposure.owner is None
                and exposure.canonical == APPLICATION_COMPOSITION_CONSTRUCTOR
            ):
                continue
            errors.append(
                f"public function {exposure.name} exposes construction-bound execution "
                f"capability types outside the composition/driver allowlist: {exposed}"
            )
            continue
        if exposure.kind == "trait" and exposure.name not in {"Dispatcher", "FutureSpawner"}:
            errors.append(
                f"public trait {exposure.name} exposes construction-bound execution "
                f"capability types: {exposed}"
            )
            continue
        if exposure.kind == "associated type":
            errors.append(
                f"trait impl {exposure.name} exposes a construction-bound execution "
                f"capability through an associated type: {exposed}"
            )
            continue
    return errors


def subscription_raw_surface_errors(
    tokens: Sequence[RustToken],
    *,
    raw_subscription_types: frozenset[str] = RAW_SUBSCRIPTION_IDENTIFIERS,
) -> list[str]:
    """Keep raw subscription accounting capabilities inside the runtime owner."""

    errors: list[str] = []
    for exposure in _public_surface_exposures(tokens):
        exposed_names = set(exposure.dependencies & raw_subscription_types)
        if exposure.kind in {"import", "type"} and exposure.name in raw_subscription_types:
            exposed_names.add(exposure.name)
        exposed = sorted(exposed_names)
        if exposed:
            retention_prefix = RAW_SUBSCRIPTION_RETENTION_PREFIXES.get(exposure.name)
            if (
                exposure.kind == "type"
                and retention_prefix is not None
                and exposure.canonical.startswith(retention_prefix)
            ):
                continue
            errors.append(
                f"public {exposure.kind} {exposure.name} exposes raw subscription "
                f"capabilities: {exposed}"
            )
        if exposure.kind == "function" and exposure.name in RAW_SUBSCRIPTION_METHODS:
            errors.append(
                f"public function {exposure.name} reintroduces the raw subscription "
                "registration/invocation surface"
            )
    for dependencies in _public_use_dependencies(tokens):
        exposed = sorted(dependencies & raw_subscription_types)
        if exposed:
            errors.append(
                "public import exposes raw subscription capabilities: "
                f"{exposed}"
            )
    return errors


def rejection_ownership_errors(tokens: Sequence[RustToken]) -> list[str]:
    errors: list[str] = []
    item = _find_named_item(
        tokens, ("pub", "struct", "FutureSpawnRejected", "<", "F", ">")
    )
    if item is None:
        return ["missing public FutureSpawnRejected<F> struct"]
    index, opening, closing = item
    if _has_cfg_attribute(tokens, index):
        errors.append("FutureSpawnRejected<F> must not be cfg-gated")
    body = tokens[opening + 1 : closing]
    if not _contains_sequence(body, ("driver", ":", "F")):
        errors.append("FutureSpawnRejected<F> must own driver: F")

    struct_index = opening
    while struct_index >= 0 and tokens[struct_index].text != "struct":
        struct_index -= 1
    attribute_start = max(0, struct_index - 12)
    if not _contains_sequence(tokens[attribute_start:struct_index], ("#", "[", "must_use")):
        errors.append("FutureSpawnRejected<F> must be #[must_use]")

    impl_block = _find_named_block(
        tokens, ("impl", "<", "F", ">", "FutureSpawnRejected", "<", "F", ">")
    )
    if impl_block is None:
        errors.append("missing FutureSpawnRejected<F> impl")
    else:
        signatures = _method_signatures(tokens, *impl_block)
        if "pubfninto_driver(self)->F" not in signatures:
            errors.append("FutureSpawnRejected<F> must expose into_driver(self) -> F")
    return errors
