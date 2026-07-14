"""Token-based Rust lifecycle and executor contract checks."""

from __future__ import annotations

from collections.abc import Sequence

from vnext_mechanism_baseline.rust_tests import RustToken, lex_rust


OPEN_TO_CLOSE = {"(": ")", "[": "]", "{": "}"}
CLOSE = frozenset(OPEN_TO_CLOSE.values())
LEGACY_RUNTIME_IDENTIFIERS = frozenset(
    {
        "BackgroundTask",
        "CancellationToken",
        "FutureSpawnerHandle",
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


def _contains_sequence(tokens: Sequence[RustToken], expected: Sequence[str]) -> bool:
    width = len(expected)
    return any(
        tuple(token.text for token in tokens[index : index + width]) == tuple(expected)
        for index in range(len(tokens) - width + 1)
    )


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


def legacy_future_call_counts(tokens: Sequence[RustToken]) -> tuple[int, int]:
    counts = method_call_counts(tokens, LEGACY_FUTURE_METHODS)
    return counts["spawn_future_to_inbox"], counts["spawn_local_future_to_inbox"]


def direct_dispatcher_call_counts(tokens: Sequence[RustToken]) -> tuple[int, int, int, int]:
    counts = {method: 0 for method in DISPATCHER_METHODS}
    methods = frozenset(DISPATCHER_METHODS)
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


def _impl_targets(header: Sequence[RustToken], name: str) -> bool:
    texts = [token.text for token in header]
    if "for" in texts:
        target = texts[texts.index("for") + 1 :]
        return name in target
    return name in texts[1:]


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
        while cursor < end and tokens[cursor].text in {
            "async",
            "const",
            "default",
            "unsafe",
        }:
            cursor += 1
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


def runtime_driver_surface_errors(tokens: Sequence[RustToken]) -> list[str]:
    errors: list[str] = []
    impls = _top_level_impls(tokens)
    allowed_owners = {"TaskTicket", "SubscriptionTicket"}
    allowed_methods = {"into_send_driver", "into_local_driver"}

    for method, signature, index in _unrestricted_public_functions(tokens):
        texts = [token.text for token in signature]
        if "->" not in texts or not ({"SendDriver", "LocalDriver"} & set(texts)):
            continue
        owner = next(
            (
                candidate
                for candidate in allowed_owners
                if any(
                    opening < index < closing and _impl_targets(header, candidate)
                    for header, opening, closing in impls
                )
            ),
            None,
        )
        if owner is None or method not in allowed_methods:
            errors.append(
                f"public function {method} exposes a managed driver outside TaskTicket/SubscriptionTicket"
            )

    protected = {"Task", "Subscription", "SendDriver", "LocalDriver"}
    for method, _signature, index in _unrestricted_public_functions(tokens):
        if method != "detach":
            continue
        owner = next(
            (
                candidate
                for candidate in protected
                if any(
                    opening < index < closing and _impl_targets(header, candidate)
                    for header, opening, closing in impls
                )
            ),
            None,
        )
        if owner is not None:
            errors.append(f"{owner} must not expose detach")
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
