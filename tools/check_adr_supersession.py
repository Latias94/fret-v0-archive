#!/usr/bin/env python3
"""Validate the vNext ADR replacement, amendment, and domain-owner graph.

Only an explicit ``fret-adr-metadata`` JSON block is normative for this gate. Links and phrases in
the rest of an ADR remain historical prose and are deliberately ignored.

Replacement ADR metadata:

    <!-- fret-adr-metadata
    {
      "schema_version": 1,
      "status": "accepted-vnext-contract-freeze",
      "alignment": "partially-aligned",
      "vnext_contract_domains": ["element-lowering", "public-authoring"],
      "supersedes": ["0031", "0039"],
      "amends": ["0028"]
    }
    -->

Superseded ADR metadata uses a sorted array because one old decision may span multiple vNext
owners:

    <!-- fret-adr-metadata
    {
      "schema_version": 1,
      "status": "superseded",
      "superseded_by": ["0334", "0335"]
    }
    -->

An amended ADR keeps its existing human-readable status and declares only its primary amender:

    <!-- fret-adr-metadata
    {
      "schema_version": 1,
      "amended_by": ["0334"]
    }
    -->
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Mapping, Sequence


WORKSPACE_ROOT = Path(__file__).resolve().parent.parent
ADR_ID_PATTERN = re.compile(r"^(?P<id>\d{4})-")
ADR_ID_VALUE_PATTERN = re.compile(r"\d{4}")
DOMAIN_PATTERN = re.compile(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*")
METADATA_PATTERN = re.compile(
    r"<!--[ \t]+fret-adr-metadata[ \t]*\r?\n(?P<payload>.*?)\r?\n[ \t]*-->",
    re.DOTALL,
)
ARRAY_FIELDS = frozenset(
    {
        "vnext_contract_domains",
        "supersedes",
        "superseded_by",
        "amends",
        "amended_by",
    }
)
VALID_METADATA_KEYS = frozenset(
    {"schema_version", "status", "alignment"} | ARRAY_FIELDS
)
VALID_METADATA_STATUSES = frozenset(
    {"accepted-vnext-contract-freeze", "superseded"}
)
VALID_REPLACEMENT_ALIGNMENTS = frozenset(
    {
        "not-implemented",
        "partially-aligned",
        "aligned-with-known-gaps",
        "aligned",
    }
)


EXPECTED_VNEXT_DOMAIN_OWNERS: dict[str, str] = {
    "element-lowering": "0334",
    "entity-view-identity": "0334",
    "public-authoring": "0334",
    "scoped-resources": "0335",
    "transactional-extensions": "0335",
    "code-free-retention": "0336",
    "runtime-code-ownership": "0336",
    "safe-point-census": "0336",
    "live-code-transaction": "0337",
    "patch-candidate-authenticity": "0337",
    "crate-topology": "0338",
    "render-host-boundary": "0338",
    "query-resource-lifecycle": "0339",
    "accessibility-action-ingress": "0340",
    "ui-handler-contexts": "0341",
}

EXPECTED_SUPERSESSION_EDGES: dict[str, tuple[str, ...]] = {
    "0334": (
        "0031",
        "0039",
        "0051",
        "0085",
        "0086",
        "0110",
        "0187",
        "0213",
        "0223",
        "0269",
        "0308",
        "0319",
    ),
    "0335": ("0016", "0031", "0051", "0111", "0187", "0223", "0319"),
    "0336": ("0074", "0086", "0105", "0110", "0111", "0213", "0223", "0308"),
    "0337": ("0105", "0110"),
    "0338": (
        "0016",
        "0037",
        "0052",
        "0074",
        "0090",
        "0092",
        "0105",
        "0110",
        "0111",
        "0154",
        "0308",
    ),
    "0339": ("0225",),
    "0340": (),
    "0341": (),
}

EXPECTED_AMENDMENT_EDGES: dict[str, tuple[str, ...]] = {
    "0334": ("0028", "0160", "0165", "0212"),
    "0335": ("0013", "0065", "0112", "0326"),
    "0336": (
        "0001",
        "0005",
        "0034",
        "0141",
        "0159",
        "0176",
        "0177",
        "0178",
        "0184",
        "0224",
        "0312",
        "0327",
    ),
    "0337": (),
    "0338": (
        "0004",
        "0056",
        "0060",
        "0066",
        "0067",
        "0068",
        "0069",
        "0077",
        "0084",
        "0100",
        "0106",
        "0109",
        "0129",
        "0132",
        "0231",
        "0232",
        "0240",
        "0245",
        "0287",
        "0314",
        "0325",
        "0330",
    ),
    "0339": (),
    "0340": ("0033", "0288"),
    "0341": ("0334", "0336", "0338"),
}


@dataclass(frozen=True)
class Violation:
    rule: str
    path: Path
    message: str


@dataclass(frozen=True)
class AdrMetadata:
    adr_id: str
    path: Path
    fields: frozenset[str]
    status: str | None
    alignment: str | None
    domains: tuple[str, ...]
    supersedes: tuple[str, ...]
    superseded_by: tuple[str, ...]
    amends: tuple[str, ...]
    amended_by: tuple[str, ...]


def _violation(rule: str, path: Path, message: str) -> Violation:
    return Violation(rule=rule, path=path, message=message)


def _read_array(
    data: Mapping[str, object],
    field: str,
    path: Path,
    violations: list[Violation],
    *,
    item_description: str,
    valid_item: Callable[[str], bool],
) -> tuple[str, ...]:
    if field not in data:
        return ()
    value = data[field]
    if not isinstance(value, list):
        violations.append(
            _violation(
                "metadata-schema",
                path,
                f"{field} must be a JSON array of {item_description}",
            )
        )
        return ()

    values: list[str] = []
    for index, item in enumerate(value):
        if not isinstance(item, str) or not valid_item(item):
            violations.append(
                _violation(
                    "metadata-schema",
                    path,
                    f"{field}[{index}] must be {item_description}",
                )
            )
            continue
        values.append(item)

    duplicates = sorted(item for item, count in Counter(values).items() if count > 1)
    if duplicates:
        violations.append(
            _violation(
                "metadata-array-duplicate",
                path,
                f"{field} contains duplicate values: {', '.join(duplicates)}",
            )
        )
    if values != sorted(values):
        violations.append(
            _violation(
                "metadata-array-order",
                path,
                f"{field} must be sorted ascending",
            )
        )
    return tuple(dict.fromkeys(values))


def _parse_metadata(
    adr_id: str, path: Path, text: str, violations: list[Violation]
) -> AdrMetadata | None:
    matches = list(METADATA_PATTERN.finditer(text))
    if not matches:
        return None
    if len(matches) != 1:
        violations.append(
            _violation(
                "metadata-count",
                path,
                f"ADR {adr_id} must contain at most one fret-adr-metadata block; found {len(matches)}",
            )
        )
        return None

    try:
        value = json.loads(matches[0].group("payload"))
    except json.JSONDecodeError as exc:
        violations.append(
            _violation(
                "metadata-json",
                path,
                f"ADR {adr_id} has invalid fret-adr-metadata JSON: {exc}",
            )
        )
        return None

    if not isinstance(value, dict):
        violations.append(
            _violation(
                "metadata-schema",
                path,
                f"ADR {adr_id} fret-adr-metadata must be a JSON object",
            )
        )
        return None

    fields = frozenset(value)
    unknown_keys = sorted(fields - VALID_METADATA_KEYS)
    if unknown_keys:
        violations.append(
            _violation(
                "metadata-schema",
                path,
                "unknown fret-adr-metadata fields: " + ", ".join(unknown_keys),
            )
        )
    if value.get("schema_version") != 1:
        violations.append(
            _violation("metadata-schema", path, "schema_version must be 1")
        )

    status_value = value.get("status")
    status = status_value if isinstance(status_value, str) else None
    if status_value is not None and status not in VALID_METADATA_STATUSES:
        violations.append(
            _violation(
                "metadata-schema",
                path,
                "status must be 'accepted-vnext-contract-freeze' or 'superseded'",
            )
        )

    alignment_value = value.get("alignment")
    alignment = alignment_value if isinstance(alignment_value, str) else None
    if alignment_value is not None and alignment is None:
        violations.append(
            _violation("metadata-schema", path, "alignment must be a string when present")
        )

    def is_adr_id(item: str) -> bool:
        return ADR_ID_VALUE_PATTERN.fullmatch(item) is not None

    def is_domain(item: str) -> bool:
        return DOMAIN_PATTERN.fullmatch(item) is not None

    domains = _read_array(
        value,
        "vnext_contract_domains",
        path,
        violations,
        item_description="a non-empty kebab-case domain",
        valid_item=is_domain,
    )
    relation_arrays = {
        field: _read_array(
            value,
            field,
            path,
            violations,
            item_description="a four-digit ADR ID",
            valid_item=is_adr_id,
        )
        for field in ("supersedes", "superseded_by", "amends", "amended_by")
    }

    if status == "superseded" and domains:
        violations.append(
            _violation(
                "superseded-active-domain",
                path,
                "a superseded ADR cannot own active vNext contract domains",
            )
        )
    if status != "accepted-vnext-contract-freeze" and domains and status != "superseded":
        violations.append(
            _violation(
                "inactive-domain-owner",
                path,
                "only an accepted vNext contract-freeze ADR may own vNext contract domains",
            )
        )
    if status == "superseded" and relation_arrays["amended_by"]:
        violations.append(
            _violation(
                "amended-is-superseded",
                path,
                "an amended ADR cannot also be marked superseded",
            )
        )

    return AdrMetadata(
        adr_id=adr_id,
        path=path,
        fields=fields,
        status=status,
        alignment=alignment,
        domains=domains,
        supersedes=relation_arrays["supersedes"],
        superseded_by=relation_arrays["superseded_by"],
        amends=relation_arrays["amends"],
        amended_by=relation_arrays["amended_by"],
    )


def _index_adr_files(
    adr_dir: Path, violations: list[Violation]
) -> dict[str, Path]:
    paths_by_id: dict[str, list[Path]] = defaultdict(list)
    for path in sorted(adr_dir.glob("*.md")):
        match = ADR_ID_PATTERN.match(path.name)
        if match is not None:
            paths_by_id[match.group("id")].append(path)

    indexed: dict[str, Path] = {}
    for adr_id, paths in sorted(paths_by_id.items()):
        indexed[adr_id] = paths[0]
        if len(paths) > 1:
            violations.append(
                _violation(
                    "duplicate-adr-id",
                    paths[0],
                    f"ADR {adr_id} has multiple files: "
                    + ", ".join(path.name for path in paths),
                )
            )
    return indexed


def _normalize_edges(edges: Mapping[str, Sequence[str]]) -> dict[str, tuple[str, ...]]:
    return {source: tuple(targets) for source, targets in edges.items()}


def _reverse_edges(edges: Mapping[str, Sequence[str]]) -> dict[str, tuple[str, ...]]:
    sources_by_target: dict[str, list[str]] = defaultdict(list)
    for source, targets in edges.items():
        for target in targets:
            sources_by_target[target].append(source)
    return {
        target: tuple(sorted(sources))
        for target, sources in sorted(sources_by_target.items())
    }


def _validate_expected_graph(
    adr_dir: Path,
    expected_domain_owners: Mapping[str, str],
    supersession_edges: Mapping[str, Sequence[str]],
    amendment_edges: Mapping[str, Sequence[str]],
) -> list[Violation]:
    violations: list[Violation] = []
    for relation, edges in (
        ("supersession", supersession_edges),
        ("amendment", amendment_edges),
    ):
        for source, targets in sorted(edges.items()):
            if not ADR_ID_VALUE_PATTERN.fullmatch(source):
                violations.append(
                    _violation(
                        "checker-config",
                        adr_dir,
                        f"{relation} source '{source}' is not a four-digit ADR ID",
                    )
                )
            if tuple(targets) != tuple(sorted(set(targets))):
                violations.append(
                    _violation(
                        "checker-config",
                        adr_dir,
                        f"{relation} targets for ADR {source} must be sorted and unique",
                    )
                )

    amendment_counts = Counter(
        target for targets in amendment_edges.values() for target in targets
    )
    non_primary = sorted(target for target, count in amendment_counts.items() if count != 1)
    if non_primary:
        violations.append(
            _violation(
                "checker-config",
                adr_dir,
                "amendment targets must form a primary partition; repeated IDs: "
                + ", ".join(non_primary),
            )
        )

    superseded = {target for targets in supersession_edges.values() for target in targets}
    amended = set(amendment_counts)
    overlap = sorted(superseded & amended)
    if overlap:
        violations.append(
            _violation(
                "checker-config",
                adr_dir,
                "an ADR cannot be both superseded and amended: " + ", ".join(overlap),
            )
        )

    replacements = set(supersession_edges) | set(amendment_edges)
    unknown_domain_owners = sorted(set(expected_domain_owners.values()) - replacements)
    if unknown_domain_owners:
        violations.append(
            _violation(
                "checker-config",
                adr_dir,
                "domain owners must be replacement ADRs: " + ", ".join(unknown_domain_owners),
            )
        )
    return violations


def _check_bidirectional_relation(
    metadata_by_id: Mapping[str, AdrMetadata],
    paths_by_id: Mapping[str, Path],
    *,
    forward_field: str,
    reverse_field: str,
    forward_rule: str,
    reverse_rule: str,
    verb: str,
    reverse_verb: str,
) -> list[Violation]:
    violations: list[Violation] = []
    for source in metadata_by_id.values():
        targets = getattr(source, forward_field)
        for target_id in targets:
            if target_id not in paths_by_id:
                violations.append(
                    _violation(
                        "missing-target",
                        source.path,
                        f"ADR {source.adr_id} {verb} ADR {target_id}, but no file exists",
                    )
                )
                continue
            target = metadata_by_id.get(target_id)
            reverse_sources = getattr(target, reverse_field) if target is not None else ()
            if source.adr_id not in reverse_sources:
                violations.append(
                    _violation(
                        forward_rule,
                        source.path,
                        f"ADR {source.adr_id} {verb} ADR {target_id}, but ADR {target_id} "
                        f"does not list it in {reverse_field}",
                    )
                )

    for target in metadata_by_id.values():
        sources = getattr(target, reverse_field)
        for source_id in sources:
            if source_id not in paths_by_id:
                violations.append(
                    _violation(
                        "missing-target",
                        target.path,
                        f"ADR {target.adr_id} {reverse_verb} ADR {source_id}, but no file exists",
                    )
                )
                continue
            source = metadata_by_id.get(source_id)
            forward_targets = getattr(source, forward_field) if source is not None else ()
            if target.adr_id not in forward_targets:
                violations.append(
                    _violation(
                        reverse_rule,
                        target.path,
                        f"ADR {target.adr_id} {reverse_verb} ADR {source_id}, but ADR "
                        f"{source_id} does not list it in {forward_field}",
                    )
                )
    return violations


def _find_decision_cycle(metadata_by_id: Mapping[str, AdrMetadata]) -> tuple[str, ...] | None:
    adjacency: dict[str, set[str]] = defaultdict(set)
    for metadata in metadata_by_id.values():
        adjacency[metadata.adr_id].update(metadata.supersedes)
        adjacency[metadata.adr_id].update(metadata.amends)
        for source in metadata.superseded_by:
            adjacency[source].add(metadata.adr_id)
        for source in metadata.amended_by:
            adjacency[source].add(metadata.adr_id)

    state: dict[str, int] = {}
    stack: list[str] = []
    stack_positions: dict[str, int] = {}

    def visit(node: str) -> tuple[str, ...] | None:
        state[node] = 1
        stack_positions[node] = len(stack)
        stack.append(node)
        for neighbor in sorted(adjacency.get(node, set())):
            neighbor_state = state.get(neighbor, 0)
            if neighbor_state == 1:
                start = stack_positions[neighbor]
                return tuple(stack[start:] + [neighbor])
            if neighbor_state == 0:
                cycle = visit(neighbor)
                if cycle is not None:
                    return cycle
        stack.pop()
        stack_positions.pop(node)
        state[node] = 2
        return None

    nodes = sorted(set(adjacency) | {target for targets in adjacency.values() for target in targets})
    for node in nodes:
        if state.get(node, 0) == 0:
            cycle = visit(node)
            if cycle is not None:
                return cycle
    return None


def check_adr_supersession(
    adr_dir: Path,
    *,
    expected_domain_owners: Mapping[str, str] = EXPECTED_VNEXT_DOMAIN_OWNERS,
    expected_supersession_edges: Mapping[str, Sequence[str]] = EXPECTED_SUPERSESSION_EDGES,
    expected_amendment_edges: Mapping[str, Sequence[str]] = EXPECTED_AMENDMENT_EDGES,
) -> list[Violation]:
    """Return deterministic violations for the vNext ADR decision graph."""

    adr_dir = Path(adr_dir)
    violations: list[Violation] = []
    if not adr_dir.is_dir():
        return [
            _violation(
                "missing-adr-directory",
                adr_dir,
                f"ADR directory does not exist: {adr_dir}",
            )
        ]

    supersession_edges = _normalize_edges(expected_supersession_edges)
    amendment_edges = _normalize_edges(expected_amendment_edges)
    violations.extend(
        _validate_expected_graph(
            adr_dir,
            expected_domain_owners,
            supersession_edges,
            amendment_edges,
        )
    )

    expected_superseded_by = _reverse_edges(supersession_edges)
    expected_amended_by = _reverse_edges(amendment_edges)
    replacement_ids = set(supersession_edges) | set(amendment_edges)
    required_ids = replacement_ids | set(expected_superseded_by) | set(expected_amended_by)

    paths_by_id = _index_adr_files(adr_dir, violations)
    for adr_id in sorted(required_ids - paths_by_id.keys()):
        violations.append(
            _violation(
                "missing-required-adr",
                adr_dir,
                f"required ADR {adr_id} has no matching {adr_id}-*.md file",
            )
        )

    metadata_by_id: dict[str, AdrMetadata] = {}
    for adr_id, path in sorted(paths_by_id.items()):
        try:
            text = path.read_text(encoding="utf-8")
        except OSError as exc:
            violations.append(
                _violation("read-error", path, f"failed to read ADR {adr_id}: {exc}")
            )
            continue
        metadata = _parse_metadata(adr_id, path, text, violations)
        if metadata is not None:
            metadata_by_id[adr_id] = metadata

    for adr_id in sorted((required_ids & paths_by_id.keys()) - metadata_by_id.keys()):
        violations.append(
            _violation(
                "missing-metadata",
                paths_by_id[adr_id],
                f"required ADR {adr_id} has no valid fret-adr-metadata block",
            )
        )

    domain_lists: dict[str, list[str]] = defaultdict(list)
    for domain, owner in expected_domain_owners.items():
        domain_lists[owner].append(domain)
    expected_domains_by_owner: dict[str, tuple[str, ...]] = {
        owner: tuple(sorted(domains)) for owner, domains in domain_lists.items()
    }

    required_replacement_fields = {
        "schema_version",
        "status",
        "alignment",
        "vnext_contract_domains",
        "supersedes",
        "amends",
    }
    for adr_id in sorted(replacement_ids & metadata_by_id.keys()):
        metadata = metadata_by_id[adr_id]
        missing_fields = sorted(required_replacement_fields - metadata.fields)
        if missing_fields:
            violations.append(
                _violation(
                    "replacement-fields",
                    metadata.path,
                    f"replacement ADR {adr_id} is missing fields: {', '.join(missing_fields)}",
                )
            )
        if metadata.status != "accepted-vnext-contract-freeze":
            violations.append(
                _violation(
                    "replacement-status",
                    metadata.path,
                    f"replacement ADR {adr_id} must use status "
                    "'accepted-vnext-contract-freeze'",
                )
            )
        if metadata.alignment not in VALID_REPLACEMENT_ALIGNMENTS:
            violations.append(
                _violation(
                    "replacement-alignment",
                    metadata.path,
                    f"replacement ADR {adr_id} alignment must be one of "
                    f"{sorted(VALID_REPLACEMENT_ALIGNMENTS)}; found {metadata.alignment!r}",
                )
            )

        expected_domains = expected_domains_by_owner.get(adr_id, ())
        if metadata.domains != expected_domains:
            violations.append(
                _violation(
                    "replacement-domains",
                    metadata.path,
                    f"replacement ADR {adr_id} domains must be {list(expected_domains)}; "
                    f"found {list(metadata.domains)}",
                )
            )
        if metadata.supersedes != supersession_edges.get(adr_id, ()):
            violations.append(
                _violation(
                    "supersession-set",
                    metadata.path,
                    f"replacement ADR {adr_id} supersedes must be "
                    f"{list(supersession_edges.get(adr_id, ()))}; "
                    f"found {list(metadata.supersedes)}",
                )
            )
        if metadata.amends != amendment_edges.get(adr_id, ()):
            violations.append(
                _violation(
                    "amendment-set",
                    metadata.path,
                    f"replacement ADR {adr_id} amends must be "
                    f"{list(amendment_edges.get(adr_id, ()))}; "
                    f"found {list(metadata.amends)}",
                )
            )

    for adr_id, expected_replacements in sorted(expected_superseded_by.items()):
        metadata = metadata_by_id.get(adr_id)
        if metadata is None:
            continue
        if metadata.status != "superseded":
            violations.append(
                _violation(
                    "superseded-status",
                    metadata.path,
                    f"replaced ADR {adr_id} must use status 'superseded'",
                )
            )
        if metadata.superseded_by != expected_replacements:
            violations.append(
                _violation(
                    "superseded-by-set",
                    metadata.path,
                    f"ADR {adr_id} superseded_by must be {list(expected_replacements)}; "
                    f"found {list(metadata.superseded_by)}",
                )
            )
        if metadata.amended_by:
            violations.append(
                _violation(
                    "superseded-is-amended",
                    metadata.path,
                    f"superseded ADR {adr_id} cannot also declare amended_by",
                )
            )

    for adr_id, expected_amenders in sorted(expected_amended_by.items()):
        metadata = metadata_by_id.get(adr_id)
        if metadata is None:
            continue
        if metadata.status == "superseded" or metadata.superseded_by:
            violations.append(
                _violation(
                    "amended-is-superseded",
                    metadata.path,
                    f"amended ADR {adr_id} must remain active rather than superseded",
                )
            )
        if metadata.amended_by != expected_amenders:
            violations.append(
                _violation(
                    "amended-by-set",
                    metadata.path,
                    f"ADR {adr_id} amended_by must be {list(expected_amenders)}; "
                    f"found {list(metadata.amended_by)}",
                )
            )
        if metadata.domains and adr_id not in replacement_ids:
            violations.append(
                _violation(
                    "amended-active-domain",
                    metadata.path,
                    f"amended non-replacement ADR {adr_id} cannot own a vNext contract domain",
                )
            )

    violations.extend(
        _check_bidirectional_relation(
            metadata_by_id,
            paths_by_id,
            forward_field="supersedes",
            reverse_field="superseded_by",
            forward_rule="one-way-supersedes",
            reverse_rule="one-way-superseded-by",
            verb="supersedes",
            reverse_verb="is superseded by",
        )
    )
    violations.extend(
        _check_bidirectional_relation(
            metadata_by_id,
            paths_by_id,
            forward_field="amends",
            reverse_field="amended_by",
            forward_rule="one-way-amends",
            reverse_rule="one-way-amended-by",
            verb="amends",
            reverse_verb="is amended by",
        )
    )

    cycle = _find_decision_cycle(metadata_by_id)
    if cycle is not None:
        violations.append(
            _violation(
                "decision-cycle",
                paths_by_id.get(cycle[0], adr_dir),
                "ADR replacement/amendment graph contains a cycle: " + " -> ".join(cycle),
            )
        )

    active_domain_owners: dict[str, set[str]] = defaultdict(set)
    for metadata in metadata_by_id.values():
        if metadata.status == "accepted-vnext-contract-freeze":
            for domain in metadata.domains:
                active_domain_owners[domain].add(metadata.adr_id)

    expected_domains = set(expected_domain_owners)
    for domain in sorted(active_domain_owners.keys() - expected_domains):
        owners = ", ".join(sorted(active_domain_owners[domain]))
        owner_id = min(active_domain_owners[domain])
        violations.append(
            _violation(
                "unknown-domain",
                paths_by_id.get(owner_id, adr_dir),
                f"unregistered vNext contract domain '{domain}' is owned by {owners}",
            )
        )

    for domain, expected_owner in sorted(expected_domain_owners.items()):
        owners = active_domain_owners.get(domain, set())
        if not owners:
            violations.append(
                _violation(
                    "missing-domain-owner",
                    paths_by_id.get(expected_owner, adr_dir),
                    f"vNext contract domain '{domain}' has no active owner",
                )
            )
            continue
        if len(owners) > 1:
            violations.append(
                _violation(
                    "duplicate-domain-owner",
                    paths_by_id.get(expected_owner, adr_dir),
                    f"vNext contract domain '{domain}' has multiple active owners: "
                    + ", ".join(sorted(owners)),
                )
            )
            continue
        actual_owner = next(iter(owners))
        if actual_owner != expected_owner:
            violations.append(
                _violation(
                    "wrong-domain-owner",
                    paths_by_id.get(actual_owner, adr_dir),
                    f"vNext contract domain '{domain}' must be owned by ADR {expected_owner}; "
                    f"found ADR {actual_owner}",
                )
            )

    return sorted(
        violations,
        key=lambda item: (str(item.path), item.rule, item.message),
    )


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--adr-dir",
        type=Path,
        default=WORKSPACE_ROOT / "docs" / "adr",
        help="ADR directory to validate (default: workspace docs/adr)",
    )
    args = parser.parse_args(argv)

    violations = check_adr_supersession(args.adr_dir)
    if violations:
        for violation in violations:
            print(
                f"{violation.path}: [{violation.rule}] {violation.message}",
                file=sys.stderr,
            )
        print(
            f"ADR supersession check failed with {len(violations)} violation(s).",
            file=sys.stderr,
        )
        return 1

    print(
        "ADR supersession check passed: frozen replacement/amendment edges and vNext domain "
        "owners are coherent."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
