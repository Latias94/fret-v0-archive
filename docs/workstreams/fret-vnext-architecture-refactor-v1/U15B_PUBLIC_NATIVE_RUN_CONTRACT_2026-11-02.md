# U15b: public native Spec execution

Status: implementation contract; validation and OS admission are separate evidence.

The existing desktop feature supplies `Spec::run`. The public factory, one through eight concrete
initial roots, Resource batch, Extension batch, and atomic initial publication are the same inputs
used by TestApp. `application::startup::prepare` remains their sole preparation implementation.
No native root trait, new runtime, erased root family, compatibility feature, or second prelude is
introduced. Native toolkit ownership stays in `fret-host-winit`; composition never imports winit.

1. The host owns EventLoop construction, its cross-thread notification target, and consuming
   execution of the existing NativeEventLoopOwner. Its returned wake handle can be disabled after
   producers drain. Disabling linearizes with native notification and retains no author state.
   Construction/run failure is explicit; dropping the handler still returns its original typed
   owner through the existing startup slot.
2. The existing Tokio execution owner receives the probe's bounded main/deadline Dispatcher.
   Production and the probe use that one implementation. The main thread consumes the coalesced
   wake bit before draining and polling the lifecycle. Each turn honors immediate work and the
   earliest actual main and runtime-ledger deadlines; pending async work and invalidated
   publications request follow-up frames. An idle app waits after all existing scheduling
   obligations are accounted for. Terminal cleanup preserves a bounded native poll opportunity
   because renderer release has no Waker argument, even when the runtime reports no repoll.
   Startup and terminal cleanup have finite,
   monotonic deadlines; pending work does not refresh them.
3. Only ordered root-neutral Window descriptions cross into the host. The complete concrete
   Window family stays in one composition-owned move-only slot until the all-target barrier calls
   its continuation once. Binding uses each target's actual accepted logical bounds. The callback
   rebuilds cleanly rejected Windows or authenticated recovery positions with the same metadata;
   an uncalled continuation returns the untouched family. A panic never manufactures a value.
4. After publication the event loop remains live until all native Windows have completed logical
   close and released their renderer targets, an operational fault requests recovery, or a host
   failure stops execution. Closing the last Window selects explicit final exit. A failure while
   this exit is pending stays an exit failure and cannot request relaunch.
5. An operational recovery request is consumed by this exact lifecycle's existing recovery
   coordinator, including safe-point/checkpoint capture and final teardown. Its native handoff is
   returned as a structured result. Returning that handoff does not claim that a supervisor has
   launched another child. Ordinary successful exit, exit failure, recovery handoff, and retained
   custody remain distinguishable.
6. Setup failure returns the original Spec; prepublication failure returns the original concrete
   Window family when still owned, and committed failure returns only authenticated recovery
   positions. Public failures do not erase F or W. An opaque terminal-custody value retains the
   exact native owner/final-exit/recovery state plus its execution support when cleanup cannot
   finish. Its Drop fallback retains that connected unit; it never claims release by discarding
   a pending bootstrap, backend error, target, Runnable, or running blocking task.
7. Finalization uses the existing lifecycle terminal states and their next-deadline/repoll data,
   then closes and drains the managed spawner, closes queued dispatcher work, waits for counted
   background wrappers, and disables the native notification target. Runtime shutdown cannot
   block indefinitely after the bounded cleanup interval. A successful result requires all
   applicable teardown and execution receipts.

Verification must cover normal last-Window exit, heterogeneous atomic publication using accepted
bounds, exact rejected-value custody, an off-thread completion while idle, deadline scheduling,
operational recovery, explicit-exit failure without restart, and retained bootstrap/target custody.
CPU owner tests, a consumer depending only on fret, actual OS/GPU execution, and packaged evidence
are separate scopes. Locked-console admission cannot be bypassed. No local success completes
U26, U24a, or the U29 product decision.
