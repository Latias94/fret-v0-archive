# Two-Window Entity occurrence transfer - 2026-11-01

Base: `281975b046cc7fe5bdf3019e06187ec27de2eb83`.
Status: bounded actual lifecycle/CPU, strict required-M4/Metal GPU, affected acceptance and
independent source-review/custody PASS. U26-U29 are not complete. The
[progress note](../../U26_PROGRESS_2026-11-01_WINDOW_TRANSFER.md) records precise contracts and limits.

Archive: `raw-validation.zip`, 194 entries, 841,009 bytes; SHA-256
`02a2a27dc1631b8ac720f9694c780990ada6eb4ed86fed58d4911a04ad69809e`. ZIP CRC and every content entry's byte count/hash
match the embedded manifest. All 29 original command outcomes retain argv, controlled environment,
streams and exit code. [Archive metadata](archive-info.json) records scope and identity. The
pre-identity receipt remains in the ZIP; packaging-only checks stay beside it.

One App Resource owns exactly one Movable Entity; each Window root owns a separate Local Entity.
A opens and handles setup before the existing target-install/resource/static-root owners register
and open B. True pointer input drives two eight-action cycles, transferring only the mounted
occurrence, preserving Entity state/identity, and re-resolving Window-only A11→12→13 and B22
Resources during both authoring and actual activation. Each action drives its target and sibling
as two explicitly retained frames. Their visibility is not cross-Window atomic. B closes, exact
closed-Window input rejects, and A still handles count4→5 at A13 before final close/exit.

CPU01/02 pass the complete 37-frame journey, with actual handler-scope observations added in02.
GPU03 retains 757 header-region pixel mismatches from an incorrect black reference clear. V4
freezes the native source-contract clear and retains 363 text mismatches in04/05/06. Existing
glyph diagnostics expose reference ExpandToFit versus ordinary UI FixedFromStyle baselines.
V5 corrects only that independent reference field; no tolerance, image region, state/frame/input
expectation or framework painter is weakened. Original contracts/source snapshots/outcomes remain.

GPU07/08 and final v6 GPU13 pass. The test preserves 37 UI Renderer calls/readbacks/copies (A19/B18)
and 23 independent literal Renderer calls/readbacks/copies outside the lifecycle: sixty explicit
calls/readbacks/copies including references, not every internal queue upload. Six regions partition
all 320x240 RGBA pixels. Distinct glyphs prove counts/scopes; old-source clicks preserve both
images; exact target/binding coordinates remain stable. Each intermediate frame retains its
own snapshots/work/identity. Both renderers/targets drop once after release acknowledgment and
text zero; Local drops [1,1] and Movable drops once after consuming final exit.

Selected frames expose full encoding and uploads despite partial publication. An unchanged
presentation hits whole encoding but still writes 4,656 or 6,320 named geometry bytes in the
small fixture. Logical Arc payload and named GPU writes are not allocator/copy/live-set totals.
V5 consumer builds pass 122 each; lint11's six source-style failures remain. Final v6 hardware13
passes all thirteen cases, both consumers14/15 pass 122 each/seventeen manual skips, and strict
lint16/format17 pass. Source review retains the original clear P2 and its resolution, confirms
the reference typography correction, and finds no new confirmed P0-P2 in final lint deltas.
Parent custody18 verifies 845 current named inputs, six Rust deltas, 32 source-version snapshots
and 74 recorded review reads. All original reports/versions are preserved; archive sealing follows.

This cfg(test) fixture adds no native CLI scenario or schema/version bump. Shared renderer/
shaper/font implementation errors, native multi-Window input/OS surfaces, exact raw Resource
slot identity, direct retired HandlerId invocation, in-flight lifetime and complete memory/release
costs remain outside this proof. Source intake predicts a default-bootstrap prebound-coordinate
rebind rejection and confirms surface rebind preserves the same Device/Renderer family; neither
is executed in this transfer test. ADR 0338 permits quarantine/restart, so the missing in-place
device-family rebuild is not an obligation to invent one. True device-loss notification and
the selected existing-owner recovery/restart outcome still need separate execution.
