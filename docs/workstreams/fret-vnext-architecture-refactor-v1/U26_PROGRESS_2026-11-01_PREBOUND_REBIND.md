# U26: consume the bootstrap surface's coordinate guard

Date: 2026-11-01. Base: `6598d20777252e2bf30220f503db5b7419fbcb23`.
Status: focused custody RED/GREEN, complete affected acceptance and independent source review
PASS. Native surface rebind, actual Device loss and U26-U29 remain open.

The default WgpuBackendBootstrap creates a surface-compatible surface before awaiting adapter/
Device creation, then stores that surface plus its exact SurfaceCoordinates in WgpuBackend.
The first create_surface checks the coordinates and takes the surface. Previously it retained
prebound_coordinates afterward, so a later legitimate binding generation was rejected against
the original bootstrap coordinates before reaching the fresh target-thread surface-creation path.
The context-only constructor starts without either field and did not exercise this defect in the
offscreen workbench fixtures.

Candidate v1 extracts the existing exact coordinate check and surface.take into one private
generic function without changing their behavior. A drop sentinel makes the one-shot custody
observable without inventing a fake wgpu Surface or OS handle. Four focused tests execute in01:
two PASS (foreign target/target-generation/binding-generation preservation and no-prebound path),
two FAIL (consumption leaves the old guard, and next binding returns CoordinatesMismatch).
These are executed tests of the actual extracted production handoff, not a real GPU/OS surface
or native event-loop rebind run. The original source and failures are retained.

Candidate v2 clears coordinates only after exact comparison succeeds and takes the surface in
the same synchronous infallible handoff. Mismatch still preserves both fields and drop count;
matching consumption transfers exactly once, and the next generation returns no prebound surface
so the existing caller must create one using the current BorrowedSurfaceTarget. No raw handle,
Device/Queue/Renderer, service namespace, release-ack, target-generation or coordinator check is
changed. Focused02 passes all four tests with the original assertions. Complete renderer03 passes
274 tests with no skips; actual required font/manifest hardware04 passes thirteen cases. Both
complete facade/probe configurations05/06 pass 122 tests each with seventeen manual skips each.
Strict owner/consumer lint07 and format08 pass. No dependency, toolchain, font profile, cost budget
or source-policy rule changes. Full UI/host suites remain historical at their unchanged source
scope; this renderer correction does not relabel them as newly executed.

The helper tests separate pending first-surface authority from later target leasing. They do not
prove native surface recreation, compositor acquisition/present, timeout, or actual Device-loss
notification. Clearing a consumed guard is not Device/resource recovery. ADR 0338 still permits
the declared rebind, target recreation or quarantine/restart outcome; native OS execution and the
selected real-device-loss recovery/restart journey remain required before U26 admission. No new
Application, control-plane noun, compatibility route or in-process live-code mechanism is added.

## Independent review and evidence boundaries

The focused Codex review authenticates v1 extraction against the immutable base and v2 against
the exact frozen source. It finds no confirmed P0-P2 in the two Rust deltas and inspects foreign
custody, subsequent fresh target borrow, SurfaceState creation failure, and coordinator/driver
lease/release checks. It explicitly does not attest native surface execution or test PASS. Parent
finite input/read custody09 verifies all 847 named inputs, two final Rust deltas, four version
snapshots and sixteen recorded review reads. Layering10, topology11, own-base12, retained-debt14/15,
ADR16, workstream17, skills18, teaching19 and whitespace20 pass. The inherited workstream surface13
remains FAIL in the same fourteen categories. No scope is widened by these source-only checks. No helper check
is used as a replacement for native default-bootstrap rebind or real Device loss/recovery.

| Parent-executed check | Outcome |
| --- | --- |
| Extracted original behavior01 | Two PASS/two FAIL, retained |
| Guard consumption02 | Four PASS, same assertions |
| Complete renderer library03 | 274 PASS/no skips |
| Required fonts/native manifest hardware04 | Thirteen PASS/forty unselected |
| Complete facade/probe05 heap and06 unprofiled | 122 PASS/seventeen manual skips each |
| Strict owner/consumer lint07 and format08 | PASS |

The [raw evidence receipt](evidence/u26-prebound-rebind-2026-11-01/README.md) retains source
identities, the first RED and all actual acceptance outcomes. Actual native default-bootstrap
surface rebind and real-device-loss recovery remain open; U26-U29 stay active.
