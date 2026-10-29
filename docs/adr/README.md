# Architecture Decision Records

ADRs record hard-to-change contracts and their rationale. They are decision history, not project
status pages or implementation journals.

Start with:

- [Fret architecture](../architecture.md)
- [Golden architecture index](../golden-architecture.md)
- [Current implementation alignment](IMPLEMENTATION_ALIGNMENT.md)
- [vNext architecture plan](../plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md)

## Active vNext Owners

ADRs 0334-0345 are the accepted vNext contract set. Later ADRs should be rare: amend one of these
owners unless the decision is genuinely independent and hard to reverse.

| ADR | Decision owner |
| --- | --- |
| [0334](0334-public-authoring-and-element-lowering-v2.md) | Public authoring, Entity/View identity, and element lowering. |
| [0335](0335-scoped-resources-and-transactional-extensions.md) | Scoped Resources, transactional Extensions, and attributable contributions. |
| [0336](0336-owned-runtime-code-and-code-free-retention.md) | Runtime code ownership, epochs, quiescence, and code-free retention. |
| [0337](0337-transactional-live-code-patching.md) | Patch authenticity, live-code transaction boundaries, and restart policy. |
| [0338](0338-vnext-crate-topology-and-host-boundaries.md) | Package topology, rendering ownership, target hosts, composition, and release waves. |
| [0339](0339-query-resource-ownership-and-cache-lifecycles.md) | Query service ownership, entries, observers, fetch work, and cache lifecycles. |
| [0340](0340-host-neutral-accessibility-action-ingress.md) | Accessibility snapshots, host-neutral requests, capabilities, and fail-closed dispatch. |
| [0341](0341-capability-scoped-ui-handler-contexts.md) | Capability-scoped handler contexts, View listeners, signatures, and HandlerId bindings. |
| [0342](0342-frame-local-advanced-elements-and-sealed-node-dispatch.md) | Advanced Element lifetimes, sealed nodes, static dispatch, and resource release. |
| [0343](0343-placement-owned-virtual-list-windowing.md) | View-owned row construction, placement-local virtualization, and bounded keep-alive. |
| [0344](0344-view-placements-and-atomic-window-publication.md) | Placement identity, render attempts, and atomic Window publication. |
| [0345](0345-incremental-window-products-and-scene-execution.md) | Incremental Window products, mutation-boundary proof, complete scene execution, and measured batching/residency choices. |

Acceptance does not mean implementation. Read
[IMPLEMENTATION_ALIGNMENT.md](IMPLEMENTATION_ALIGNMENT.md) before relying on a target API or crate.

## Authority

When documents disagree, use this order:

1. The active ADR that owns the contract.
2. A narrower accepted ADR that explicitly amends that owner.
3. Current implementation alignment and behavior-level evidence.
4. The active workstream plan for execution order.
5. Historical workstreams, audits, and wiki shards as context only.

Existing layout, input, focus, text, semantics, rendering, and docking ADRs remain mechanism
constraints where they do not conflict with the vNext owner graph.

## Lifecycle

- **Proposed**: under design; do not scale implementation around it yet.
- **Accepted**: current stable contract.
- **Accepted (vNext contract freeze)**: accepted target contract; implementation may be incomplete.
- **Deferred**: intentionally outside the current delivery scope.
- **Superseded**: retained decision history; do not implement new work against it.

Superseded ADRs stay in this directory because the rejected alternatives and replacement rationale
remain useful. They are excluded from active navigation instead of copied into an archive tree.

## Metadata

vNext participants carry one machine-readable comment. Amendment edges may be many-to-many, must be bidirectional, and do not transfer the original semantic owner unless the decision explicitly supersedes it:

```text
<!-- fret-adr-metadata
{
  "schema_version": 1,
  "status": "accepted-vnext-contract-freeze",
  "alignment": "partially-aligned",
  "vnext_contract_domains": ["public-authoring"],
  "supersedes": ["0039"],
  "amends": []
}
-->
```

Replacement relations must be reciprocal and sorted. Validate them with:

```bash
python3 tools/check_adr_supersession.py
```

## Writing Rules

An ADR contains the decision, context, alternatives, consequences, normative requirements, and
replacement relations. It does not contain:

- per-commit implementation logs;
- volatile repository counts;
- duplicated workstream checklists;
- long command transcripts;
- status prose already represented by metadata and alignment evidence.

Keep implementation detail in the active workstream or an immutable wiki evidence shard. Keep the
alignment page to one current gap and one to three evidence anchors per active owner.

## Discovery

There is intentionally no hand-maintained all-ADR catalog. Filenames keep stable numeric IDs, and
repository search is the complete index:

```bash
rg --files docs/adr | sort
rg -l "focus|virtual list|renderer" docs/adr
rg -n "superseded_by|amended_by" docs/adr
```

Optional upstream checkouts such as Zed/GPUI are non-normative. See [repo-ref policy](../repo-ref.md)
for pinned reference revisions.
