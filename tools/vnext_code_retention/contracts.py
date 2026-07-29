"""Immutable policy and diagnostic contracts for the retention gate."""

from __future__ import annotations

from dataclasses import dataclass


class PolicyError(ValueError):
    """The policy cannot be interpreted safely."""


@dataclass(frozen=True, order=True)
class Selector:
    path: str
    item: str
    field: str

    @property
    def label(self) -> str:
        return f"{self.path}:{self.item}.{self.field}"


@dataclass(frozen=True)
class Debt:
    selector: Selector
    type_signature: str
    hazards: tuple[str, ...]
    reason: str


@dataclass(frozen=True)
class FrameLocalAllowance:
    selector: Selector
    category: str
    type_signature: str
    hazards: tuple[str, ...]
    reason: str


@dataclass(frozen=True)
class SealedType:
    path: str
    item: str
    rust_paths: tuple[tuple[str, ...], ...]


@dataclass(frozen=True, order=True)
class RetainedOwnerKey:
    path: str
    item: str

    @property
    def label(self) -> str:
        return f"{self.path}:{self.item}"


@dataclass(frozen=True)
class TrackedRustDefinition:
    key: RetainedOwnerKey
    rust_paths: tuple[tuple[str, ...], ...]

    @property
    def label(self) -> str:
        return self.key.label


@dataclass(frozen=True)
class RetainedOwner:
    key: RetainedOwnerKey
    rust_paths: tuple[tuple[str, ...], ...]
    field_inventory_sha256: str
    fully_analyzed_fields: tuple[str, ...]
    temporary_coverage_debt: str | None


@dataclass(frozen=True)
class RemovedSymbolPolicy:
    production_rust_roots: tuple[str, ...]
    identifiers: tuple[str, ...]


@dataclass(frozen=True)
class ForbiddenTokenSequence:
    path: str
    tokens: tuple[str, ...]
    analysis_tokens: tuple[str, ...]
    reason: str


@dataclass(frozen=True)
class MigratedElementState:
    key: RetainedOwnerKey
    rust_paths: tuple[tuple[str, ...], ...]
    reference_inventory_sha256: str

    @property
    def label(self) -> str:
        return self.key.label


@dataclass(frozen=True)
class MigratedElementStatePolicy:
    production_rust_roots: tuple[str, ...]
    states: tuple[MigratedElementState, ...]


@dataclass(frozen=True)
class GenericElementStateBoundary:
    path: str
    allowed_state_key: RetainedOwnerKey | None
    allowed_state_rust_paths: tuple[tuple[str, ...], ...]


@dataclass(frozen=True)
class GenericElementStateAccessPolicy:
    production_rust_roots: tuple[str, ...]
    definitions: tuple[TrackedRustDefinition, ...]
    reference_inventory_sha256: str


@dataclass(frozen=True)
class DefinitionReferenceInventoryPolicy:
    production_rust_roots: tuple[str, ...]
    definitions: tuple[TrackedRustDefinition, ...]
    reference_inventory_sha256: str


@dataclass(frozen=True)
class Policy:
    retained_zones: tuple[Selector, ...]
    temporary_debts: tuple[Debt, ...]
    frame_local_allowances: tuple[FrameLocalAllowance, ...]
    sealed_types: tuple[SealedType, ...]
    retained_owners: tuple[RetainedOwner, ...]
    generic_element_state_access: GenericElementStateAccessPolicy
    generic_element_state_boundaries: tuple[GenericElementStateBoundary, ...]
    migrated_element_states: MigratedElementStatePolicy
    removed_symbols: RemovedSymbolPolicy
    forbidden_token_sequences: tuple[ForbiddenTokenSequence, ...]
    universal_element_dispatch_access: DefinitionReferenceInventoryPolicy


@dataclass(frozen=True)
class Violation:
    rule: str
    message: str
    path: str | None = None
    line: int | None = None


@dataclass(frozen=True)
class Finding:
    selector: Selector
    type_signature: str
    hazards: tuple[str, ...]
    line: int


@dataclass(frozen=True)
class CheckResult:
    violations: tuple[Violation, ...]
    accepted_debts: tuple[Debt, ...]
    retained_field_count: int
    frame_local_allowance_count: int
    production_rust_file_count: int
    removed_identifier_count: int
    migrated_element_state_file_count: int
    migrated_element_state_count: int
    generic_element_state_access_file_count: int
    generic_element_state_boundary_count: int
    universal_element_dispatch_access_file_count: int
    universal_element_dispatch_access_definition_count: int
    retained_owner_count: int
    accepted_owner_coverage_debts: tuple[RetainedOwner, ...]
