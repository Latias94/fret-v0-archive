use std::any::Any;
use std::sync::Arc;

use fret_core::{AppWindowId, Rect};
use fret_runtime::entity::{EntityError, WeakEntity};
use fret_runtime::resource::{ResourceError, ScopeId};
use fret_runtime::{
    Application, Entity, PlatformTextInputQuery, PlatformTextInputQueryResult, Resource, UpdateCx,
    Utf16Range,
};

use super::{ActionCx, mark_notify_requested};

pub type OnTextInputRegionTextInput =
    Arc<dyn for<'a> Fn(&mut ActionCx<'a>, &str) -> bool + 'static>;

pub type OnTextInputRegionIme =
    Arc<dyn for<'a> Fn(&mut ActionCx<'a>, &fret_core::ImeEvent) -> bool + 'static>;

pub type OnTextInputRegionClipboardReadText =
    Arc<dyn for<'a> Fn(&mut ActionCx<'a>, fret_core::ClipboardToken, &str) -> bool + 'static>;

pub type OnTextInputRegionClipboardReadFailed = Arc<
    dyn for<'a> Fn(
            &mut ActionCx<'a>,
            fret_core::ClipboardToken,
            &fret_core::ClipboardAccessError,
        ) -> bool
        + 'static,
>;

pub type OnTextInputRegionSetSelection =
    Arc<dyn for<'a> Fn(&mut ActionCx<'a>, u32, u32) -> bool + 'static>;

/// Read-only capabilities for platform text and geometry queries.
///
/// This context deliberately has no mutation, notification, request, platform-service, or raw
/// application escape hatch. Query handlers return their typed answer directly.
pub struct TextInputQueryCx<'a> {
    app: &'a Application,
    window: AppWindowId,
    target: crate::GlobalElementId,
    node: fret_core::NodeId,
    bounds: Rect,
    scale_factor: f32,
    props: &'a crate::element::TextInputRegionProps,
}

impl<'a> TextInputQueryCx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        app: &'a Application,
        window: AppWindowId,
        target: crate::GlobalElementId,
        node: fret_core::NodeId,
        bounds: Rect,
        scale_factor: f32,
        props: &'a crate::element::TextInputRegionProps,
    ) -> Self {
        Self {
            app,
            window,
            target,
            node,
            bounds,
            scale_factor,
            props,
        }
    }

    pub fn window(&self) -> AppWindowId {
        self.window
    }

    pub fn target(&self) -> crate::GlobalElementId {
        self.target
    }

    pub fn node(&self) -> fret_core::NodeId {
        self.node
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    pub fn props(&self) -> &crate::element::TextInputRegionProps {
        self.props
    }

    pub fn read_entity<T: Any, R>(
        &self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, EntityError> {
        entity.read(self.app, read)
    }

    pub fn read_weak_entity<T: Any, R>(
        &self,
        entity: &WeakEntity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, EntityError> {
        let Some(entity) = entity.upgrade() else {
            return Ok(None);
        };
        entity.read(self.app, read).map(Some)
    }

    pub fn read_resource<T: 'static, R>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, ResourceError> {
        self.app.read_resource(scope, resource, read)
    }

    pub fn read_optional_resource<T: 'static, R>(
        &self,
        scope: ScopeId,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, ResourceError> {
        self.app.read_optional_resource(scope, resource, read)
    }
}

/// Mutation capabilities for one already-validated platform text edit.
///
/// Edit handlers may enter checked Entity transactions and request only the notification/redraw
/// work needed to publish their edit. They cannot access Model state, raw effects, platform
/// services, focus, drag, or the general action context.
struct TextInputEditRuntime<'a> {
    app: &'a mut Application,
}

pub struct TextInputEditCx<'a> {
    runtime: TextInputEditRuntime<'a>,
    window: AppWindowId,
    target: crate::GlobalElementId,
    bounds: Rect,
    scale_factor: f32,
    props: &'a crate::element::TextInputRegionProps,
    notify_requested: bool,
    notify_requested_location: Option<crate::widget::UiSourceLocation>,
    redraw_requested: bool,
}

impl<'a> TextInputEditCx<'a> {
    pub(crate) fn new(
        app: &'a mut Application,
        window: AppWindowId,
        target: crate::GlobalElementId,
        bounds: Rect,
        scale_factor: f32,
        props: &'a crate::element::TextInputRegionProps,
    ) -> Self {
        Self {
            runtime: TextInputEditRuntime { app },
            window,
            target,
            bounds,
            scale_factor,
            props,
            notify_requested: false,
            notify_requested_location: None,
            redraw_requested: false,
        }
    }

    pub fn window(&self) -> AppWindowId {
        self.window
    }

    pub fn target(&self) -> crate::GlobalElementId {
        self.target
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    pub fn props(&self) -> &crate::element::TextInputRegionProps {
        self.props
    }

    pub fn read_entity<T: Any, R>(
        &self,
        entity: &Entity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, EntityError> {
        entity.read(self.runtime.app, read)
    }

    pub fn read_weak_entity<T: Any, R>(
        &self,
        entity: &WeakEntity<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, EntityError> {
        let Some(entity) = entity.upgrade() else {
            return Ok(None);
        };
        entity.read(self.runtime.app, read).map(Some)
    }

    pub fn update_entity<T: Any, R>(
        &mut self,
        entity: &Entity<T>,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<R, EntityError> {
        entity.update(self.runtime.app, update)
    }

    pub fn update_weak_entity<T: Any, R>(
        &mut self,
        entity: &WeakEntity<T>,
        update: impl FnOnce(&mut T, &mut UpdateCx<'_, T>) -> R,
    ) -> Result<Option<R>, EntityError> {
        let Some(entity) = entity.upgrade() else {
            return Ok(None);
        };
        entity.update(self.runtime.app, update).map(Some)
    }

    #[track_caller]
    pub fn notify(&mut self) {
        mark_notify_requested(
            Some(&mut self.notify_requested),
            Some(&mut self.notify_requested_location),
        );
    }

    pub fn request_redraw(&mut self) {
        self.redraw_requested = true;
    }

    pub(crate) fn finish(self) -> TextInputEditRequests {
        TextInputEditRequests {
            notify_requested: self.notify_requested,
            notify_requested_location: self.notify_requested_location,
            redraw_requested: self.redraw_requested,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct TextInputEditRequests {
    pub(crate) notify_requested: bool,
    pub(crate) notify_requested_location: Option<crate::widget::UiSourceLocation>,
    pub(crate) redraw_requested: bool,
}

pub type OnTextInputRegionPlatformTextInputQuery = Arc<
    dyn for<'a> Fn(
            &TextInputQueryCx<'a>,
            &PlatformTextInputQuery,
        ) -> Option<PlatformTextInputQueryResult>
        + 'static,
>;

pub type OnTextInputRegionPlatformTextInputReplaceTextInRangeUtf16 =
    Arc<dyn for<'a> Fn(&mut TextInputEditCx<'a>, Utf16Range, &str) -> bool + 'static>;

pub type OnTextInputRegionPlatformTextInputReplaceAndMarkTextInRangeUtf16 = Arc<
    dyn for<'a> Fn(
            &mut TextInputEditCx<'a>,
            Utf16Range,
            &str,
            Option<Utf16Range>,
            Option<Utf16Range>,
        ) -> bool
        + 'static,
>;

#[derive(Default)]
pub(crate) struct TextInputRegionActionHooks {
    pub on_text_input: Option<OnTextInputRegionTextInput>,
    pub on_ime: Option<OnTextInputRegionIme>,
    pub on_clipboard_read_text: Option<OnTextInputRegionClipboardReadText>,
    pub on_clipboard_read_failed: Option<OnTextInputRegionClipboardReadFailed>,
    pub on_set_selection: Option<OnTextInputRegionSetSelection>,
    pub on_platform_text_input_query: Option<OnTextInputRegionPlatformTextInputQuery>,
    pub on_platform_text_input_replace_text_in_range_utf16:
        Option<OnTextInputRegionPlatformTextInputReplaceTextInRangeUtf16>,
    pub on_platform_text_input_replace_and_mark_text_in_range_utf16:
        Option<OnTextInputRegionPlatformTextInputReplaceAndMarkTextInRangeUtf16>,
}
