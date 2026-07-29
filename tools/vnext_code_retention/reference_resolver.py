"""Definition-bound Rust reference resolution for retention analysis."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from types import MappingProxyType
from typing import Literal, Mapping, Sequence

from vnext_code_retention.contracts import (
    PolicyError,
    RetainedOwnerKey,
)
from vnext_code_retention.rust_syntax import (
    IndexedRustSource,
    RustItem,
    RustUnit,
    Token,
    _IDENTIFIER_RE,
)
from vnext_code_retention.source_index import (
    ProductionRustIndex,
    SourceIndexError,
)


_CORE_PRELUDE_GLOB_TYPES = frozenset(
    {"Option", "Result", "Send", "Sized", "Sync", "Unpin"}
)
_STD_PRELUDE_GLOB_TYPES = _CORE_PRELUDE_GLOB_TYPES | {"Box", "String", "Vec"}
_TRUSTED_TYPE_EXPORTS = {
    **{
        ("core", "prelude", version): _CORE_PRELUDE_GLOB_TYPES
        for version in ("rust_2015", "rust_2018", "rust_2021", "rust_2024", "v1")
    },
    **{
        ("std", "prelude", version): _STD_PRELUDE_GLOB_TYPES
        for version in ("rust_2015", "rust_2018", "rust_2021", "rust_2024", "v1")
    },
    ("alloc", "prelude", "v1"): frozenset({"Box", "String", "Vec"}),
    ("alloc", "borrow"): frozenset({"Cow"}),
    ("std", "borrow"): frozenset({"Cow"}),
    ("alloc", "boxed"): frozenset({"Box"}),
    ("std", "boxed"): frozenset({"Box"}),
    ("alloc", "collections"): frozenset(
        {"BTreeMap", "BTreeSet", "BinaryHeap", "LinkedList", "VecDeque"}
    ),
    ("std", "collections"): frozenset(
        {
            "BTreeMap",
            "BTreeSet",
            "BinaryHeap",
            "HashMap",
            "HashSet",
            "LinkedList",
            "VecDeque",
        }
    ),
    ("alloc", "collections", "binary_heap"): frozenset({"BinaryHeap"}),
    ("alloc", "collections", "btree_map"): frozenset({"BTreeMap"}),
    ("alloc", "collections", "btree_set"): frozenset({"BTreeSet"}),
    ("alloc", "collections", "linked_list"): frozenset({"LinkedList"}),
    ("alloc", "collections", "vec_deque"): frozenset({"VecDeque"}),
    ("std", "collections", "binary_heap"): frozenset({"BinaryHeap"}),
    ("std", "collections", "btree_map"): frozenset({"BTreeMap"}),
    ("std", "collections", "btree_set"): frozenset({"BTreeSet"}),
    ("std", "collections", "hash_map"): frozenset({"HashMap"}),
    ("std", "collections", "hash_set"): frozenset({"HashSet"}),
    ("std", "collections", "linked_list"): frozenset({"LinkedList"}),
    ("std", "collections", "vec_deque"): frozenset({"VecDeque"}),
    ("core", "marker"): frozenset({"PhantomData", "Send", "Sized", "Sync", "Unpin"}),
    ("std", "marker"): frozenset({"PhantomData", "Send", "Sized", "Sync", "Unpin"}),
    ("core", "cell"): frozenset({"RefCell"}),
    ("std", "cell"): frozenset({"RefCell"}),
    ("core", "ops"): frozenset({"Range", "RangeInclusive"}),
    ("std", "ops"): frozenset({"Range", "RangeInclusive"}),
    ("core", "option"): frozenset({"Option"}),
    ("std", "option"): frozenset({"Option"}),
    ("core", "result"): frozenset({"Result"}),
    ("std", "result"): frozenset({"Result"}),
    ("alloc", "rc"): frozenset({"Rc"}),
    ("std", "rc"): frozenset({"Rc"}),
    ("alloc", "string"): frozenset({"String"}),
    ("std", "string"): frozenset({"String"}),
    ("alloc", "sync"): frozenset({"Arc"}),
    ("std", "sync"): frozenset({"Arc", "Mutex"}),
    ("std", "sync", "atomic"): frozenset({"AtomicUsize"}),
    ("alloc", "vec"): frozenset({"Vec"}),
    ("std", "vec"): frozenset({"Vec"}),
    ("arrayvec",): frozenset({"ArrayVec"}),
    ("hashbrown",): frozenset({"HashMap", "HashSet"}),
    ("smallvec",): frozenset({"SmallVec"}),
}
_TRUSTED_TYPE_EXPORT_ROOTS = frozenset(path[0] for path in _TRUSTED_TYPE_EXPORTS)


def _crate_type_path(path: str, item: str) -> tuple[str, ...]:
    parts = PurePosixPath(path).parts
    try:
        src_index = max(index for index, part in enumerate(parts) if part == "src")
    except ValueError as error:
        raise PolicyError(f"Rust source path has no src component: {path!r}") from error
    source_parts = list(parts[src_index + 1 :])
    if not source_parts or not source_parts[-1].endswith(".rs"):
        raise PolicyError(f"Rust source path must end in .rs: {path!r}")
    filename = source_parts.pop()
    if filename not in {"lib.rs", "main.rs", "mod.rs"}:
        source_parts.append(filename.removesuffix(".rs"))
    return ("crate", *source_parts, item)


def _crate_source_root(path: str) -> str:
    parts = PurePosixPath(path).parts
    try:
        src_index = max(index for index, part in enumerate(parts) if part == "src")
    except ValueError as error:
        raise PolicyError(f"Rust source path has no src component: {path!r}") from error
    return PurePosixPath(*parts[: src_index + 1]).as_posix()


def _crate_package_root(path: str) -> str:
    parts = PurePosixPath(path).parts
    marker_indexes = [
        index
        for index, part in enumerate(parts)
        if part in {"benches", "examples", "src", "tests"}
    ]
    if marker_indexes:
        root_parts = parts[: max(marker_indexes)]
    else:
        root_parts = parts[:-1]
    return PurePosixPath(*root_parts).as_posix() if root_parts else "."


def _source_module_path(path: str) -> tuple[str, ...] | None:
    if "src" not in PurePosixPath(path).parts:
        return None
    return _crate_type_path(path, "__item__")[:-1]


def _scope_module_path(
    unit: RustUnit,
    scope: tuple[int, ...],
) -> tuple[str, ...] | None:
    source_module = _source_module_path(unit.path)
    if source_module is None:
        return None
    return (
        *source_module,
        *(
            unit.inline_module_names[opening]
            for opening in scope
            if opening in unit.inline_module_names
        ),
    )


def _external_crate_type_path(path: str, item: str) -> tuple[str, ...] | None:
    parts = PurePosixPath(path).parts
    try:
        src_index = max(index for index, part in enumerate(parts) if part == "src")
    except ValueError as error:
        raise PolicyError(f"Rust source path has no src component: {path!r}") from error
    if src_index == 0:
        return None
    local_path = _crate_type_path(path, item)
    crate_name = parts[src_index - 1].replace("-", "_")
    return (crate_name, *local_path[1:])


def _canonical_local_type_path(
    source_path: str,
    type_path: tuple[str, ...],
) -> tuple[str, ...] | None:
    if not type_path:
        return None
    if type_path[0] == "crate":
        return type_path

    module_path = list(_crate_type_path(source_path, "__item__")[:-1])
    cursor = 0
    if type_path[0] == "self":
        cursor = 1
    else:
        while cursor < len(type_path) and type_path[cursor] == "super":
            if len(module_path) == 1:
                return None
            module_path.pop()
            cursor += 1
        if cursor == 0:
            return None
    return (*module_path, *type_path[cursor:])


def _qualified_type_path(tokens: Sequence[Token], index: int) -> tuple[str, ...]:
    parts = [tokens[index].text.removeprefix("r#")]
    cursor = index
    while (
        cursor >= 2
        and tokens[cursor - 1].text == "::"
        and _IDENTIFIER_RE.fullmatch(tokens[cursor - 2].text) is not None
    ):
        parts.append(tokens[cursor - 2].text.removeprefix("r#"))
        cursor -= 2
    parts.reverse()
    return tuple(parts)


def _source_record(
    source_index: ProductionRustIndex[IndexedRustSource],
    relative: str,
) -> IndexedRustSource:
    try:
        return source_index.file(relative)
    except SourceIndexError as error:
        raise PolicyError(str(error)) from error


@dataclass(frozen=True)
class TypeDefinition:
    key: RetainedOwnerKey
    unit: RustUnit
    item: RustItem


@dataclass(frozen=True, order=True, slots=True)
class RustPathIdentity:
    package_root: str
    path: tuple[str, ...]


@dataclass(frozen=True)
class ModuleImportSurface:
    path: str
    declared_type_names: frozenset[str]
    declared_function_names: frozenset[str]
    declared_module_names: frozenset[str]
    bindings: Mapping[str, tuple[tuple[str, ...], ...]]
    globs: tuple[tuple[str, ...], ...]


@dataclass(frozen=True, slots=True)
class LexicalScopeLayer:
    scope: tuple[int, ...]
    bindings: Mapping[str, tuple[tuple[str, ...], ...]]
    globs: tuple[tuple[str, ...], ...]
    declared_type_names: frozenset[str]
    declared_function_names: frozenset[str]


ReferenceNamespace = Literal["type", "function"]


@dataclass(frozen=True, slots=True)
class LexicalResolution:
    paths: frozenset[tuple[str, ...]]
    unresolved: bool


def _visible_scope_chain(
    inline_module_names: Mapping[int, str],
    scope: tuple[int, ...],
) -> tuple[tuple[int, ...], ...]:
    module_positions = [
        position
        for position, opening in enumerate(scope)
        if opening in inline_module_names
    ]
    first_visible_depth = module_positions[-1] + 1 if module_positions else 0
    return tuple(
        scope[:depth]
        for depth in range(len(scope), first_visible_depth - 1, -1)
    )


def _visible_scope_layers(
    unit: RustUnit,
    scope: tuple[int, ...],
) -> tuple[LexicalScopeLayer, ...]:
    return tuple(
        LexicalScopeLayer(
            visible_scope,
            unit.use_bindings_by_scope.get(visible_scope, {}),
            unit.use_globs_by_scope.get(visible_scope, ()),
            unit.declared_type_names_by_scope.get(visible_scope, frozenset()),
            unit.declared_function_names_by_scope.get(visible_scope, frozenset()),
        )
        for visible_scope in _visible_scope_chain(unit.inline_module_names, scope)
    )


def _effective_bindings(
    layers: Sequence[LexicalScopeLayer],
    layer_index: int,
) -> dict[str, tuple[tuple[str, ...], ...]]:
    bindings: dict[str, tuple[tuple[str, ...], ...]] = {}
    for layer in reversed(layers[layer_index:]):
        bindings.update(layer.bindings)
    return bindings


def _resolve_use_path(
    type_path: tuple[str, ...],
    bindings: Mapping[str, tuple[tuple[str, ...], ...]],
    *,
    resolving: frozenset[str] = frozenset(),
) -> frozenset[tuple[str, ...]]:
    if not type_path:
        return frozenset()
    alias = type_path[0]
    targets = bindings.get(alias)
    if targets is None:
        return frozenset((type_path,))
    if alias in resolving:
        return frozenset()

    resolved: set[tuple[str, ...]] = set()
    next_resolving = resolving | {alias}
    for target in targets:
        combined = (*target, *type_path[1:])
        resolved.update(
            _resolve_use_path(combined, bindings, resolving=next_resolving)
        )
    return frozenset(resolved)


class ReferenceResolver:
    def __init__(
        self,
        source_index: ProductionRustIndex[IndexedRustSource],
        units: Mapping[str, RustUnit],
        declared_rust_paths: Mapping[
            RetainedOwnerKey,
            Sequence[tuple[str, ...]],
        ],
    ) -> None:
        self.root = source_index.root
        self.source_index = source_index
        self.units = MappingProxyType(dict(units))
        self._module_surface_cache: dict[
            tuple[str, tuple[str, ...]], tuple[ModuleImportSurface, ...]
        ] = {}
        self._scope_layer_cache: dict[
            tuple[str, tuple[int, ...]], tuple[LexicalScopeLayer, ...]
        ] = {}
        nominal_type_paths: set[RustPathIdentity] = set()
        package_roots_by_crate_name: dict[str, set[str]] = {}
        for record in source_index.records:
            if _source_module_path(record.path) is None:
                continue
            package_root = _crate_package_root(record.path)
            if package_root != ".":
                crate_name = PurePosixPath(package_root).name.replace("-", "_")
                package_roots_by_crate_name.setdefault(crate_name, set()).add(
                    package_root
                )
            for definitions in record.unit.items.values():
                for definition in definitions:
                    if definition.kind not in {"enum", "struct"}:
                        continue
                    definition_module = _scope_module_path(
                        record.unit,
                        definition.scope,
                    )
                    if definition_module is not None:
                        nominal_type_paths.add(
                            RustPathIdentity(
                                package_root,
                                (*definition_module, definition.name),
                            )
                        )
        self._nominal_type_paths = frozenset(nominal_type_paths)
        self._package_roots_by_crate_name = MappingProxyType(
            {
                name: frozenset(roots)
                for name, roots in package_roots_by_crate_name.items()
            }
        )
        by_name: dict[str, list[TypeDefinition]] = {}
        for path, unit in units.items():
            for name, items in unit.items.items():
                for item in items:
                    by_name.setdefault(name, []).append(
                        TypeDefinition(RetainedOwnerKey(path, name), unit, item)
                    )
        self.by_name = MappingProxyType(
            {
                name: tuple(
                    sorted(entries, key=lambda entry: (entry.key.path, entry.item.line))
                )
                for name, entries in by_name.items()
            }
        )
        rust_paths: dict[RetainedOwnerKey, frozenset[tuple[str, ...]]] = {}
        for definitions in self.by_name.values():
            for definition in definitions:
                module_path = _scope_module_path(
                    definition.unit,
                    definition.item.scope,
                )
                local_path = (
                    (*module_path, definition.key.item)
                    if module_path is not None
                    else _crate_type_path(definition.key.path, definition.key.item)
                )
                paths = {local_path}
                external_root = _external_crate_type_path(
                    definition.key.path,
                    "__item__",
                )
                if external_root is not None:
                    paths.add((external_root[0], *local_path[1:]))
                paths.update(declared_rust_paths.get(definition.key, ()))
                rust_paths[definition.key] = frozenset(paths)
        self.rust_paths = MappingProxyType(rust_paths)

    def _module_source_paths(
        self,
        source_path: str,
        module_path: tuple[str, ...],
    ) -> tuple[Path, ...]:
        if not module_path or module_path[0] != "crate":
            return ()
        source_root = self.root / _crate_source_root(source_path)
        tail = module_path[1:]
        candidates = (
            (source_root / "lib.rs", source_root / "main.rs")
            if not tail
            else (
                source_root.joinpath(*tail).with_suffix(".rs"),
                source_root.joinpath(*tail, "mod.rs"),
            )
        )
        return tuple(
            candidate
            for candidate in candidates
            if self.source_index.contains(candidate.relative_to(self.root).as_posix())
        )

    def _module_surfaces(
        self,
        source_path: str,
        module_path: tuple[str, ...],
    ) -> tuple[ModuleImportSurface, ...]:
        key = (_crate_source_root(source_path), module_path)
        cached = self._module_surface_cache.get(key)
        if cached is not None:
            return cached

        candidates: list[Path] = list(
            self._module_source_paths(source_path, module_path)
        )
        for depth in range(len(module_path) - 1, 0, -1):
            candidates.extend(
                self._module_source_paths(source_path, module_path[:depth])
            )

        surfaces: list[ModuleImportSurface] = []
        for candidate in dict.fromkeys(candidates):
            relative = candidate.relative_to(self.root).as_posix()
            unit = _source_record(self.source_index, relative).unit
            source_module = _source_module_path(relative)
            if source_module is None or module_path[: len(source_module)] != source_module:
                continue
            relative_module_path = module_path[len(source_module) :]
            if relative_module_path:
                scope = unit.inline_module_scopes_by_path.get(relative_module_path)
                if scope is None:
                    continue
            else:
                scope = ()
            surfaces.append(
                ModuleImportSurface(
                    relative,
                    unit.declared_type_names_by_scope.get(scope, frozenset()),
                    unit.declared_function_names_by_scope.get(scope, frozenset()),
                    unit.declared_module_names_by_scope.get(scope, frozenset()),
                    unit.use_bindings_by_scope.get(scope, {}),
                    unit.use_globs_by_scope.get(scope, ()),
                )
            )
        result = tuple(surfaces)
        self._module_surface_cache[key] = result
        return result

    def _declared_relative_module_path(
        self,
        source_path: str,
        parent_module: tuple[str, ...],
        relative_path: tuple[str, ...],
    ) -> tuple[str, ...] | None:
        module_path = parent_module
        for segment in relative_path:
            surfaces = self._module_surfaces(source_path, module_path)
            if len(surfaces) != 1 or segment not in surfaces[0].declared_module_names:
                return None
            module_path = (*module_path, segment)
            if len(self._module_surfaces(source_path, module_path)) != 1:
                return None
        return module_path

    def _local_module_paths(
        self,
        source_path: str,
        import_path: tuple[str, ...],
    ) -> tuple[tuple[str, ...], ...]:
        if not import_path:
            return ()
        if _source_module_path(source_path) is None:
            return ()
        canonical = _canonical_local_type_path(source_path, import_path)
        if canonical is not None:
            return (
                (canonical,)
                if len(self._module_surfaces(source_path, canonical)) == 1
                else ()
            )

        external_path = _external_crate_type_path(source_path, "__item__")
        if external_path is not None and import_path[0] == external_path[0]:
            candidate = self._declared_relative_module_path(
                source_path,
                ("crate",),
                import_path[1:],
            )
            return (candidate,) if candidate is not None else ()

        current_module = _crate_type_path(source_path, "__item__")[:-1]
        candidates = {
            candidate
            for parent_module in (current_module, ("crate",))
            if (
                candidate := self._declared_relative_module_path(
                    source_path,
                    parent_module,
                    import_path,
                )
            )
            is not None
        }
        return tuple(sorted(candidates))

    def _normalize_imported_item_path(
        self,
        source_path: str,
        item_path: tuple[str, ...],
    ) -> tuple[tuple[str, ...], bool]:
        if not item_path:
            return (), True
        canonical = _canonical_local_type_path(source_path, item_path)
        if canonical is not None:
            return canonical, False

        external_path = _external_crate_type_path(source_path, "__item__")
        if external_path is not None and item_path[0] == external_path[0]:
            return ("crate", *item_path[1:]), False

        local_modules = self._local_module_paths(source_path, item_path[:-1])
        if len(local_modules) == 1:
            return (*local_modules[0], item_path[-1]), False
        if len(local_modules) > 1:
            return item_path, True
        return item_path, False

    def _resolve_module_name(
        self,
        source_path: str,
        module_path: tuple[str, ...],
        name: str,
        visiting: frozenset[
            tuple[str, tuple[str, ...], str, ReferenceNamespace]
        ],
        namespace: ReferenceNamespace,
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        visit_key = (_crate_source_root(source_path), module_path, name, namespace)
        if visit_key in visiting:
            return frozenset(), True
        surfaces = self._module_surfaces(source_path, module_path)
        if len(surfaces) != 1:
            return frozenset(), True

        surface = surfaces[0]
        resolved: set[tuple[str, ...]] = set()
        unresolved = False
        declared_names = (
            surface.declared_function_names
            if namespace == "function"
            else surface.declared_type_names
        )
        if name in declared_names:
            resolved.add((*module_path, name))
        if name in surface.bindings:
            imported = _resolve_use_path((name,), surface.bindings)
            if not imported:
                unresolved = True
            for item_path in imported:
                normalized, ambiguous = self._normalize_imported_item_path(
                    surface.path,
                    item_path,
                )
                resolved.add(normalized)
                unresolved |= ambiguous
        if resolved or unresolved:
            return frozenset(resolved), unresolved

        next_visiting = visiting | {visit_key}
        for glob in surface.globs:
            expanded_globs = _resolve_use_path(glob, surface.bindings)
            if len(expanded_globs) != 1:
                unresolved = True
            for expanded_glob in expanded_globs:
                nested, nested_unresolved = self._resolve_glob_name(
                    surface.path,
                    expanded_glob,
                    name,
                    next_visiting,
                    namespace,
                )
                resolved.update(nested)
                unresolved |= nested_unresolved
        return frozenset(resolved), unresolved

    def _resolve_glob_name(
        self,
        source_path: str,
        glob_path: tuple[str, ...],
        name: str,
        visiting: frozenset[
            tuple[str, tuple[str, ...], str, ReferenceNamespace]
        ],
        namespace: ReferenceNamespace,
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        if (
            namespace == "type"
            and glob_path
            and glob_path[0] in _TRUSTED_TYPE_EXPORT_ROOTS
        ):
            current_module = _source_module_path(source_path)
            if current_module is not None:
                current_surfaces = self._module_surfaces(source_path, current_module)
                if len(current_surfaces) != 1:
                    return frozenset(), True
                if glob_path[0] in current_surfaces[0].declared_type_names:
                    return frozenset(), True

        local_modules = self._local_module_paths(source_path, glob_path)
        if len(local_modules) == 1:
            return self._resolve_module_name(
                source_path,
                local_modules[0],
                name,
                visiting,
                namespace,
            )
        if len(local_modules) > 1:
            return frozenset(), True

        trusted_exports = (
            _TRUSTED_TYPE_EXPORTS.get(glob_path)
            if namespace == "type"
            else None
        )
        if trusted_exports is not None:
            if name in trusted_exports:
                return frozenset(((*glob_path, name),)), False
            return frozenset(), False
        return frozenset(), True

    def resolve_glob_name(
        self,
        unit: RustUnit,
        name: str,
        use_bindings: dict[str, tuple[tuple[str, ...], ...]],
        use_globs: tuple[tuple[str, ...], ...],
        trusted_root_shadows: frozenset[str] = frozenset(),
        namespace: ReferenceNamespace = "type",
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        resolved: set[tuple[str, ...]] = set()
        unresolved = False
        for glob in use_globs:
            if glob and glob[0] in trusted_root_shadows:
                unresolved = True
                continue
            expanded_globs = _resolve_use_path(glob, use_bindings)
            if len(expanded_globs) != 1:
                unresolved = True
            for expanded_glob in expanded_globs:
                paths, path_unresolved = self._resolve_glob_name(
                    unit.path,
                    expanded_glob,
                    name,
                    frozenset(),
                    namespace,
                )
                resolved.update(paths)
                unresolved |= path_unresolved
        return frozenset(resolved), unresolved

    def scope_layers(
        self,
        unit: RustUnit,
        scope: tuple[int, ...],
    ) -> tuple[LexicalScopeLayer, ...]:
        key = (unit.path, scope)
        cached = self._scope_layer_cache.get(key)
        if cached is None:
            cached = _visible_scope_layers(unit, scope)
            self._scope_layer_cache[key] = cached
        return cached

    @staticmethod
    def _trusted_root_shadows(
        layers: Sequence[LexicalScopeLayer],
        layer_index: int,
    ) -> frozenset[str]:
        shadows: set[str] = set()
        for name in _TRUSTED_TYPE_EXPORT_ROOTS:
            for layer in layers[layer_index:]:
                if name in layer.bindings:
                    break
                if name in layer.declared_type_names:
                    shadows.add(name)
                    break
        return frozenset(shadows)

    def resolve_lexical_paths(
        self,
        unit: RustUnit,
        type_path: tuple[str, ...],
        scope: tuple[int, ...] = (),
        namespace: ReferenceNamespace = "type",
    ) -> LexicalResolution:
        if not type_path:
            return LexicalResolution(frozenset(), True)
        if type_path[0] in {"crate", "self", "super"}:
            return LexicalResolution(frozenset((type_path,)), False)

        name = type_path[0]
        layers = self.scope_layers(unit, scope)
        for layer_index, layer in enumerate(layers):
            declared_names = (
                layer.declared_function_names
                if namespace == "function" and len(type_path) == 1
                else layer.declared_type_names
            )
            has_declaration = name in declared_names
            has_binding = name in layer.bindings
            if has_declaration or has_binding:
                paths: set[tuple[str, ...]] = set()
                if has_declaration:
                    module_path = _scope_module_path(unit, layer.scope)
                    if module_path is not None:
                        paths.add((*module_path, *type_path))
                if has_binding:
                    paths.update(
                        _resolve_use_path(
                            type_path,
                            _effective_bindings(layers, layer_index),
                        )
                    )
                return LexicalResolution(
                    frozenset(paths),
                    has_declaration == has_binding or len(paths) != 1,
                )

            if not layer.globs:
                continue
            effective_bindings = _effective_bindings(layers, layer_index)
            glob_paths, unresolved = self.resolve_glob_name(
                unit,
                name,
                effective_bindings,
                layer.globs,
                (
                    self._trusted_root_shadows(layers, layer_index)
                    if namespace == "type"
                    else frozenset()
                ),
                namespace=namespace if len(type_path) == 1 else "type",
            )
            resolved = frozenset(
                (*glob_path, *type_path[1:]) for glob_path in glob_paths
            )
            if resolved or unresolved:
                return LexicalResolution(
                    resolved,
                    unresolved or len(resolved) != 1,
                )

        return LexicalResolution(frozenset((type_path,)), False)

    def local_relative_type_path(
        self,
        source_path: str,
        type_path: tuple[str, ...],
    ) -> tuple[str, ...] | None:
        """Resolve a relative ``use child::Type`` path only when it names a local module."""

        if len(type_path) < 2 or type_path[0] in {"crate", "self", "super"}:
            return None
        current_module = _crate_type_path(source_path, "__item__")[:-1]
        candidate_module = self._declared_relative_module_path(
            source_path,
            current_module,
            type_path[:-1],
        )
        if candidate_module is None:
            return None
        return (*candidate_module, type_path[-1])

    def _expand_local_reexport_path(
        self,
        source_path: str,
        item_path: tuple[str, ...],
        visiting: frozenset[
            tuple[str, tuple[str, ...], ReferenceNamespace]
        ],
        namespace: ReferenceNamespace,
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        if _source_module_path(source_path) is None:
            return frozenset((item_path,)), True
        normalized, unresolved = self._normalize_imported_item_path(
            source_path,
            item_path,
        )
        paths = {normalized}
        if len(normalized) < 2 or normalized[0] != "crate":
            return frozenset(paths), unresolved

        visit_key = (_crate_source_root(source_path), normalized, namespace)
        if visit_key in visiting:
            return frozenset(paths), True
        module_path = normalized[:-1]
        surfaces = self._module_surfaces(source_path, module_path)
        if len(surfaces) != 1:
            return frozenset(paths), unresolved

        resolved, nested_unresolved = self._resolve_module_name(
            source_path,
            module_path,
            normalized[-1],
            frozenset(),
            namespace,
        )
        unresolved |= nested_unresolved
        next_visiting = visiting | {visit_key}
        for candidate in resolved:
            if candidate == normalized:
                continue
            nested, candidate_unresolved = self._expand_local_reexport_path(
                source_path,
                candidate,
                next_visiting,
                namespace,
            )
            paths.update(nested)
            unresolved |= candidate_unresolved
        return frozenset(paths), unresolved

    def resolve_reference_paths(
        self,
        unit: RustUnit,
        type_path: tuple[str, ...],
        scope: tuple[int, ...] = (),
        namespace: ReferenceNamespace = "type",
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        """Resolve one source path to canonical identities without terminal-name guessing."""

        resolution = self.resolve_lexical_paths(
            unit,
            type_path,
            scope,
            namespace,
        )
        resolved_paths = resolution.paths
        unresolved = resolution.unresolved or not resolved_paths
        paths: set[tuple[str, ...]] = set()

        for resolved_path in resolved_paths:
            if len(resolved_path) == 1:
                source_module = _scope_module_path(unit, scope)
                if source_module is not None:
                    paths.add((*source_module, resolved_path[0]))
                else:
                    unresolved = True
                continue
            expanded, expanded_unresolved = self._expand_local_reexport_path(
                unit.path,
                resolved_path,
                frozenset(),
                namespace,
            )
            paths.update(expanded)
            unresolved |= expanded_unresolved
        return frozenset(paths), unresolved

    def resolve_function_reference_paths(
        self,
        unit: RustUnit,
        function_path: tuple[str, ...],
        scope: tuple[int, ...] = (),
    ) -> tuple[frozenset[tuple[str, ...]], bool]:
        return self.resolve_reference_paths(
            unit,
            function_path,
            scope,
            namespace="function",
        )

    def reference_path_identities(
        self,
        unit: RustUnit,
        paths: Sequence[tuple[str, ...]],
    ) -> frozenset[RustPathIdentity]:
        identities: set[RustPathIdentity] = set()
        for path in paths:
            if not path:
                continue
            if path[0] == "crate":
                identities.add(RustPathIdentity(_crate_package_root(unit.path), path))
                continue
            for package_root in self._package_roots_by_crate_name.get(path[0], ()):
                identities.add(
                    RustPathIdentity(package_root, ("crate", *path[1:]))
                )
        return frozenset(identities)

    def resolve_nominal_type_definition_identities(
        self,
        unit: RustUnit,
        type_path: tuple[str, ...],
        scope: tuple[int, ...] = (),
    ) -> tuple[frozenset[RustPathIdentity], bool]:
        paths, unresolved = self.resolve_reference_paths(unit, type_path, scope)
        definitions = self.reference_path_identities(unit, paths).intersection(
            self._nominal_type_paths
        )
        return definitions, unresolved or len(definitions) != 1

    def reference_matches(
        self,
        definition: TypeDefinition,
        unit: RustUnit,
        type_path: tuple[str, ...],
        scope: tuple[int, ...] = (),
    ) -> bool:
        paths, _ = self.resolve_reference_paths(unit, type_path, scope)
        return any(
            self.matches_rust_path(definition, unit.path, path) for path in paths
        )

    def matches_rust_path(
        self,
        definition: TypeDefinition,
        source_path: str,
        rust_path: tuple[str, ...],
    ) -> bool:
        if (
            rust_path[0] == "crate"
            and _crate_source_root(definition.key.path) != _crate_source_root(source_path)
        ):
            return False
        return rust_path in self.rust_paths[definition.key]

    def exact(self, key: RetainedOwnerKey) -> tuple[TypeDefinition, ...]:
        return tuple(
            definition
            for definition in self.by_name.get(key.item, ())
            if definition.key == key
        )

TypeGraph = ReferenceResolver
