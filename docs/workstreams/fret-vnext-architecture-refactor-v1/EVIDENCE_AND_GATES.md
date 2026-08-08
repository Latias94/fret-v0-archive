# Fret vNext Architecture Refactor v1 - Evidence and Gates

Status: Active evidence

Last updated: 2026-08-08

This file records only the current reproducible checkpoint. It is not an append-only build log.
The former full checkpoint ledger remains available in Git at `7c9c5362d2`; immutable engineering
memory lives under `docs/knowledge/engineering/`.

## Current checkpoint

| Area | Command | Observed result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | Pass |
| Runtime View publication | `cargo nextest run -p fret-runtime --test view_publication` | Pass: 46 tests |
| Runtime handler publication | `cargo nextest run -p fret-runtime --test window_handler_publication --no-fail-fast` | Pass: 16 tests |
| Window UI publication and shutdown | `cargo nextest run -p fret-ui --test window_ui_publication` | Pass: 27 tests |
| Stateful/stateless listener publication | `cargo nextest run -p fret-ui --test stateless_listener_publication --test view_listener_publication --test render_once_into_element --no-fail-fast` | Pass: 13 tests |
| Current-head platform text input | `cargo nextest run -p fret-ui -E 'test(/current_head_.*platform_text_input/) or test(/platform_phase_unavailable_models/)' --test-threads=1 --no-fail-fast` | Pass: 4 tests. Query and both edit paths use the exact publication product while the legacy runtime is borrowed; bound queries synchronize current model revisions, and leased or stale model cleanup removes only publication-local timer targets; same-ID replacement cannot reach retired hook state; panic preserves the primary payload and records the exact Window/publication/platform-text-input phase |
| Current-head paint and action state | `cargo nextest run -p fret-ui -E 'test(/current_head_.*paint/) or test(/action_state_writes/) or test(/current_head_stateless_action/)' --test-threads=1 --no-fail-fast` | Pass: 4 tests. Paint reads only the current product and appends to the caller-owned Scene; same-ID replacement cannot reach retired paint or action state. Paint panic records the exact Window/publication/paint phase and resumes the primary payload. Stateless Window-root handlers mutate timer/transient state through the admitting phase even while the legacy `ElementRuntime` is borrowed |
| Ordinary interaction snapshot/patch | `cargo nextest run -p fret-ui -E 'test(/(probe_render_restores_interaction_catalog_and_callsite_identity|duplicate_or_unstable_registration_permanently_rejects_the_identity|focus_only_patch_excludes_text_targets_until_selection_and_ime_are_closed|ime_preedit_disposition_is_closed_and_payload_free|traversal_and_layer_hook_gates_do_not_create_programmatic_focus_barriers|interaction_patch_focus_target_must_belong_to_an_active_visible_layer|arbitrary_hash_key_is_fail_closed_until_canonical_element_keys_land|candidate_panic_leaves_current_focus_and_head_unchanged|disabled_candidate_target_clears_focus_instead_of_forcing_it|focus_patch_does_not_transfer_pointer_capture|inert_candidate_ancestor_blocks_focus_restore|ordinary_republication_restores_exact_structural_focus_before_head_swap|roving_pressable_remains_eligible_for_programmatic_focus_restore|same_structural_identity_with_a_different_kind_does_not_inherit_focus|stable_view_placement_restores_focus_without_an_author_key|traversal_only_gate_does_not_block_programmatic_focus_restore|unkeyed_dynamic_batch_never_transfers_positional_focus|view_placement_cannot_override_unkeyed_dynamic_descendant_poison|view_placement_preserves_outer_provenance_under_element_id_collision)/)' --test-threads=1 --no-fail-fast` | Pass: 19 tests. The snapshot carries only private code-free provenance plus a closed `Idle | Active` IME disposition; arbitrary `Hash` and unkeyed descendants are fail-closed, View placement appends to rather than erases the exact outer occurrence, probe catalogs roll back, prepare validates active-layer/inert/kind/uniqueness gates, and a move-only candidate-bound patch restores eligible fixed-structure or View-placement focus once while pointer capture resets. Text-input-region transfer remains intentionally deferred until caret/selection and host IME coordination are implemented together |
| Publication-owned ordinary Scroll patch | `cargo nextest run -p fret-ui -E 'test(/(scroll_snapshot_rejects_non_finite_offsets|ordinary_republication_restores_publication_owned_scroll_and_clamps_to_new_geometry|incompatible_publication_owned_scroll_keeps_the_candidate_baseline|ordinary_republication_preserves_distinct_external_scroll_handle_baselines|publication_owned_scroll_alias_classification_fails_closed|reconstruction_rebases_publication_owned_scroll_to_the_fresh_view_placement)/)' --test-threads=1 --no-fail-fast` | Pass: 6 tests. Detached mounting creates the private `Scroll(None)` state slot and classifies owner/accessory bindings. One publication owner plus accessories remains eligible, while an external owner, VirtualList owner, or duplicate publication owner sharing the handle fails closed. The code-free snapshot retains exact provenance, exact axis, and a finite non-negative offset; the complete-product-bound single-use patch writes only a fresh internal slot, preserves baseline on axis/provenance rejection, permits target geometry to clamp, rebases one unique same-Entity placement, and preserves distinct external/shared handle baselines. VirtualList raw pixel transfer remains excluded for ADR 0343's anchor product |
| Exact Window attachment coordinate | `cargo nextest run -p fret-runtime window_attachment_coordinate --no-fail-fast --test-threads=1`; `cargo nextest run -p fret-ui window_attachment --no-fail-fast --test-threads=1` | Pass: 2 runtime tests and 4 UI tests. The code-free, non-serializable coordinate retains exact generational Window/Workspace scopes, both stable keys, and the Window resolution stamp. Runtime validation rejects detached-to-attached drift and Workspace A -> B -> A ABA. The UI participant carries the exact current coordinate for every managed Window, rejects stale target and preserved-Window coordinates before the first retirement mutation, revalidates the complete preserved set before candidate construction without consuming a reconstruction target, and checks again immediately before source activation. A pre-activation mismatch runs no author activator, releases the reserved executor permit, and leaves the already committed head visible under fail-closed recovery. Tests use pre-transaction `reattach_window_scope` only to manufacture stale coordinates; no rejection/transaction path reattaches a Window or claims cross-process restoration. |
| Extension all-Window epoch participant | `cargo nextest run -p fret-ui -E 'test(/epoch_participant/)' --test-threads=1 --no-fail-fast` | Pass: 43 tests. Reversible preparation validates every managed runtime/UI/platform/attachment coordinate before mutation. Destructive retirement consumes the exact subset in stable order, preserves Window enrollment/binding, retains only code-free descriptors, and binds its unique participant to the originating reconstruction request. Before any retirement target is consumed, complete structural validation runs; stale attachment coordinates and exact targets with active IME preedit fail closed, while preserved Windows remain part of the structural/attachment barrier without making unrelated active preedit a blocker. Post-apply targets build owned inactive UI/runtime sibling pairs, rebase only one unique same-`GlobalElementId`, same-`EntityId` occurrence onto a fresh placement, validate the complete attachment set around candidate construction, and require the complete candidate set. Admission reserves every source permit before code runs; one exclusive store reservation publishes every sibling UI product and Window head atomically while disjoint Windows remain unchanged. Attachment is checked again before any committed source enters author activation code. Successful activation starts every managed source in stable order and retains its armed exact-source witness. The kernel-ready/no-proof transition releases all render pins under one final reaper, revalidates the complete runtime/source/barrier/UI product and attachment sets, then checks fresh placements, live placement owners, and independent owner/dependency Entity leases at exact revisions; primitive-only empty placement membership is valid. Reconstruction acknowledgement then transfers exact source/barrier authority and affected/preserved finalization pins into the ledger with the complete affected/preserved/absent Window identity. The private UI finalizer retains its store borrow through one atomic runtime completion call. That call releases pins under one reaper deferral, re-enumerates managed Windows, revalidates attachments, heads, replacement and preserved Entity/source liveness, commits, and only then reopens dispatch. Kernel-ready reaper fault, attachment/UI drift, source-owner closure, lost replacement or preserved Entity liveness, handoff abandonment, or safe-code proof bypass all fail closed. This fake handoff does not claim renderer submission or presentation. |
| Reconstruction managed-source activation | `cargo nextest run -p fret-runtime -p fret-ui -E 'test(/(reconstruction_batch_enters_kernel_ready_state_without_producing_proof|middle_reconstruction_activation_failure_cancels_started_source_and_aborts_tail|source_free_reconstruction_activation_does_not_require_execution_ports|reconstruction_source_activation_rechecks_the_exact_gate_after_the_final_reaper|missing_later_reconstruction_activation_releases_its_permit_before_final_reaping)/)' --test-threads=1 --no-fail-fast` | Pass: 5 tests. A sealed source-bound token ties managed registration to the exact source metadata, original activator carrier, reserved permit, and reverse-index capability. Stable multi-Window success consumes every permit without producing proof and retains the active-source witness. Middle failure closes the started prefix and removes the tail. A missing later prepared source abandons its permit before the one final activation reaper. After that reaper, any ordinary gate transition or member/source identity mismatch cancels all started sources instead of returning a false Activated state. Source-free activation touches no execution ports. |
| Reconstruction kernel-ready/no-proof gate | `cargo nextest run -p fret-runtime -p fret-ui --test-threads=1 --no-fail-fast -E 'test(disarmed_reconstruction_transfers_do_not_enter_a_second_owner_reaper) | test(consuming_owner_reap_flush_releases_its_depth_after_one_checkpoint) | test(consuming_owner_reap_flush_rejects_a_nested_guard_created_by_user_drop) | test(reconstruction_batch_enters_kernel_ready_state_without_producing_proof) | test(source_free_reconstruction_activation_does_not_require_execution_ports) | test(kernel_ready_no_proof_rejects_ui_product_drift_without_consuming_target) | test(kernel_ready_no_proof_rejects_owner_reap_fault_after_releasing_pins) | test(kernel_ready_no_proof_revalidates_active_source_owner_after_pin_reap) | test(kernel_ready_no_proof_requires_replacement_entity_liveness_at_checkpoint) | test(kernel_ready_no_proof_requires_entity_dependency_liveness_at_checkpoint) | test(kernel_ready_no_proof_accepts_primitive_only_replacement_membership)'` | Pass: 11 tests. The consuming deferral runs one final owner-reap checkpoint and releases its own depth without a second Drop checkpoint; a nested deferral retained by user Drop rejects success. Successful typestate transfers disarm the moved-from Activated, KernelReady, and accepted pending-guard Drops, so a pending owner remains unreaped until an explicit later checkpoint. The reconstruction transition checks runtime/UI/source/barrier state before pin release and again after the final reaper, then validates fresh placements, live placement owners, and exact owner/dependency Entity leases at the recorded revisions. Root-only and dependency-only lost leases fail closed, while primitive-only empty placement membership succeeds. UI drift consumes no target, owner-reaper panic preserves `AsyncWorkAccounting`, and a source owner entering `Closing` cannot pass. Success exposes only the kernel-ready/no-proof typestate; dropping it retires sources and fails reconstruction closed. The liveness result is a point-in-time checkpoint, not durable proof or a lifetime anchor for later acknowledgement. |
| Conditional U10b substrate acknowledgement/finalization | `cargo nextest run -p fret-runtime -p fret-ui -E 'test(/post_ack/) or test(multi_window_reconstruction_proof_completes_through_production_path) or test(reconstruction_proof_revalidates_entity_liveness_before_acknowledgement) or test(acknowledgement_time_ui_drift_uses_kernel_ready_recovery_classification) or test(dropped_reconstruction_proof_fails_closed_without_reopening_dispatch)' --test-threads=1 --no-fail-fast` | Pass: 9 tests. The production-shaped private substrate validates the entire replacement-plus-preserved UI/attachment set before acknowledgement, then retains exact all-Window authority through final pin release, one reaper, runtime revalidation, and atomic commit. Two affected Windows plus one preserved Window complete together; affected and preserved sources remain active until Window shutdown and unregister exactly once. Replacement or preserved Entity loss, final UI-product drift, handoff Drop, and unaccepted proof loss fail closed without reopening dispatch or panicking. This does not prove the ordinary V1 retained-UI departure path, renderer/surface presentation acknowledgement, or final epoch advancement, and it cannot count as U9a exit or U10b production-enablement evidence. |
| Component Resource publication | `cargo nextest run -p fret-ui --test component_resource_observation --no-fail-fast` | Pass: 7 tests. Direct and nested components observe App, Workspace, and Window scopes, and each committed scoped update invalidates only the exact publication placement |
| Stateless listener Entity-update scope | `cargo nextest run -p fret-runtime -E 'test(handler_scope_rejects_a_foreign_application_before_entity_update)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-ui --test stateless_listener_publication --no-fail-fast --test-threads=1` | Pass: 1 runtime test and 12 UI tests. The UI regressions prove that a stateless component listener updating an explicitly captured Entity resolves a Window override and a Workspace fallback from the exact admitted handler scope. The lifetime-bound sibling-runtime token is opaque, non-cloneable, and non-author-constructible; the runtime rejects a foreign Application before entering the update callback. Ordinary authors receive neither `ScopeId` nor mutable `Application` from this fix |
| Required Resource retry | `cargo nextest run -p fret-runtime -E 'binary(view_publication) or test(required_missing_retry_waits_for_extension_resource_commit)' --test-threads=1 --no-fail-fast` | Pass: 47 tests. A failed current-placement lookup leaves the Window head unchanged and retains only code-free coordinates. Unrelated scopes and a rejected Extension batch schedule nothing; an eligible direct or committed Extension provider schedules once. Newer failure rearms, successful lookup or committed omission clears, and prepared abort, rebind, detach, and retirement preserve the declared boundary |
| Extension replacement disposition | `cargo nextest run -p fret-runtime -E 'binary(extension_replacement) or test(/extension::manifest/) or test(/extension::transaction/)' --test-threads=1 --no-fail-fast` | Pass: 50 tests. The manifest records `Reject`, `Reset`, or `Migrate` under contract version 2 and defaults to `Reject`. `Reject`, missing migration support, and clean encoder failure preserve the installed generation before destructive close; `Reset` transfers no old state. `Migrate` seals one exact transaction-bound batch before owner close, decodes only after old-owner zero, and publishes the migrated Resource with the new graph. Reconstruction activation additionally proves final gate revalidation and permit-before-reaper ordering. |
| Resource migration batch substrate | `cargo nextest run -p fret-runtime -E 'test(/resource::migration::tests::(migration_|erased_capture|sealed_batch)/)' --test-threads=1 --no-fail-fast` | Pass: 5 tests. Exact erased capture restores every source slot without revision or change publication. Capturing/sealed batches and decoder inputs are move-only; duplicate, missing, extra, foreign-transaction, replay, and unconsumed-token paths fail closed |
| Operational Extension Resource migration | `cargo nextest run -p fret-runtime -E 'test(/migrate_/) or test(/abandoning_a_sealed_migration/)' --test-threads=1 --no-fail-fast` | Pass: 14 tests. Departing encoders run while the old owner is Open and restore exact source/codec carriers before seal; opening decoders run only after old typed state and codec census reach zero. Missing support and clean multi-source encode failure preserve the installed generation. Encoder-side restart and decoder errors preserve the sticky first fault, restart-only outcomes return no admitted opening Extension, partial decode cleanup destroys every opening carrier, and normal abandonment uses one deferred-reaper batch with transaction-level attribution |
| Runtime-owned Extension transaction lifetime | `cargo nextest run -p fret-runtime -E 'test(/(public_transaction_handle|preclose_replacement_rejection|pending_transaction_deadline|unrepresentable_extension_timeout|forgotten_reset_handle|never_polled_handle|explicit_poll_cannot|late_poll_teardown_panic|existing_restart_prevents|forgotten_handle_does|forgotten_extension_uninstall_deadline)/)' --test-threads=1 --no-fail-fast` | Pass: 11 tests. The public handle is an opaque no-Drop identity. Pre-close rejection allocates no slot; pending replace/uninstall exposes one independently finite host deadline even when owner quiescence is unbounded. Drop, `mem::forget`, never-poll, late-poll teardown unwind, sticky-restart, and runtime-shutdown paths remove ledger-owned state and opening carriers without retaining the runtime or leaving a Busy slot. Deadline expiry polls owner quiescence first, so the exact Subscription blocker remains the sticky first fault instead of a generic transaction abandonment reason |
| Runtime-owned Extension root session | `cargo nextest run -p fret-runtime -E 'test(/extension::transaction::tests::(pure_data_extension_opens_an_active_session_without_an_activation_ticket|forgotten_required_activation_blocks_graph_mutation_and_expires_to_restart|expired_activation_ticket_never_invokes_author_code|activation_completion_cannot_cross_its_deadline|author_error_cannot_forge_the_runtime_activation_deadline|activation_error_crossing_the_deadline_uses_runtime_disposition|activation_panic_crossing_the_deadline_uses_runtime_disposition|runtime_shutdown_destroys_extension_root_session_retention)/) or test(/extension_session_retains_a_dropped_(task|subscription)_handle_until_uninstall/) or test(/extension_subscription_(decode_failure|decode_panic|callback_panic)/)' --test-threads=1 --no-fail-fast` | Pass: 13 tests. Every committed generation owns a runtime root session. Pure-data generations require no ticket; required executable generations remain admission-closed until complete activation. Runtime time owns entry and terminal deadline classification for success, error, and panic, so author errors cannot forge the restart reason. Exact Task and Subscription work outlives dropped public observation handles, preserves natural Task completion, and is cancelled by replacement, uninstall, or shutdown. Production Extension Subscription activation uses a code-free inbox and counted route; ordinary decode failure retires with exact attribution, while decoder and callback panics record distinct exact Extension/contribution phases and retain both route and execution blockers |
| Extension transaction host deadline | `cargo nextest run -p fret-launch --test-threads=1 --no-fail-fast`; `cargo clippy -p fret-launch --all-targets -- -D warnings`; `cargo check -p fret-launch --target wasm32-unknown-unknown` | Pass: 112 native host tests, native lint, and wasm check. Desktop normal and suspended paths merge the runtime deadline into event-loop `ControlFlow`; web waits until the deadline, executes one bounded runtime poll when due, and opens a new host turn if the current turn already spent its poll budget |
| Staged Extension Resource and migration codec carriers | `cargo nextest run -p fret-runtime -E 'test(/(workspace_close_destroys_the_scope_codec|registered_migration_codec_exactly_once|staged_resource_and_codec|preclose_guard_rejection_returns_unadmitted_resource_and_codec|codec_registry_rejects|typed_codec_erases|rejected_migratable_resource_returns)/)' --test-threads=1 --no-fail-fast` | Pass: 8 tests. Typed codecs validate exact type and source routes before user decode; rejected runtime/origin admission returns the intact value-plus-lease carrier. After opening-owner reservation, staged Resource values and codecs remain counted as `TypedState` and `CodeRegistry` across pending quiescence. Clean pre-close rejection returns both without residue; commit transfers the same carriers into `ResourceStore` and the codec registry. Reset invokes neither codec, while exact scope close, uninstall, and runtime shutdown destroy a registered codec exactly once |
| Retained virtual list | `cargo nextest run -p fret-ui --lib -E 'test(/virtual_list/)' --no-fail-fast` | Pass: 69 tests |
| Frame-local provider | `cargo nextest run -p fret-ui --lib -E 'test(/provider/)' --no-fail-fast` | Pass: 8 tests |
| Runtime frame carrier | `cargo nextest run -p fret-runtime --lib -E 'test(/frame_carrier/) or test(/frame_value/)' --no-fail-fast` | Pass: 10 tests |
| Runtime carrier teardown arbitration | `cargo nextest run -p fret-runtime application::panic_tests::` | Pass: 22 tests. Clean release unregisters the main carrier before optional owner reaping; value panic, accounting fault, reaper panic, actual Rust unwind, compound outer-lease accounting, and relative depth restoration when user Drop retains a nested deferral remain distinct and fail closed. Extension close-guard Drop isolates restart and owner-poison borrow panics rather than replacing an active unwind |
| Pending Window declaration carrier | `cargo nextest run -p fret-runtime --lib -E 'test(/census::tests::/) or test(/handler_binding::tests::/) or test(/subscription_binding::declaration::tests::/)' --no-fail-fast` | Pass: 10 tests. Pending Handler and source activator values move with their exact lease, terminal cleanup uses the original ledger, and a source destructor panic keeps its blocker plus exact restart reason. Reversible transferable release returns the still-live value only after no-reap unregister and poisons the exact owner on accounting uncertainty |
| External Window publication census | `cargo nextest run -p fret-ui --test window_ui_publication`; `cargo nextest run -p fret-ui publication::tests::`; `cargo nextest run -p fret-runtime window_publication --test-threads=1 --no-fail-fast`; `python3 tools/test_vnext_authoring.py` | Safe publication requires the retention-registered prepared typestate. Preparation derives Entity, resolved Resource-provider, Handler, and Subscription origins and binds the move-only inventory to one runtime/Window/publication coordinate. `fret-ui` marks only its exhaustively audited sealed product complete; the product now also retains code-free platform Window, last-successful bounds, and root-name reconstruction coordinates. Legacy typed/model/global state, static SVG pointers, diagnostics callsite pointers, and test behavior remain incomplete. Replacement still requires one exact old-product proof before activation. Partial multi-origin cleanup and index-removal panic keep named blockers, poison admission, and run no new activator |
| Application/UI lifetime and Extension departure | `cargo nextest run -p fret-runtime -E 'test(/extension::transaction::tests/) or test(/window_publication::authority::tests/)' --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-ui -E 'test(/publication::tests::/) or binary(window_ui_publication)' --test-threads=1 --no-fail-fast` | Pass: 62 runtime and 60 UI tests at the retained-inventory checkpoint; the dedicated participant row records the newer conditional substrate. One strong anchor keeps accounting alive through Application-first drop and UI abandonment. Per-publication inventories validate exact runtime coordinates, Extension ancestors, and generations before registration. A sealed production product is complete and does not block a disjoint departure; known legacy/static/diagnostics products remain incomplete. Ordinary V1 exact retained-UI intersections now request recovery before `Closing`; reversible all-Window preflight, destructive retirement, reconstruction, atomic visibility/source activation, and ledger-owned finalization through commit remain conditional U10b substrate reachable only through an explicit unsafe, runtime-bound owner-crate test authority. Complete interaction transfer, renderer/surface presentation, and final epoch coordination are conditional U10b work rather than U9a blockers. |
| Ordinary V1 retained-UI Extension disposition | `cargo nextest run -p fret-runtime -E 'test(replacement_with_exact_retained_window_ui_is_restart_only_before_close) or test(uninstall_with_exact_retained_window_ui_is_restart_only_before_close) or test(cascade_with_exact_retained_window_ui_is_restart_only_before_close) or test(retained_window_ui_does_not_block_fresh_install_or_disjoint_uninstall) or test(disjoint_complete_window_ui_product_does_not_block_replacement)' --test-threads=1 --no-fail-fast` | Pass: 5 tests. Exact retained-UI intersection on replace, uninstall, or dependent cascade returns `RestartRequired(WindowUiReconstructionUnavailable)` before a transaction exists or any departing owner leaves `Open`; graph fingerprint/revision and the retained product remain unchanged, and replacement returns its incoming Extension. Fresh install plus complete-disjoint replace/uninstall still finish in-process. The conditional all-Window route is reachable only after an explicit unsafe issuance of a runtime-bound owner-crate test authority and is not part of ordinary V1 replace/uninstall. |
| All-Window Extension epoch preparation | `cargo nextest run -p fret-ui -E 'test(prepare_collects_every_managed_window_without_retiring_any_product) | test(missing_ui_product_fails_preparation_without_retiring_runtime_heads) | test(partially_consumed_retirement_request_cannot_prepare_the_window_batch)' --test-threads=1 --no-fail-fast` | Pass: 3 tests. A real Extension Resource origin marks one product as the exact retirement subset while a disjoint product still joins the complete managed-Window batch. Stable scope-key ordering, platform/scope/publication identity, last-successful bounds, root name, and code-free interaction snapshots are captured before mutation. Missing UI products and requests whose first target was already taken retire no runtime head; batch drop and every mismatch request `WindowUiRetirementIncomplete`, preserve the installed graph, and leave shutdown authority usable |
| Diagnostics retained-field fail-closed audit | `cargo nextest run -p fret-ui --features diagnostics -E 'test(retained_field_inventory_completes_only_for_sealed_product_fields)' --test-threads=1 --no-fail-fast`; `cargo clippy -p fret-ui --all-targets --features diagnostics -- -D warnings` | Pass: the diagnostics build remains incomplete while the retained tree can carry author callsite static pointers; the feature-specific audit compiles and the strict lint gate passes |
| Exact Extension Window pre-close retirement | `cargo nextest run -p fret-runtime -E 'test(/(complete_multi_extension_product_requires_reconstruction_before_admission_reopens|one_extension_across_two_windows_requires_one_sealed_exact_batch|partial_exact_window_ui_retirement_batch_fails_closed_before_owner_close|duplicate_exact_window_ui_retirement_target_fails_closed_before_owner_close|foreign_exact_window_ui_retirement_proof_fails_closed_before_owner_close|extension_window_ui_cleanup_failure_cannot_forge_proof_or_replace_first_fault|missing_exact_window_ui_retirement_proof_never_closes_the_departing_owner|disjoint_complete_window_ui_product_does_not_block_replacement|replacement_with_unattributed_window_ui_products_is_restart_only_before_close|uninstall_with_unattributed_window_ui_products_is_restart_only_before_close|incomplete_product_with_known_origin_still_blocks_a_disjoint_departure)/)' --test-threads=1 --no-fail-fast` | Pass: 11 tests. Exact complete products retire only through move-only runtime target, receipt acknowledgement, batch seal, and transaction proof acceptance. Owner state remains `Open` before proof/poll; any incomplete product stays globally conservative. The runtime removes exact heads and publication-local products while preserving UI-managed Window enrollment and platform binding; receipt cleanup failure cannot forge a proof or replace `UiPublicationRetirementFailed` as first fault |
| Runtime Extension Window reconstruction barrier | `cargo nextest run -p fret-runtime -E 'test(/(complete_multi_extension_product_requires_reconstruction_before_admission_reopens|one_retirement_request_issues_only_one_window_ui_participant|one_extension_across_two_windows_requires_one_sealed_exact_batch|duplicate_reconstruction_publication_fails_closed|opening_activation_deadline_starts_only_after_reconstruction_proof|dropped_reconstruction_request_fails_closed_without_reopening_dispatch|forgotten_reconstruction_request_reaches_runtime_owned_deadline|dropped_reconstruction_proof_fails_closed_without_reopening_dispatch|accepted_reconstruction_proof_still_obeys_the_transaction_deadline|foreign_reconstruction_proof_cannot_replace_the_first_fault|runtime_shutdown_releases_a_pending_reconstruction_transaction)/)' --test-threads=1 --no-fail-fast` | Pass: 11 tests. Retirement proof permits owner close and graph apply but leaves `ExtensionClosing`, the close guard, and a code-free pending commit in the runtime ledger. One pristine retirement request issues at most one participant; that participant consumes the exact reconstruction request into a bound batch, and only that bound batch can acknowledge every retired Window. Acknowledgement installs source/barrier/pin authority in `AwaitingFinalization`; only the unsafe UI attestation plus atomic runtime completion releases final pins, begins opening sessions/deadlines, returns `ExtensionCommit`, and reopens admission. Duplicate participant preparation, duplicate replacement publication IDs, reconstruction request/batch drop, forgotten handles plus the bounded deadline, foreign reconstruction proof, first-fault arbitration, and runtime shutdown all fail closed. The UI participant row covers finalization-handoff abandonment; direct unsafe finalization-proof drop/foreign/replay and commit-time reaper-fault matrices remain open. The raw reconstruction seal remains test-only and the finalization seal is unsafe because the runtime cannot validate sibling UI storage. Remaining interaction, renderer presentation, and final-epoch gaps still prohibit production in-process replacement. |
| Runtime Extension Window inactive reconstruction candidates | `cargo nextest run -p fret-runtime -E 'test(/(exact_reconstruction_candidate_reads_the_post_apply_resource_without_reopening_dispatch|multiple_reconstruction_candidates_can_coexist_without_publishing_any_head|foreign_application_rejects_the_linear_reconstruction_target_and_fails_its_origin|pending_handler_cleanup_fault_precedes_generic_reconstruction_failure|prepared_handler_cleanup_fault_precedes_generic_reconstruction_failure|inactive_reconstruction_ui_retention|abandoned_inactive_reconstruction_ui_retention|later_unpublished_ui_retention|unpublished_candidate|unpublished_cleanup_request_drop)/)' --test-threads=1 --no-fail-fast` | Pass: 16 tests. A move-only target yields only exact transaction/revision/Window/source-publication admission; ordinary publication and pre-close ordinary rendering remain blocked under `ExtensionClosing`, while the admitted attempt reads the post-apply Resource graph. Multiple owned candidates coexist with no installed head, source activation, acknowledgement, or proof. Each candidate owns one exact sibling retention and cleanup request; clean release returns an identity-bound proof, while request/receipt/wrapper loss stays counted or fails closed. Pending restart bookkeeping preserves precise Drop-time, carrier, Handler, and Subscription cleanup faults before generic reconstruction failure. The following evidence rows cover paired sibling ownership, atomic visibility, managed source activation, and their remaining no-proof boundary. |
| Reconstruction declaration cleanup lifetime | `cargo nextest run -p fret-runtime -E 'test(/(loose_pending|closed_reconstruction_attempt|clean_pending_handler|later_candidate_cleanup|raw_reconstruction_target_drop|failed_reconstruction_batch|forgotten_checked_out_target|multiple_reconstruction_candidates|rejected_handler_cleanup|rejected_subscription_cleanup)/)' --test-threads=1 --no-fail-fast` | Pass: 13 tests. Draft, render attempt, pending Handler/Subscription declarations, and prepared runtime candidate share one exact cleanup barrier. Closing the draft rejects late declarations before carrier registration and returns their original values. The infallible assertion path releases rejected Handler/Subscription siblings under one owner-reap deferral, runs one final reaper only after all sibling values finish, preserves callback-before-source destructor faults, and does not replace a final owner-reaper first fault. Bound participant/request abandonment and an earlier clean candidate wait for all checked-out targets, preserving a later precise cleanup fault; a poisoned batch cannot accept or seal success. Raw target Drop remains panic-isolated and its restart reason survives gate-borrow contention; a forgotten checked-out holder reaches the bounded transaction deadline rather than reopening dispatch |
| Inactive Window sibling ownership and owner-reap checkpoints | `cargo nextest run -p fret-runtime -p fret-ui -E 'test(/(handler_seal_failure_destroys_sibling_ui_before_runtime_candidate|prepare_failure_destroys_view_sibling_before_pending_handler_and_subscription|registration_rejection_destroys_inactive_view_sibling_before_runtime_code|owner_reap_checkpoint_rejects_candidate_before_head_publication|reconstruction_owns_a_complete_inactive_sibling_until_clean_abort|reconstruction_owner_render_can_read_an_admitted_entity_dependency|inactive_sibling_cleanup_preserves_later_precise_fault_and_finishes_the_batch|reconstruction_error_reaps_sibling_released_entity_before_generic_failure|registration_fault_after_root_carrier_drops_sibling_before_rollback|registration_fault_after_product_insert_drops_sibling_before_rollback|reused_source_cleans_unused_activator_only_after_commit_and_reports_reaper_failure|owner_reap_flush_preserves_a_nested_guard_created_by_user_drop)/)' --test-threads=1 --no-fail-fast` | Pass: 12 tests. Detached UI builds and runtime preparations share one exact cleanup guard. Handler sealing, preparation, registration rejection, and faults after root-carrier or product-index mutation all destroy UI first and leave no double-unregister residue. Explicit checkpoints reject owner-reaper failure before reachability, preserve a nested deferral created by user Drop, and allow `ExtensionClosing` only through the exact reconstruction guard. Reconstruction abort destroys UI fields before retention/runtime cleanup and continues later candidates after a precise fault. Equal-descriptor source reuse retains its unused activator through commit and returns committed restart-required if final cleanup/reaping fails |
| Compound callback teardown | `cargo nextest run -p fret-runtime --test resource_epoch_migration --test resource_observation --test entity_lifecycle --test task_lifecycle --test entity_task_authoring --test-threads=1 --no-fail-fast`; `cargo nextest run -p fret-runtime application::panic_tests::compound_execution_accounting_fault_preserves_primary_and_skips_reaper --test-threads=1` | Pass: 84 integration tests plus the focused accounting test. Entity and Resource preserve callback panic across a final reaper fault; Task and Entity-Task no-reap unregister their outer lease, retain incomplete Task records, skip reaping, and keep the precise callback restart reason |
| Runtime and UI all tests | `cargo nextest run -p fret-runtime -p fret-ui --test-threads=1 --no-fail-fast` | Pass: 2,217 tests |
| Runtime, UI, and facade lint | `cargo clippy -p fret-runtime -p fret-ui -p fret --all-targets -- -D warnings` | Pass |
| Facade without defaults | `cargo check -p fret --no-default-features` | Pass |
| Node policy cleanup | `cargo nextest run -p fret-node --lib -E 'test(/surface_policy/)'` | Pass: 24 tests |
| Known U9b retained-state debt | `python3 tools/check_u9_retained_state_debt.py` | Pass: `LegacyTypedValue` remains at or below its current occurrence budget in `runtime.rs` and is absent from other `fret-ui` source files; this proves neither ownership nor safety |
| Legacy delta tests | `python3 tools/test_legacy_surface_policy.py` | Pass: 22 tests |
| Legacy surface monotonicity | `python3 tools/check_surface_policy.py --compare-ref 7c9c5362d2e275badd59a57f64657204a60c0638` | Pass |
| Package layering | `python3 tools/check_layering.py` | Pass: all declared edges for 104 package roles |
| Module-size drift | `python3 tools/report_largest_files.py --top 30 --min-lines 800` | Observed: the existing test-heavy `extension/transaction.rs` remains at 8,958 lines, with its colocated test module beginning at line 3,226. This slice grows the private `epoch_participant.rs` to 5,765 lines for colocated typestate/fault tests, but it remains outside the top-30 report. Test-module extraction remains maintainability debt rather than a safety prerequisite for this boundary |
| vNext topology | `python3 tools/check_vnext_topology.py` | Pass: 105 classified packages and 22 explicit app-only CI profiles |
| Workstream metadata | `python3 tools/check_workstream_state.py` | Pass |
| ADR ownership graph | `python3 tools/check_adr_supersession.py` | Pass |
| vNext authoring fixtures | `python3 tools/test_vnext_authoring.py` | Pass: package identity; one downstream publication containing a primitive, direct advanced `IntoElement`, and `.child`/`.children` `RenderOnce` values; exactly-once lowering; 3 positive capability cases; and 34 representative rustc compile-fail contracts, including rejection of unregistered safe publication, cloneable attribution, safe attachment of an audited attribution, direct post-commit completion without retirement proof, and bypass of the explicit unsafe code-free lane |
| Facade-only downstream fixture | `python3 tools/test_vnext_facade_authoring.py` | Pass for the existing U8 base only: sole direct `fret` dependency with defaults disabled, including stateless, stateful-child, Resource, and owned-work authoring; rustc rejects ordinary-facade access to `Element`, raw source internals, `ElementContext`, `WeakEntity`, and `WindowUiRuntime`. It does not prove event-time Entity allocation, typed semantic outcomes, keyed dynamic children, explicit conditionals, third-party Extension sessions, or the shared startup lifecycle now owned by U8a |
| Historical supervised-restart proxy | `tools/vnext/live_code_latency_baseline.toml` plus archived `u2-live-code-campaign-2026-07-13.tar.gz` | Valid historical pre-vNext campaign: 120 accepted samples, 0 censored across four corpora; U11a owns the replacement supervisor/harness, U24a records the early packaged-public restart regression baseline, and U11b owns the final paired R33 disposition campaign |
| Headless threshold failure semantics | `python3 tools/perf/test_headless_stress_thresholds.py` | Pass: missing metrics and invalid threshold types fail closed for quad-material and SVG-atlas gates |
| Skills release version semantics | `python3 tools/test_skills_release_version.py` | Pass: first release, no-op, increase, decrease, malformed version, and safe GitHub output behavior |
| RenderDoc response propagation | `cargo nextest run -p fret-renderdoc && cargo clippy -p fret-renderdoc --all-targets -- -D warnings` | Pass: explicit script failure is fatal without summary output, the fresh error envelope wins over runner failure, and output directories are exclusive per invocation |
| Changed workflow syntax | `actionlint .github/workflows/skills-auto-release.yml .github/workflows/consistency-checks.yml .github/workflows/vnext-research-evidence.yml` | Pass |
| Skill anchors and symbols | `python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols` | Pass: 19 skills |
| Default teaching surfaces | `python3 tools/gate_default_teaching_surfaces.py` | Pass: no removed scaffold or frozen authoring API is taught |
| Whitespace | `git diff --check` | Pass |

The retained virtual-list slice moves `RetainedVirtualListHostState` from generic `Any` storage to
the sealed two-frame kernel store. The tests cover cross-frame cache replay, retained window updates
without rerendering the owning cache root, detached-row reuse, expiry, layout, paint, semantics,
scrolling, and prepaint behavior.

`ElementContext::provide` no longer writes `ProvidedState<T>` into either generic Window state map.
Provider values are lexical `FrameLocal` carriers: normal and callback-panic exits destroy them
before census unregister, while a destructor panic is isolated and leaves a restart-visible
blocker rather than producing false zero. The runtime completion hook is a `#[doc(hidden)]`
sibling-crate bridge and never a `fret` facade API. One `FrameCodeCarrier<T>` owns the value and
lease, so completion cannot substitute another payload or `Application`. It does not strongly own
the full runtime, avoiding retained cycles and shutdown from an arbitrary carrier drop. Live-runtime
value destruction, carrier unregister, and owner reaping are separately isolated; a
value-destructor panic keeps the carrier registered, while accounting faults request supervised
restart instead of reporting successful cleanup. Runtime-terminated completion uses only the
original ledger and never claims cleanup after a destructor panic. The original callback panic
remains primary when provider cleanup also fails.

Live-runtime direct carrier cleanup now uses the same no-reap execution unregister and typed
teardown outcome. Handler/Resource batches and shutdown defer owner closure; a single pending Window
handler/source cleanup may reap only after complete carrier release. A `CodeLease` dropped during
Rust unwind unregisters but does not start the owner reaper, and a reaper panic retains its
already-attributed owner instead of poisoning the unrelated carrier that triggered the sweep.
Pending Handler and source declarations now carry the weak runtime identity, ledger registration,
and user value as one transferable carrier. Registry and activation boundaries separate them only at
the immediate consuming operation; abandoned declarations destroy the value before unregistering,
including against the original terminal ledger after runtime teardown. Compound Entity, Resource,
Task, and Entity-Task callback paths now keep owner reaping deferred through callback cleanup,
no-reap unregister the outer execution lease, and arbitrate callback, cleanup, accounting, and final
reaper failures at one boundary. Incomplete Task cleanup skips that final reaper and leaves the Task
carrier fenced for supervised restart.

Every externally retained `WindowUiPublication` now registers one root-owned
`ExternalRegistration` before the product enters the sibling UI store or becomes the Window head.
Its owned diagnostic label contains the exact Window scope and publication ID; ordinary static
carrier labels remain borrowed. Replacement, close, and shutdown unregister only after every UI
field has been destroyed. A typed-state destructor panic, duplicate-unregister/accounting fault, or
non-empty `WindowUiRuntime` abandonment poisons the runtime root, retains a ledger blocker or poison,
requests sticky supervised restart, and continues independent cleanup. The carrier is deliberately
not attributed to Window or placement owners because their preflight teardown would self-block, and
legacy typed state has no honest placement provenance.

`ComponentCx::listener` now produces a publication-owned stateless handler rather than a retained
callback. Runtime membership is exhaustively `WindowRoot | Placement`; both variants share exact
candidate-local site joining, inactive preparation, current-head reachability, stale-binding
rejection, census accounting, and panic-isolated retirement. Typed activation invocation is proven
for root and View-nested `RenderOnce` components. Current publication layout and paint—including
recursive measurement, ManagedSurface/debug-virtual-list state, and post-layout runtime-snapshot
refinement—pointer/keyboard/timer dispatch, accessibility ingress, semantics, command snapshots,
and platform text-input query/edit use one borrowed exact-product phase. Holding the legacy
`ElementRuntime` lease cannot redirect those paths. Same-ID replacement cannot reach retired
paint/action/text state, and bound-model rejection clears only publication-local timers. Published
frame preparation
isolates every stale typed-state destructor, preserves its first panic payload, and fences execution
instead of reporting a healthy frame. Pointer, keyboard, and accessibility typed activation resolve
only the current handler; old semantics requests are rejected after head replacement. Stateless
Window-root handlers receive only the admitting phase's stack-borrowed action-state port. A layout,
paint, dispatch, platform text-input, or stale-state destructor panic records the first exact
Window/publication/phase fault, closes ordinary admission, resumes the original payload, and leaves
authority-driven shutdown available. Paint appends to the caller-owned Scene; actual renderer
submission/presentation remains target-host work in U12/U13/U19. The remaining legacy callback
generation is quarantined U9b deletion debt.

Tooling evidence now follows the same boundary. The authoring and facade harnesses delegate
language semantics to rustc through compact positive and compile-fail crates; they do not parse Rust
source, infer receiver types, or reconstruct call graphs. Frozen source snapshots, source-string
pseudo-proofs, a hand-written brace parser, and the automated GPUI ceremony parser are deleted. The
facade fixture owns the real downstream Fret journeys, while GPUI/cold-author comparison plus a packaged native
startup/restart executable remain open U24a human and external-consumer evaluation. U24b later
freezes the exact release-root closure and proves the final post-deletion package graph before
release authority exists. Obsolete examples/IMUI source snapshots and unowned
one-shot gates are also deleted rather than preserved as historical release policy.

## Open contract gaps

- U8's base lowering unit is complete. The sole View/RenderOnce/IntoElement path,
  primitive/direct-advanced/stateless coexistence, scoped component Resource observation,
  publication products, and compiler-backed vNext root-vocabulary/raw-integration boundaries have
  reproducible evidence. U8a is pending because the current product cannot yet dynamically allocate
  an Entity from `UpdateCx`, return a typed semantic/window outcome from Pressable activation,
  distinguish fixed from keyed dynamic children, express explicit optional/either composition,
  author a managed third-party Extension without runtime plumbing, or share one hidden Application
  lifecycle core that fake ports prove and later Test/native/web adapters consume. U8a follows the
  U9a mandatory safety floor, not conditional all-Window reconstruction, and blocks U14a/U15a;
  existing startup-time preconstruction and name-only facade fixtures do not
  satisfy it. Exact removal of the frozen 0.1 root aliases belongs to U15a. Required-missing Resource
  recovery belongs solely to U9a under R9. Final consumer migration, U24a's packaged ceremony
  judgment, U24b's final native/web AE14 judgment, and old-facade deletion belong to later units.
- U9a is partial. Current publication layout and paint, recursive measurement,
  ManagedSurface/virtual-list state, pointer/keyboard/timer and accessibility dispatch, semantics,
  command snapshots, and platform text-input query/edit use exact borrowed phase authority.
  Stateless action-state mutation, hook state, and bound-model timer cleanup use the same
  current-head boundary. Stale typed-state destructor panic now fails closed
  at the current-head boundary, and external Window publications now block old-epoch zero until complete
  teardown. Replacement requires one exact single-use old-product proof, retires old runtime products,
  and only then exposes new source activation. Paint appends to a caller-owned Scene; host
  submission/presentation remains U12/U13/U19 work rather than an open UI-head authority. The maps
  and legacy `UiTree` action hooks remain U9b deletion debt.
  Every remaining generic state, callback, and frozen Window must block
  old-epoch zero. General value-carrier teardown now has the frame path's no-reap unregister and
  first-fault arbitration, and pending Handler/source declarations now transfer one value-plus-lease
  carrier. Entity, Resource, Task, and Entity-Task compound callback leases now use the same boundary;
  one strong Application/UI lifetime anchor now keeps accounting alive through product retirement.
  A validated complete/incomplete per-publication index and exact Extension-generation carriers now
  distinguish disjoint products from exact blockers. Runtime preparation derives the exact Entity,
  resolved Resource-provider, Handler, and Subscription origins for one publication-bound inventory;
  the UI product completes only after an exhaustive detached-field audit. Sealed production products
  can therefore prove disjointness, while legacy typed/model/global state, static SVG pointers,
  diagnostics callsites and test behavior remain restart-only. An exact retained-UI intersection
  must now return runtime `RestartRequired` before `Closing`; the dedicated reachability gate is still
  missing. The private all-Window participant now validates all managed runtime/UI coordinates before mutation,
  destructively retires the exact subset in stable order, continues cleanup after the first fault,
  and retains only code-free reconstruction data across owner close and graph apply. It accepts only
  the originating reconstruction request. The consuming kernel-ready transition now provides the
  production acknowledgement authority only after complete UI and runtime liveness revalidation. The
  runtime now derives a private admission from each exact reconstruction target, revalidates the
  live transaction/revision/Window/source publication plus draft/render attempt, and admits only
  that attempt to the post-apply Resource graph while ordinary dispatch stays closed. Successful
  preparation yields one owned detached UI/runtime pair with no `Application` borrow; candidates for
  multiple Windows coexist without installing heads or activating sources. Their exact cleanup guard
  owns UI-first rollback through Handler sealing, runtime preparation, and mutation-after retention
  registration. Owner-reap checkpoints after both stages prevent reachability on cleanup failure,
  preserve nested deferrals created by user Drop, and bind `ExtensionClosing` admission to the exact
  reconstruction target. Abort destroys every UI field before the request/receipt removes root and
  Extension carriers plus the product index, then clean-aborts runtime products. Cleanup continues
  through later candidates. Pre-cleanup handle loss or accounting faults remain fail-closed;
  post-cleanup proof loss cannot recreate the blocker and falls back to generic reconstruction
  failure. Runtime-owned first-fault staging survives gate-borrow contention, while shared target
  coordination preserves a later precise UI, carrier, or reaper fault over the generic batch fallback.
  Required-missing current-placement retry now schedules once after an eligible
  direct or committed Extension provider without publishing the failed candidate; unrelated,
  rejected, rebound, detached, and retired cases schedule nothing. The Resource migration substrate
  now proves exact erased take/unchanged-restore, no revision or change publication on capture abort,
  move-only capturing/sealed batches, transaction mismatch rejection, single token consumption, and
  terminal rejection of unconsumed tokens. Staged incoming Resource values and migration codecs are
  counted under the opening owner before pending quiescence, returned intact only after no-reap
  unregister on pre-close rejection, and transferred with the same carriers at commit. The graph
  retains only code-free codec route metadata; owner preflight, scope teardown, uninstall, and
  shutdown remove the executable registry entries through one serialized drop batch. Operational
  `Migrate` now runs departing encode while the old owner is Open, restores exact source and codec
  slots, seals one transaction-bound batch, waits for old-owner zero, decodes into the opening
  counted carrier, and atomically publishes the Resource with the graph. Reversible failures retain
  the installed generation; destructive failure returns no opening state, records code-free decoder
  evidence, and preserves sticky first-fault arbitration. Pending replace/uninstall state, opening
  carriers, close authority, and an independently finite host-visible deadline now live in the
  runtime ledger behind an opaque no-Drop identity. Unbounded owner quiescence cannot disable that
  deadline, and native/web event loops consume it directly. Drop, `mem::forget`, never-poll,
  late-poll teardown unwind, sticky-restart, and runtime-shutdown paths converge on runtime-owned
  cleanup without leaving a Busy slot, while exact owner quiescence remains the first fault. Every
  committed Extension generation now owns a runtime root session. Required executable activation is
  admission-closed behind a ledger-owned finite deadline, exact Task/Subscription generations are
  retained independently of public observation handles and drained by runtime shutdown, and the
  production Extension Subscription path carries only code-free inbox state across turns while its
  callback route remains counted and exactly attributed. The production retained-field/provenance
  inventory now selectively completes the sealed code-free class without weakening known blockers.
  Stable reconstruction placement rebasing now requires one exact source/candidate occurrence and
  Entity match, allocates a fresh placement, and fails focus closed across Entity changes without
  publishing the inactive candidate. The first ordinary-Scroll interaction subset is now
  publication-owned: detached mounting creates the private `Scroll(None)` state slot and classifies
  owner/accessory bindings; the code-free snapshot retains exact provenance, exact axis, and one
  finite non-negative offset. The move-only patch exclusively borrows the complete detached product,
  restores only a matching fresh internal slot, preserves the candidate baseline on rejection,
  permits later geometry to clamp, rebases a unique same-Entity placement, and never writes an
  external/shared handle or VirtualList raw offset. The consuming precommit transition now requires
  every exact target to have both its code-free descriptor and paired inactive candidate; partial
  preparation aborts the whole batch. Exact batch admission reserves every source permit before any activator,
  and one exclusive runtime-store reservation publishes the complete UI-product/head set without a
  mixed Window generation. The published typestate now revalidates each exact committed source,
  consumes a sealed source-bound registration token, registers its managed Subscription, and uses
  the original activator plus reserved permit in stable order while ordinary dispatch remains
  closed. Middle failure makes started sources cancellation-reachable, removes the unstarted tail,
  releases unused permits before one final reaper, preserves precise cleanup faults, returns the
  failing committed publication, and never rolls heads back. After the final reaper, the runtime
  revalidates every committed member and exact active source; a normal gate transition or identity
  mismatch cancels all started sources instead of producing Activated. Complete activation reaches
  a distinct no-proof typestate with its exact-source witness armed; source-free batches need neither
  execution ports nor platform-source lookup. The kernel-ready/no-proof transition validates exact
  runtime/source/barrier and UI-product sets, releases all render-attempt pins under one consuming
  final owner-reap checkpoint, then repeats validation after user Drop. Reaper panic, a nested
  deferral retained by user Drop, UI drift, or source-owner closure fails closed without consuming a
  target. Success retains the sources, barriers, targets, and pending request and exposes no detached
  proof or acknowledgement value. Its consuming production acknowledgement transfers exact
  all-Window identity, affected/preserved finalization pins, source witnesses, and barriers into the
  ledger. The private UI typestate retains its product-store borrow while one runtime call releases
  pins, reaps once, re-enumerates and revalidates the full set, then commits and reopens dispatch.
  This all-Window path is conditional U10b substrate. Ordered focus fallback,
  caret/selection/IME transfer, external/shared Scroll mounted-state isolation, VirtualList anchor
  transfer, renderer/surface presentation, and final epoch coordination no longer block U9a or U8a;
  they remain owned by U14b, U9c, target hosts, and U10b. U9a remains partial only until the explicit
  ordinary-V1 disposition branch, a dedicated mandatory-floor exit audit, and the recovery-before-`Closing`
  reachability test pass. Pending Handler/Subscription values
  move atomically with their original carrier leases and now share the exact sealed draft cleanup
  barrier; this is runtime-enforced ownership rather than a Rust borrow, so forgotten holders still
  rely on the bounded deadline. U8a owns the typed third-party builder, local contribution keys,
  activation slots, child sessions/factories, observation, and per-scope author surface.
- U9b is pending. `WindowElementState.next_state` and `WindowElementState.rendered_state` still
  retain arbitrary typed values and back old state/model APIs across component, domain, app, and
  gallery consumers. Those consumers belong to the U14a/U14b/U16/U21/U22 owner-migration or deletion
  waves. Do not preserve the doctrine behind a counted Entity binding, retained erased container,
  compatibility adapter, or raw ID seam. U9b physically deletes the maps, APIs, type registry,
  generic cache membership, implementation-only tests, and temporary checker after consumer zero.
- Automated source analysis no longer claims authoring safety or ergonomics. U24a still must run
  the packaged cold-author and GPUI comparison, a real native startup/restart executable, the final
  public restart baseline, and the third-party Extension with public artifacts and no-assistance
  external evaluation; the current facade fixture proves compilation only. U24b then closes the
  final native/web ceremony judgment, freezes the exact release roots, and exercises the final
  graph, native restart/conditional in-process disposition, web reload, and R34 matrix.
- The custom retention parser, type graph, policy ledger, mechanism-name sentinels, and synthetic
  Rust-language tests are deleted. The remaining U9b script reports only the exact two known
  `LegacyTypedValue` occurrence budget and must be deleted with the legacy type; it recognizes no
  Rust syntax and does not establish ownership, code-free status, or safety. The aggregate
  legacy-surface gate remains a shrinking migration inventory until U23.
- Public documentation now refuses to teach the frozen 0.1 generation, and both legacy `new`
  implementations plus their embedded templates are absent. U22 must create one compile-checked
  facade, scaffold, rustdoc, and onboarding path atomically; no compatibility layer or placeholder
  command may be added in the meantime.
- Default skills now refuse the removed scaffold and frozen authoring generation. The app-builder
  corpus retains only API-independent design and verification guidance; owner-specific alignment
  skills may read legacy components solely as extraction evidence for U14a/U14b migration.
- Public documentation has one vNext-oriented entry graph. Superseded plans, redundant audits,
  hand-maintained parity ledgers, temporary root plans, and narrative test journals were deleted;
  immutable engineering memory and Git preserve history without placing it in default navigation.
- Registry publication is deliberately unavailable before U17: there is no automated release or
  release-PR workflow and no workflow receives a registry credential. The existing
  `release-plz.toml` describes migration debt; it is not current publication authority.

## Canonical gates

Run the focused gate for the changed owner first, then the following current workstream gates:

```text
python3 .agents/skills/fret_skills.py validate --strict --check-anchors --check-symbols
python3 tools/check_workstream_state.py
python3 tools/check_adr_supersession.py
python3 tools/check_layering.py
python3 tools/check_vnext_topology.py
python3 tools/test_vnext_authoring.py
python3 tools/test_vnext_facade_authoring.py
python3 tools/gate_default_teaching_surfaces.py
python3 tools/test_legacy_surface_policy.py
python3 tools/check_u9_retained_state_debt.py
python3 tools/check_surface_policy.py --compare-ref 7c9c5362d2e275badd59a57f64657204a60c0638
git diff --check
```

The Verification Contract in the authoritative plan decides which native, web, performance,
packaging, and external-consumer gates apply to a closing unit. A skipped required environment is
an open item, not a pass.

## Evidence ownership

- Stable decisions: `docs/adr/0334-*.md` through `docs/adr/0344-*.md`.
- Current implementation alignment: `docs/adr/IMPLEMENTATION_ALIGNMENT.md`.
- Unit ordering and acceptance criteria:
  `docs/plans/2026-07-12-002-refactor-fret-vnext-architecture-plan.md`.
- Mutable execution state: `TODO.md` and this file.
- Historical command output and checkpoint narratives: Git history and immutable Wiki memory.

Do not copy volatile debt counts, digests, package totals, or scanner inventories into
architecture documents. The owning machine-readable policy or command output is the source of
truth.
