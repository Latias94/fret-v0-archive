"""Compose the vNext topology ledger, workspace, and reference checks."""

from __future__ import annotations

from pathlib import Path
from typing import Any

from vnext_topology import ledger, references, workspace


def check_topology(
    config: dict[str, Any],
    metadata: dict[str, Any],
    *,
    root: Path,
) -> list[ledger.Violation]:
    violations: list[ledger.Violation] = []
    ledger.validate_schema(config, violations)
    ledger.validate_frozen_topology_contract(config, violations)
    projected_workspace = workspace.workspace_packages(metadata)
    workspace.validate_package_entries(config, metadata, root, violations)
    workspace.validate_target_packages(config, projected_workspace, violations)
    ledger.validate_target_profiles(config, violations)
    workspace.validate_ci_profiles(config, metadata, violations)
    workspace.validate_render_contract_consumers(config, metadata, violations)
    ledger.validate_temporary_dependency_groups(config, violations)
    references.check_removed_references(config, root, violations)
    return violations
