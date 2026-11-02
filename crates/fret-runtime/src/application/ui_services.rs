use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use fret_core::{AppWindowId, FrameId, Point, PointerId};

use super::{Application, LegacyGlobalId, UiEpochBlockerCensus};
use crate::drag::{DragKindId, DragSession, DragSessionId};
#[cfg(feature = "legacy-model")]
use crate::model::{ModelHost, ModelId, ModelStore};
use crate::{
    ClipboardToken, CommandId, CommandMeta, CommandRegistry, Effect, ImageUploadToken,
    ShareSheetToken, TickId, TimerToken, WindowCommandEnabledService,
};

/// Temporary U7-U23 ownership for raw typed-state compatibility.
///
/// Globals and Models are not vNext state doctrine. U8/U23 migrate and delete this entire store.
#[derive(Default)]
pub(super) struct LegacyTypedState {
    globals: GlobalStore,
    #[cfg(feature = "legacy-model")]
    models: ModelStore,
}

#[derive(Default)]
struct GlobalStore {
    entries: HashMap<TypeId, GlobalEntry>,
    revisions: HashMap<TypeId, u64>,
    type_names: HashMap<TypeId, &'static str>,
    ids_by_type: HashMap<TypeId, LegacyGlobalId>,
    types_by_id: HashMap<LegacyGlobalId, TypeId>,
    #[cfg(debug_assertions)]
    last_changed_at: HashMap<TypeId, &'static std::panic::Location<'static>>,
    changed: Vec<TypeId>,
    changed_dedup: HashSet<TypeId>,
    pending_sets: HashMap<TypeId, PendingGlobalSet>,
}

struct PendingGlobalSet {
    value: Box<dyn Any>,
    changed_at: &'static std::panic::Location<'static>,
}

enum GlobalEntry {
    Value(Box<dyn Any>),
    Leased,
}

struct GlobalLease<T> {
    value: T,
    persist: bool,
}

#[cfg(not(test))]
fn strict_runtime_enabled() -> bool {
    static STRICT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *STRICT.get_or_init(crate::strict_runtime::strict_runtime_enabled_from_env)
}

#[cfg(test)]
thread_local! {
    static STRICT_RUNTIME_OVERRIDE: std::cell::Cell<Option<bool>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn strict_runtime_enabled() -> bool {
    STRICT_RUNTIME_OVERRIDE
        .with(|cell| cell.get())
        .unwrap_or_else(crate::strict_runtime::strict_runtime_enabled_from_env)
}

#[cfg(test)]
struct StrictRuntimeGuard(Option<bool>);

#[cfg(test)]
fn strict_runtime_for_tests(value: bool) -> StrictRuntimeGuard {
    let previous = STRICT_RUNTIME_OVERRIDE.with(|cell| {
        let previous = cell.get();
        cell.set(Some(value));
        previous
    });
    StrictRuntimeGuard(previous)
}

#[cfg(test)]
impl Drop for StrictRuntimeGuard {
    fn drop(&mut self) {
        STRICT_RUNTIME_OVERRIDE.with(|cell| cell.set(self.0));
    }
}

impl GlobalStore {
    fn id_for_type(&mut self, type_id: TypeId) -> LegacyGlobalId {
        if let Some(id) = self.ids_by_type.get(&type_id).copied() {
            return id;
        }

        let id = LegacyGlobalId::allocate();
        let previous_type = self.ids_by_type.insert(type_id, id);
        let previous_id = self.types_by_id.insert(id, type_id);
        debug_assert!(previous_type.is_none());
        debug_assert!(previous_id.is_none());
        id
    }

    fn id_for<T: Any>(&mut self) -> LegacyGlobalId {
        let type_id = TypeId::of::<T>();
        self.type_names
            .entry(type_id)
            .or_insert(std::any::type_name::<T>());
        self.id_for_type(type_id)
    }

    fn type_id_for_id(&self, id: LegacyGlobalId) -> Option<TypeId> {
        self.types_by_id.get(&id).copied()
    }

    fn set<T: Any>(&mut self, value: T, changed_at: &'static std::panic::Location<'static>) {
        let type_id = TypeId::of::<T>();
        let _ = self.id_for::<T>();
        if matches!(self.entries.get(&type_id), Some(GlobalEntry::Leased)) {
            self.pending_sets.insert(
                type_id,
                PendingGlobalSet {
                    value: Box::new(value),
                    changed_at,
                },
            );
            return;
        }

        self.entries
            .insert(type_id, GlobalEntry::Value(Box::new(value)));
        self.mark_changed(type_id, changed_at);
    }

    fn get<T: Any>(&self) -> Option<&T> {
        match self.entries.get(&TypeId::of::<T>())? {
            GlobalEntry::Value(value) => value.downcast_ref(),
            GlobalEntry::Leased => None,
        }
    }

    fn revision(&self, type_id: TypeId) -> Option<u64> {
        self.revisions.get(&type_id).copied()
    }

    fn type_name(&self, type_id: TypeId) -> Option<&'static str> {
        self.type_names.get(&type_id).copied()
    }

    fn changed_at(&self, type_id: TypeId) -> Option<&'static std::panic::Location<'static>> {
        #[cfg(debug_assertions)]
        {
            self.last_changed_at.get(&type_id).copied()
        }

        #[cfg(not(debug_assertions))]
        {
            let _ = type_id;
            None
        }
    }

    fn type_name_by_id(&self, id: LegacyGlobalId) -> Option<&'static str> {
        self.type_id_for_id(id)
            .and_then(|type_id| self.type_name(type_id))
    }

    fn changed_at_by_id(
        &self,
        id: LegacyGlobalId,
    ) -> Option<&'static std::panic::Location<'static>> {
        self.type_id_for_id(id)
            .and_then(|type_id| self.changed_at(type_id))
    }

    fn take_changed(&mut self) -> Vec<TypeId> {
        self.changed_dedup.clear();
        std::mem::take(&mut self.changed)
    }

    fn begin_lease<T: Any>(&mut self, init: impl FnOnce() -> T) -> GlobalLease<T> {
        let type_id = TypeId::of::<T>();
        let _ = self.id_for::<T>();
        if matches!(self.entries.get(&type_id), Some(GlobalEntry::Leased)) {
            if strict_runtime_enabled() {
                panic!(
                    "global already leased: {} (type_id={type_id:?})",
                    std::any::type_name::<T>()
                );
            }
            return GlobalLease {
                value: init(),
                persist: false,
            };
        }

        let value = match self.entries.remove(&type_id) {
            None => init(),
            Some(GlobalEntry::Value(value)) => match value.downcast::<T>() {
                Ok(value) => *value,
                Err(_) => panic!(
                    "global store invariant violated for {}",
                    std::any::type_name::<T>()
                ),
            },
            Some(GlobalEntry::Leased) => unreachable!("leased globals return before removal"),
        };
        self.entries.insert(type_id, GlobalEntry::Leased);
        GlobalLease {
            value,
            persist: true,
        }
    }

    fn finish_lease<T: Any>(
        &mut self,
        lease: GlobalLease<T>,
        tracked: bool,
        changed_at: &'static std::panic::Location<'static>,
    ) {
        if !lease.persist {
            return;
        }

        let type_id = TypeId::of::<T>();
        let previous = self
            .entries
            .insert(type_id, GlobalEntry::Value(Box::new(lease.value)));
        debug_assert!(matches!(previous, Some(GlobalEntry::Leased)));

        if let Some(pending) = self.pending_sets.remove(&type_id) {
            self.entries
                .insert(type_id, GlobalEntry::Value(pending.value));
            self.mark_changed(type_id, pending.changed_at);
        } else if tracked {
            self.mark_changed(type_id, changed_at);
        }
    }

    fn typed_value_count(&self) -> usize {
        self.entries.len().saturating_add(self.pending_sets.len())
    }

    fn mark_changed(
        &mut self,
        type_id: TypeId,
        changed_at: &'static std::panic::Location<'static>,
    ) {
        #[cfg(debug_assertions)]
        self.last_changed_at.insert(type_id, changed_at);
        let _ = changed_at;
        self.revisions
            .entry(type_id)
            .and_modify(|revision| *revision = revision.saturating_add(1))
            .or_insert(1);
        if self.changed_dedup.insert(type_id) {
            self.changed.push(type_id);
        }
    }
}

pub(super) struct UiClock {
    tick_id: TickId,
    frame_id: FrameId,
    next_timer_token: u64,
    next_clipboard_token: u64,
    next_share_sheet_token: u64,
    next_image_upload_token: u64,
}

impl Default for UiClock {
    fn default() -> Self {
        Self {
            tick_id: TickId::default(),
            frame_id: FrameId::default(),
            next_timer_token: 1,
            next_clipboard_token: 1,
            next_share_sheet_token: 1,
            next_image_upload_token: 1,
        }
    }
}

impl UiClock {
    fn allocate(counter: &mut u64) -> u64 {
        let token = *counter;
        *counter = counter.saturating_add(1);
        token
    }
}

pub(super) struct DragRegistry {
    sessions: HashMap<PointerId, DragSession>,
    next_session_id: u64,
}

impl Default for DragRegistry {
    fn default() -> Self {
        Self {
            sessions: HashMap::new(),
            next_session_id: 1,
        }
    }
}

impl DragRegistry {
    fn next_session_id(&mut self) -> DragSessionId {
        DragSessionId(UiClock::allocate(&mut self.next_session_id))
    }

    fn len(&self) -> usize {
        self.sessions.len()
    }
}

impl Application {
    /// Returns the code-free identity for one temporary legacy global type.
    #[doc(hidden)]
    pub fn legacy_global_id<T: Any>(&mut self) -> LegacyGlobalId {
        self.legacy_typed_state.globals.id_for::<T>()
    }

    /// Resolves a frame-local `TypeId` into its code-free legacy global identity.
    #[doc(hidden)]
    pub fn legacy_global_id_for_type_id(&mut self, type_id: TypeId) -> LegacyGlobalId {
        self.legacy_typed_state.globals.id_for_type(type_id)
    }

    /// Temporary diagnostics metadata for a code-free legacy global identity.
    #[doc(hidden)]
    pub fn legacy_global_type_name(&self, id: LegacyGlobalId) -> Option<&'static str> {
        self.legacy_typed_state.globals.type_name_by_id(id)
    }

    /// Temporary diagnostics metadata for a code-free legacy global identity.
    #[doc(hidden)]
    pub fn legacy_global_changed_at(
        &self,
        id: LegacyGlobalId,
    ) -> Option<&'static std::panic::Location<'static>> {
        self.legacy_typed_state.globals.changed_at_by_id(id)
    }

    /// Temporary TypeId-indexed global compatibility for the U7-U23 migration.
    #[doc(hidden)]
    #[track_caller]
    pub fn set_global<T: Any>(&mut self, value: T) {
        self.legacy_typed_state
            .globals
            .set(value, std::panic::Location::caller());
    }

    /// Temporary TypeId-indexed global compatibility for the U7-U23 migration.
    #[doc(hidden)]
    pub fn global<T: Any>(&self) -> Option<&T> {
        self.legacy_typed_state.globals.get()
    }

    /// Temporary TypeId-indexed global compatibility for the U7-U23 migration.
    #[doc(hidden)]
    pub fn global_revision(&self, type_id: TypeId) -> Option<u64> {
        self.legacy_typed_state.globals.revision(type_id)
    }

    /// Temporary tracked-global invalidation drain for the U7-U23 migration.
    #[doc(hidden)]
    pub fn take_changed_globals(&mut self) -> Vec<TypeId> {
        self.legacy_typed_state.globals.take_changed()
    }

    /// Temporary global diagnostics metadata for the U7-U23 migration.
    #[doc(hidden)]
    pub fn global_type_name(&self, type_id: TypeId) -> Option<&'static str> {
        self.legacy_typed_state.globals.type_name(type_id)
    }

    /// Temporary global diagnostics metadata for the U7-U23 migration.
    #[doc(hidden)]
    pub fn global_changed_at(
        &self,
        type_id: TypeId,
    ) -> Option<&'static std::panic::Location<'static>> {
        self.legacy_typed_state.globals.changed_at(type_id)
    }

    /// Temporary TypeId-indexed global compatibility for the U7-U23 migration.
    #[doc(hidden)]
    #[track_caller]
    pub fn with_global_mut<T: Any, R>(
        &mut self,
        init: impl FnOnce() -> T,
        f: impl FnOnce(&mut T, &mut Self) -> R,
    ) -> R {
        self.with_global_mut_impl(init, f, true, std::panic::Location::caller())
    }

    /// Temporary untracked global compatibility for the U7-U23 migration.
    #[doc(hidden)]
    #[track_caller]
    pub fn with_global_mut_untracked<T: Any, R>(
        &mut self,
        init: impl FnOnce() -> T,
        f: impl FnOnce(&mut T, &mut Self) -> R,
    ) -> R {
        self.with_global_mut_impl(init, f, false, std::panic::Location::caller())
    }

    fn with_global_mut_impl<T: Any, R>(
        &mut self,
        init: impl FnOnce() -> T,
        f: impl FnOnce(&mut T, &mut Self) -> R,
        tracked: bool,
        changed_at: &'static std::panic::Location<'static>,
    ) -> R {
        let mut lease = self.legacy_typed_state.globals.begin_lease(init);
        let result = if cfg!(panic = "unwind") {
            catch_unwind(AssertUnwindSafe(|| f(&mut lease.value, self)))
        } else {
            Ok(f(&mut lease.value, self))
        };
        self.legacy_typed_state
            .globals
            .finish_lease(lease, tracked, changed_at);
        match result {
            Ok(value) => value,
            Err(panic) => resume_unwind(panic),
        }
    }

    /// Temporary Model compatibility for the U7-U8 migration.
    #[cfg(feature = "legacy-model")]
    #[doc(hidden)]
    pub fn models(&self) -> &ModelStore {
        &self.legacy_typed_state.models
    }

    /// Temporary Model compatibility for the U7-U8 migration.
    #[cfg(feature = "legacy-model")]
    #[doc(hidden)]
    pub fn models_mut(&mut self) -> &mut ModelStore {
        &mut self.legacy_typed_state.models
    }

    /// Temporary Model invalidation drain for the U7-U8 migration.
    #[cfg(feature = "legacy-model")]
    #[doc(hidden)]
    pub fn take_changed_models(&mut self) -> Vec<ModelId> {
        self.legacy_typed_state.models.take_changed_models()
    }

    pub fn commands(&self) -> &CommandRegistry {
        &self.commands
    }

    pub fn commands_mut(&mut self) -> &mut CommandRegistry {
        &mut self.commands
    }

    /// Convenience registration retained only while old UI test/support code migrates.
    #[doc(hidden)]
    pub fn register_command(&mut self, id: impl Into<CommandId>, meta: CommandMeta) {
        self.commands.register(id.into(), meta);
    }

    /// Emits one root-origin redraw request into the canonical effect queue.
    #[doc(hidden)]
    pub fn request_redraw(&mut self, window: AppWindowId) {
        self.push_effect(Effect::Redraw(window));
    }

    /// Emits one root-origin effect into the canonical effect queue.
    #[doc(hidden)]
    pub fn push_effect(&mut self, effect: Effect) {
        if let Effect::Command {
            window: Some(window),
            command,
        } = &effect
            && self
                .global::<WindowCommandEnabledService>()
                .is_some_and(|service| service.enabled(*window, command) == Some(false))
        {
            return;
        }

        let _ = self.emit_effect(self.origin(), effect);
    }

    /// Drains raw UI effects and coalesces redraw requests by window.
    #[doc(hidden)]
    pub fn flush_effects(&mut self) -> Vec<Effect> {
        let (originated, rejected) = self.take_effects().into_parts();
        drop(rejected);

        let mut redraw_windows = HashSet::new();
        originated
            .into_iter()
            .filter_map(|originated| match originated.into_payload() {
                Effect::Redraw(window) if !redraw_windows.insert(window) => None,
                effect => Some(effect),
            })
            .collect()
    }

    pub fn tick_id(&self) -> TickId {
        self.ui_clock.tick_id
    }

    pub fn frame_id(&self) -> FrameId {
        self.ui_clock.frame_id
    }

    pub fn set_tick_id(&mut self, tick_id: TickId) {
        self.ui_clock.tick_id = tick_id;
    }

    pub fn set_frame_id(&mut self, frame_id: FrameId) {
        self.ui_clock.frame_id = frame_id;
    }

    /// Convenience helper retained only while old UI tests migrate.
    #[doc(hidden)]
    pub fn advance_frame(&mut self) {
        self.ui_clock.frame_id.0 = self.ui_clock.frame_id.0.saturating_add(1);
    }

    pub fn next_timer_token(&mut self) -> TimerToken {
        TimerToken(UiClock::allocate(&mut self.ui_clock.next_timer_token))
    }

    pub fn next_clipboard_token(&mut self) -> ClipboardToken {
        ClipboardToken(UiClock::allocate(&mut self.ui_clock.next_clipboard_token))
    }

    pub fn next_share_sheet_token(&mut self) -> ShareSheetToken {
        ShareSheetToken(UiClock::allocate(&mut self.ui_clock.next_share_sheet_token))
    }

    pub fn next_image_upload_token(&mut self) -> ImageUploadToken {
        ImageUploadToken(UiClock::allocate(
            &mut self.ui_clock.next_image_upload_token,
        ))
    }

    pub fn drag(&self, pointer_id: PointerId) -> Option<&DragSession> {
        self.drag_registry.sessions.get(&pointer_id)
    }

    pub fn drag_mut(&mut self, pointer_id: PointerId) -> Option<&mut DragSession> {
        self.drag_registry.sessions.get_mut(&pointer_id)
    }

    pub fn end_drag(&mut self, pointer_id: PointerId) -> Option<DragSession> {
        self.drag_registry.sessions.remove(&pointer_id)
    }

    pub fn cancel_drag(&mut self, pointer_id: PointerId) {
        self.drag_registry.sessions.remove(&pointer_id);
    }

    pub fn any_drag_session(&self, predicate: impl FnMut(&DragSession) -> bool) -> bool {
        self.drag_registry.sessions.values().any(predicate)
    }

    pub fn find_drag_pointer_id(
        &self,
        mut predicate: impl FnMut(&DragSession) -> bool,
    ) -> Option<PointerId> {
        self.drag_registry
            .sessions
            .iter()
            .find_map(|(pointer_id, session)| predicate(session).then_some(*pointer_id))
    }

    pub fn cancel_drag_sessions(
        &mut self,
        mut predicate: impl FnMut(&DragSession) -> bool,
    ) -> Vec<PointerId> {
        let pointers = self
            .drag_registry
            .sessions
            .iter()
            .filter_map(|(pointer_id, session)| predicate(session).then_some(*pointer_id))
            .collect::<Vec<_>>();
        for pointer_id in &pointers {
            self.drag_registry.sessions.remove(pointer_id);
        }
        pointers
    }

    pub fn begin_drag_with_kind<T: Any>(
        &mut self,
        pointer_id: PointerId,
        kind: DragKindId,
        source_window: AppWindowId,
        start: Point,
        payload: T,
    ) {
        let session_id = self.drag_registry.next_session_id();
        self.drag_registry.sessions.insert(
            pointer_id,
            DragSession::new(session_id, pointer_id, source_window, kind, start, payload),
        );
    }

    pub fn begin_cross_window_drag_with_kind<T: Any>(
        &mut self,
        pointer_id: PointerId,
        kind: DragKindId,
        source_window: AppWindowId,
        start: Point,
        payload: T,
    ) {
        let session_id = self.drag_registry.next_session_id();
        self.drag_registry.sessions.insert(
            pointer_id,
            DragSession::new_cross_window(
                session_id,
                pointer_id,
                source_window,
                kind,
                start,
                payload,
            ),
        );
    }

    /// Counts state that must be absent before a code epoch can advance.
    ///
    /// Globals/models are legacy compatibility state. Drag sessions are a durable mechanism, but
    /// U7 conservatively blocks on their unowned typed payloads until U9 can attribute each payload
    /// to the complete handler/view owner in the canonical carrier ledger.
    #[doc(hidden)]
    pub fn ui_epoch_blocker_census(&self) -> UiEpochBlockerCensus {
        #[cfg(feature = "legacy-model")]
        let model_count = self.legacy_typed_state.models.legacy_entry_count();
        #[cfg(not(feature = "legacy-model"))]
        let model_count = 0;
        UiEpochBlockerCensus::new(
            self.legacy_typed_state.globals.typed_value_count(),
            model_count,
            self.drag_registry.len(),
        )
    }
}

// U8 removes the public Model authoring path. Until then this thin adapter lets existing Model
// handles use the concrete Application-owned store without introducing another host abstraction.
#[cfg(feature = "legacy-model")]
impl ModelHost for Application {
    fn models(&self) -> &ModelStore {
        Application::models(self)
    }

    fn models_mut(&mut self) -> &mut ModelStore {
        Application::models_mut(self)
    }
}

// U8/U21 remove the legacy inbox/model surface. Until then inbox drainers target the concrete
// application owner through this narrow execution contract.
impl crate::InboxDrainHost for Application {
    fn request_redraw(&mut self, window: AppWindowId) {
        Application::request_redraw(self, window);
    }

    fn push_effect(&mut self, effect: Effect) {
        Application::push_effect(self, effect);
    }

    #[cfg(feature = "legacy-model")]
    fn models_mut(&mut self) -> &mut ModelStore {
        Application::models_mut(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
    struct Counter(u32);

    #[test]
    fn legacy_global_identity_is_stable_distinct_and_resolves_owner_metadata() {
        let mut app = Application::new();

        let counter = app.legacy_global_id::<Counter>();
        let same_counter = app.legacy_global_id_for_type_id(TypeId::of::<Counter>());
        let other = app.legacy_global_id::<u32>();

        assert_eq!(counter, same_counter);
        assert_ne!(counter, other);

        let mut replacement = Application::new();
        assert_ne!(replacement.legacy_global_id::<Counter>(), counter);

        assert_eq!(
            app.legacy_global_type_name(counter),
            Some(std::any::type_name::<Counter>())
        );

        app.set_global(7_u64);
        let written_first = app.legacy_global_id::<u64>();
        assert_ne!(written_first, counter);
        assert_ne!(written_first, other);

        app.set_global(Counter(1));
        assert_eq!(app.legacy_global_id::<Counter>(), counter);
        assert!(app.legacy_global_changed_at(counter).is_some());
    }

    #[test]
    fn non_strict_nested_global_lease_is_temporary_and_tracks_only_outer_mutation() {
        let _strict = strict_runtime_for_tests(false);
        let mut app = Application::new();
        let counter_type = TypeId::of::<Counter>();

        let nested = app.with_global_mut(Counter::default, |counter, app| {
            counter.0 = 1;
            app.with_global_mut(Counter::default, |nested, _app| {
                nested.0 = 999;
                nested.0
            })
        });

        assert_eq!(nested, 999);
        assert_eq!(app.global::<Counter>(), Some(&Counter(1)));
        assert_eq!(app.global_revision(counter_type), Some(1));
        assert_eq!(app.take_changed_globals(), vec![counter_type]);
    }

    #[test]
    fn strict_nested_global_lease_panics_and_restores_the_outer_lease() {
        let _strict = strict_runtime_for_tests(true);
        let mut app = Application::new();
        let counter_type = TypeId::of::<Counter>();

        let panicked = catch_unwind(AssertUnwindSafe(|| {
            app.with_global_mut(Counter::default, |counter, app| {
                counter.0 = 7;
                app.with_global_mut(Counter::default, |_nested, _app| {});
            });
        }))
        .is_err();

        assert!(panicked, "strict mode must reject a nested lease");
        assert_eq!(app.global::<Counter>(), Some(&Counter(7)));
        assert_eq!(app.global_revision(counter_type), Some(1));
        assert_eq!(app.take_changed_globals(), vec![counter_type]);

        app.with_global_mut(Counter::default, |counter, _app| counter.0 += 1);
        assert_eq!(app.global::<Counter>(), Some(&Counter(8)));
        assert_eq!(app.global_revision(counter_type), Some(2));
    }

    #[test]
    fn application_routes_the_narrow_inbox_drain_contract() {
        let mut app = Application::new();
        let window = AppWindowId::default();

        {
            let host: &mut dyn crate::InboxDrainHost = &mut app;
            host.request_redraw(window);
            host.push_effect(Effect::QuitApp);
            #[cfg(feature = "legacy-model")]
            let _ = host.models_mut();
        }

        assert_eq!(
            app.flush_effects(),
            vec![Effect::Redraw(window), Effect::QuitApp]
        );
    }

    #[test]
    fn push_effect_drops_window_scoped_command_when_disabled() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let command = CommandId::from("app.preferences");

        app.with_global_mut(WindowCommandEnabledService::default, |service, _app| {
            service.set_enabled(window, command.clone(), false);
        });
        app.push_effect(Effect::Command {
            window: Some(window),
            command: command.clone(),
        });

        assert!(
            !app.flush_effects().iter().any(|effect| {
                matches!(
                    effect,
                    Effect::Command {
                        window: Some(effect_window),
                        command: effect_command,
                    } if *effect_window == window && effect_command == &command
                )
            }),
            "disabled window-scoped commands must be dropped at the application boundary"
        );
    }

    #[test]
    fn push_effect_keeps_global_command_when_window_override_is_disabled() {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let command = CommandId::from("app.preferences");

        app.with_global_mut(WindowCommandEnabledService::default, |service, _app| {
            service.set_enabled(window, command.clone(), false);
        });
        app.push_effect(Effect::Command {
            window: None,
            command: command.clone(),
        });

        assert!(
            app.flush_effects().iter().any(|effect| {
                matches!(
                    effect,
                    Effect::Command {
                        window: None,
                        command: effect_command,
                    } if effect_command == &command
                )
            }),
            "window-scoped overrides must not suppress global commands"
        );
    }
}
