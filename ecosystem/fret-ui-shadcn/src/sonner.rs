use std::sync::Arc;
use std::time::Duration;

use fret_core::AppWindowId;
use fret_core::Px;
use fret_icons::IconId;
use fret_runtime::{Application, CommandId, Model};
use fret_ui::ElementContext;
use fret_ui::action::ActionCx;
use fret_ui::element::{AnyElement, LayoutStyle, Length, SpacerProps};
use fret_ui_kit::{OverlayController, OverlayRequest, ToastStore};

pub use fret_ui_kit::{
    ToastAction, ToastIconOverride, ToastIconOverrides, ToastId, ToastOffset, ToastPosition,
    ToastRequest, ToastSwipeDirection, ToastSwipeDirections, ToastVariant,
};

#[derive(Debug, Clone)]
pub struct Toaster {
    id: Option<Arc<str>>,
    position: ToastPosition,
    margin: Option<Px>,
    offset: Option<ToastOffset>,
    mobile_offset: Option<ToastOffset>,
    gap: Option<Px>,
    toast_min_width: Option<Px>,
    toast_max_width: Option<Px>,
    max_toasts: Option<usize>,
    visible_toasts: Option<usize>,
    expand_by_default: bool,
    rich_colors: bool,
    invert: bool,
    duration: Option<Duration>,
    close_button: bool,
    container_aria_label: Option<Arc<str>>,
    custom_aria_label: Option<Arc<str>>,
    close_button_aria_label: Option<Arc<str>>,
    icons: ToastIconOverrides,
    swipe_directions: Option<ToastSwipeDirections>,
}

#[derive(Debug, Default)]
struct ToasterConfigState {
    max_toasts: Option<usize>,
    toaster_id: Option<Arc<str>>,
    duration: Option<Duration>,
    close_duration: Option<Duration>,
    swipe_directions: Option<ToastSwipeDirections>,
}

impl Default for Toaster {
    fn default() -> Self {
        Self {
            id: None,
            // shadcn/ui v4 app layout mounts Sonner's `<Toaster position="top-center" />`.
            // Keep the default aligned with that "golden" baseline.
            position: ToastPosition::TopCenter,
            // Sonner defaults (sonner@2.x):
            // - offset: 24px (non-mobile)
            // - mobileOffset: 16px
            // - gap: 14px
            // - width: 356px
            margin: Some(Px(24.0)),
            offset: None,
            mobile_offset: Some(ToastOffset::all(Px(16.0))),
            gap: Some(Px(14.0)),
            toast_min_width: Some(Px(356.0)),
            toast_max_width: Some(Px(356.0)),
            // Sonner does not enforce a max toast count; it only collapses the viewport via
            // `visibleToasts`. Keep the default unlimited and let apps opt into eviction if
            // desired.
            max_toasts: None,
            visible_toasts: Some(fret_ui_kit::DEFAULT_VISIBLE_TOASTS),
            expand_by_default: false,
            rich_colors: false,
            invert: false,
            duration: None,
            // Sonner's close button is opt-in (`closeButton`) and shadcn/ui does not enable it in
            // the v4 app layout baseline.
            close_button: false,
            // Sonner defaults to `containerAriaLabel = 'Notifications'`.
            container_aria_label: Some(Arc::from("Notifications")),
            custom_aria_label: None,
            close_button_aria_label: Some(Arc::from("Close toast")),
            icons: shadcn_lucide_icon_overrides(),
            swipe_directions: None,
        }
    }
}

fn shadcn_lucide_icon_overrides() -> ToastIconOverrides {
    let mut icons = ToastIconOverrides::default();
    icons.close_button = Some(ToastIconOverride::icon(IconId::new_static("lucide.x")));
    icons.success = Some(ToastIconOverride::icon(IconId::new_static(
        "lucide.circle-check",
    )));
    icons.info = Some(ToastIconOverride::icon(IconId::new_static("lucide.info")));
    icons.warning = Some(ToastIconOverride::icon(IconId::new_static(
        "lucide.triangle-alert",
    )));
    icons.error = Some(ToastIconOverride::icon(IconId::new_static(
        "lucide.octagon-x",
    )));
    icons
}

impl Toaster {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn id(mut self, id: impl Into<Arc<str>>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn position(mut self, position: ToastPosition) -> Self {
        self.position = position;
        self
    }

    pub fn margin(mut self, margin: Px) -> Self {
        self.margin = Some(margin);
        self
    }

    pub fn offset(mut self, offset: ToastOffset) -> Self {
        self.offset = Some(offset);
        self
    }

    pub fn mobile_offset(mut self, offset: ToastOffset) -> Self {
        self.mobile_offset = Some(offset);
        self
    }

    pub fn gap(mut self, gap: Px) -> Self {
        self.gap = Some(gap);
        self
    }

    pub fn toast_min_width(mut self, width: Px) -> Self {
        self.toast_min_width = Some(width);
        self
    }

    pub fn toast_max_width(mut self, width: Px) -> Self {
        self.toast_max_width = Some(width);
        self
    }

    pub fn max_toasts(mut self, max_toasts: usize) -> Self {
        self.max_toasts = Some(max_toasts.max(1));
        self
    }

    pub fn unlimited(mut self) -> Self {
        self.max_toasts = None;
        self
    }

    pub fn visible_toasts(mut self, visible_toasts: usize) -> Self {
        self.visible_toasts = Some(visible_toasts.max(1));
        self
    }

    pub fn expand_by_default(mut self, expand: bool) -> Self {
        self.expand_by_default = expand;
        self
    }

    pub fn rich_colors(mut self, rich_colors: bool) -> Self {
        self.rich_colors = rich_colors;
        self
    }

    pub fn invert(mut self, invert: bool) -> Self {
        self.invert = invert;
        self
    }

    /// Sets the default toast lifetime for this toaster (Sonner: `duration`).
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(duration);
        self
    }

    pub fn duration_opt(mut self, duration: Option<Duration>) -> Self {
        self.duration = duration;
        self
    }

    pub fn close_button(mut self, close_button: bool) -> Self {
        self.close_button = close_button;
        self
    }

    pub fn container_aria_label(mut self, label: impl Into<Arc<str>>) -> Self {
        self.container_aria_label = Some(label.into());
        self
    }

    pub fn container_aria_label_opt(mut self, label: Option<Arc<str>>) -> Self {
        self.container_aria_label = label;
        self
    }

    pub fn custom_aria_label(mut self, label: impl Into<Arc<str>>) -> Self {
        self.custom_aria_label = Some(label.into());
        self
    }

    pub fn custom_aria_label_opt(mut self, label: Option<Arc<str>>) -> Self {
        self.custom_aria_label = label;
        self
    }

    pub fn close_button_aria_label(mut self, label: impl Into<Arc<str>>) -> Self {
        self.close_button_aria_label = Some(label.into());
        self
    }

    pub fn close_button_aria_label_opt(mut self, label: Option<Arc<str>>) -> Self {
        self.close_button_aria_label = label;
        self
    }

    pub fn icons(mut self, icons: ToastIconOverrides) -> Self {
        self.icons = icons;
        self
    }

    /// Overrides the allowed swipe-to-dismiss directions (Sonner: `swipeDirections`).
    pub fn swipe_directions(mut self, dirs: &[ToastSwipeDirection]) -> Self {
        self.swipe_directions = Some(ToastSwipeDirections::from_slice(dirs));
        self
    }

    pub fn swipe_directions_opt(mut self, dirs: Option<ToastSwipeDirections>) -> Self {
        self.swipe_directions = dirs;
        self
    }

    /// Applies the shadcn/ui v4 Sonner icon set (Lucide) to match the web recipes.
    pub fn shadcn_lucide_icons(mut self) -> Self {
        self.icons = shadcn_lucide_icon_overrides();
        self
    }

    #[track_caller]
    pub fn into_element(self, cx: &mut ElementContext<'_>) -> AnyElement {
        cx.scope(|cx| {
            let id = cx.root_id();
            let store = OverlayController::toast_store(&mut *cx.app);
            let close_duration =
                fret_ui_kit::declarative::toast_motion::shadcn_toast_exit_duration_opt(cx)
                    .unwrap_or(
                        fret_ui_kit::declarative::toast_motion::DEFAULT_SHADCN_TOAST_EXIT_DURATION,
                    );
            let (
                max_toasts_changed,
                duration_changed,
                prev_toaster_id,
                close_duration_changed,
                swipe_changed,
            ) = cx.slot_state(ToasterConfigState::default, |st| {
                let max_toasts_changed = st.max_toasts != self.max_toasts;
                let duration_changed =
                    st.toaster_id.as_ref() != self.id.as_ref() || st.duration != self.duration;
                let close_duration_changed = st.close_duration != Some(close_duration);
                let swipe_changed = st.swipe_directions != self.swipe_directions;
                let prev_toaster_id = st.toaster_id.clone();

                if max_toasts_changed {
                    st.max_toasts = self.max_toasts;
                }
                if duration_changed {
                    st.toaster_id = self.id.clone();
                    st.duration = self.duration;
                }
                if close_duration_changed {
                    st.close_duration = Some(close_duration);
                }
                if swipe_changed {
                    st.swipe_directions = self.swipe_directions;
                }

                (
                    max_toasts_changed,
                    duration_changed,
                    prev_toaster_id,
                    close_duration_changed,
                    swipe_changed,
                )
            });

            if max_toasts_changed {
                let _ = cx.app.models_mut().update(&store, |st| {
                    st.set_window_max_toasts(cx.window, self.max_toasts)
                });
            }
            if duration_changed {
                // Clear the previous default duration (if any) and set the new one.
                let _ = cx.app.models_mut().update(&store, |st| {
                    st.set_window_default_duration(cx.window, prev_toaster_id.clone(), None)
                });
                let _ = cx.app.models_mut().update(&store, |st| {
                    st.set_window_default_duration(cx.window, self.id.clone(), self.duration)
                });
            }
            if close_duration_changed {
                let _ = cx.app.models_mut().update(&store, |st| {
                    st.set_window_close_duration(cx.window, close_duration)
                });
            }
            if swipe_changed {
                let _ = cx.app.models_mut().update(&store, |st| {
                    st.set_toaster_swipe_directions(cx.window, id, self.swipe_directions)
                });
            }

            let mut style = fret_ui_kit::ToastLayerStyle::default();
            style.show_close_button = self.close_button;
            style.close_button_aria_label = self.close_button_aria_label.clone();
            style.icons = self.icons.clone();
            let theme = fret_ui::Theme::global(&*cx.app);
            style.container_radius = Some(theme.metric_token("metric.radius.lg"));

            let mut request = OverlayRequest::toast_layer(id, store.id())
                .toast_position(self.position)
                .toast_style(style)
                .toast_expand_by_default(self.expand_by_default)
                .toast_rich_colors(self.rich_colors)
                .toast_invert(self.invert)
                .toast_container_aria_label_opt(self.container_aria_label.clone())
                .toast_custom_aria_label_opt(self.custom_aria_label.clone());
            if let Some(offset) = self.offset {
                request = request.toast_offset(offset);
            }
            if let Some(offset) = self.mobile_offset {
                request = request.toast_mobile_offset(offset);
            }
            if let Some(toaster_id) = self.id.clone() {
                request = request.toast_toaster_id(toaster_id);
            }
            if let Some(visible) = self.visible_toasts {
                request = request.toast_visible_toasts(visible);
            }
            if let Some(margin) = self.margin {
                request = request.toast_margin(margin);
            }
            if let Some(gap) = self.gap {
                request = request.toast_gap(gap);
            }
            if let Some(width) = self.toast_min_width {
                request = request.toast_min_width(width);
            }
            if let Some(width) = self.toast_max_width {
                request = request.toast_max_width(width);
            }
            OverlayController::request(cx, request);

            // This element exists to drive overlay requests; it must not affect layout.
            let mut layout = LayoutStyle::default();
            layout.size.width = Length::Px(Px(0.0));
            layout.size.height = Length::Px(Px(0.0));
            layout.flex.grow = 0.0;
            layout.flex.shrink = 0.0;
            layout.flex.basis = Length::Px(Px(0.0));
            cx.spacer(SpacerProps {
                layout,
                min: Px(0.0),
            })
        })
    }
}

#[derive(Clone)]
pub struct Sonner {
    store: Model<ToastStore>,
}

#[derive(Debug, Default, Clone)]
pub struct ToastMessageOptions {
    pub description: Option<Arc<str>>,
    pub action: Option<ToastAction>,
    pub cancel: Option<ToastAction>,
    pub icon: Option<ToastIconOverride>,
    /// `None` means "use the default toast duration".
    /// `Some(None)` means "pinned" (no auto-close timer).
    pub duration: Option<Option<Duration>>,
    pub dismissible: Option<bool>,
}

impl ToastMessageOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn description(mut self, description: impl Into<Arc<str>>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn action(mut self, label: impl Into<Arc<str>>, command: impl Into<CommandId>) -> Self {
        self.action = Some(ToastAction::new(label, command));
        self
    }

    /// Preferred action-first spelling for the toast primary action.
    ///
    /// v1 compatibility: `ActionId` is `CommandId`-compatible (ADR 0307), so this lowers through
    /// the existing toast command pipeline.
    pub fn action_id(
        self,
        label: impl Into<Arc<str>>,
        action: impl Into<fret_runtime::ActionId>,
    ) -> Self {
        self.action(label, action.into())
    }

    pub fn action_command(self, label: impl Into<Arc<str>>, command: impl Into<CommandId>) -> Self {
        self.action(label, command)
    }

    pub fn action_with(mut self, action: ToastAction) -> Self {
        self.action = Some(action);
        self
    }

    pub fn cancel(mut self, label: impl Into<Arc<str>>, command: impl Into<CommandId>) -> Self {
        self.cancel = Some(ToastAction::new(label, command));
        self
    }

    /// Preferred action-first spelling for the toast cancel action.
    ///
    /// v1 compatibility: `ActionId` is `CommandId`-compatible (ADR 0307), so this lowers through
    /// the existing toast command pipeline.
    pub fn cancel_id(
        self,
        label: impl Into<Arc<str>>,
        action: impl Into<fret_runtime::ActionId>,
    ) -> Self {
        self.cancel(label, action.into())
    }

    pub fn cancel_command(self, label: impl Into<Arc<str>>, command: impl Into<CommandId>) -> Self {
        self.cancel(label, command)
    }

    pub fn cancel_with(mut self, cancel: ToastAction) -> Self {
        self.cancel = Some(cancel);
        self
    }

    pub fn icon(mut self, icon: ToastIconOverride) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn no_icon(mut self) -> Self {
        self.icon = Some(ToastIconOverride::Hidden);
        self
    }

    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(Some(duration));
        self
    }

    pub fn pinned(mut self) -> Self {
        self.duration = Some(None);
        self
    }

    pub fn dismissible(mut self, dismissible: bool) -> Self {
        self.dismissible = Some(dismissible);
        self
    }
}

impl std::fmt::Debug for Sonner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("Sonner");
        debug.field("store", &"<model>");
        debug.finish()
    }
}

impl Sonner {
    pub fn global(app: &mut fret_runtime::Application) -> Self {
        Self {
            store: OverlayController::toast_store(app),
        }
    }

    /// Dispatches a toast request.
    ///
    /// Note: this is an upsert. If `request.id` is set and still refers to an open toast, the
    /// existing toast is updated (useful for `Loading -> Success/Error` flows).
    pub fn toast(
        &self,
        app: &mut Application,
        window: AppWindowId,
        request: ToastRequest,
    ) -> ToastId {
        OverlayController::show_toast(app, self.store.clone(), window, request)
    }

    /// A convenience helper matching the "message-style" `sonner` surface:
    /// `toast("title", { description, action, cancel, ... })`.
    pub fn toast_message(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast(
            app,
            window,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Default),
                options,
            ),
        )
    }

    pub fn toast_message_update(
        &self,
        app: &mut Application,
        window: AppWindowId,
        id: ToastId,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast_update(
            app,
            window,
            id,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Default),
                options,
            ),
        )
    }

    pub fn toast_success_message(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast(
            app,
            window,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Success),
                options,
            ),
        )
    }

    pub fn toast_error_message(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast(
            app,
            window,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Error),
                options,
            ),
        )
    }

    pub fn toast_info_message(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast(
            app,
            window,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Info),
                options,
            ),
        )
    }

    pub fn toast_warning_message(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast(
            app,
            window,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Warning),
                options,
            ),
        )
    }

    pub fn toast_loading_message(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast(
            app,
            window,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Loading),
                options,
            ),
        )
    }

    /// Updates an existing toast by id (or creates a new one if the id is no longer valid).
    pub fn toast_update(
        &self,
        app: &mut Application,
        window: AppWindowId,
        id: ToastId,
        request: ToastRequest,
    ) -> ToastId {
        self.toast(app, window, request.id(id))
    }

    pub fn toast_loading(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<std::sync::Arc<str>>,
    ) -> ToastId {
        self.toast(
            app,
            window,
            ToastRequest::new(title).variant(ToastVariant::Loading),
        )
    }

    pub fn toast_loading_update(
        &self,
        app: &mut Application,
        window: AppWindowId,
        id: ToastId,
        title: impl Into<std::sync::Arc<str>>,
    ) -> ToastId {
        self.toast_update(
            app,
            window,
            id,
            ToastRequest::new(title).variant(ToastVariant::Loading),
        )
    }

    pub fn toast_success(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<std::sync::Arc<str>>,
    ) -> ToastId {
        self.toast(
            app,
            window,
            ToastRequest::new(title).variant(ToastVariant::Success),
        )
    }

    pub fn toast_success_update(
        &self,
        app: &mut Application,
        window: AppWindowId,
        id: ToastId,
        title: impl Into<std::sync::Arc<str>>,
    ) -> ToastId {
        self.toast_update(
            app,
            window,
            id,
            ToastRequest::new(title).variant(ToastVariant::Success),
        )
    }

    pub fn toast_error(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<std::sync::Arc<str>>,
    ) -> ToastId {
        self.toast(
            app,
            window,
            ToastRequest::new(title).variant(ToastVariant::Error),
        )
    }

    pub fn toast_error_update(
        &self,
        app: &mut Application,
        window: AppWindowId,
        id: ToastId,
        title: impl Into<std::sync::Arc<str>>,
    ) -> ToastId {
        self.toast_update(
            app,
            window,
            id,
            ToastRequest::new(title).variant(ToastVariant::Error),
        )
    }

    pub fn toast_info(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<std::sync::Arc<str>>,
    ) -> ToastId {
        self.toast(
            app,
            window,
            ToastRequest::new(title).variant(ToastVariant::Info),
        )
    }

    pub fn toast_info_update(
        &self,
        app: &mut Application,
        window: AppWindowId,
        id: ToastId,
        title: impl Into<std::sync::Arc<str>>,
    ) -> ToastId {
        self.toast_update(
            app,
            window,
            id,
            ToastRequest::new(title).variant(ToastVariant::Info),
        )
    }

    pub fn toast_warning(
        &self,
        app: &mut Application,
        window: AppWindowId,
        title: impl Into<std::sync::Arc<str>>,
    ) -> ToastId {
        self.toast(
            app,
            window,
            ToastRequest::new(title).variant(ToastVariant::Warning),
        )
    }

    pub fn toast_warning_update(
        &self,
        app: &mut Application,
        window: AppWindowId,
        id: ToastId,
        title: impl Into<std::sync::Arc<str>>,
    ) -> ToastId {
        self.toast_update(
            app,
            window,
            id,
            ToastRequest::new(title).variant(ToastVariant::Warning),
        )
    }

    pub fn dismiss(&self, app: &mut Application, window: AppWindowId, id: ToastId) -> bool {
        OverlayController::dismiss_toast(app, self.store.clone(), window, id)
    }

    pub fn dismiss_all(&self, app: &mut Application, window: AppWindowId) -> usize {
        OverlayController::dismiss_all_toasts(app, self.store.clone(), window)
    }

    /// Starts a manual "promise" toast flow, similar to `sonner`'s `toast.promise(...)` on the web.
    ///
    /// This does not run async tasks. It returns a handle that can be resolved later by updating
    /// the same toast id (e.g. `Loading -> Success/Error`).
    pub fn toast_promise(
        &self,
        app: &mut Application,
        window: AppWindowId,
        loading: impl Into<std::sync::Arc<str>>,
    ) -> ToastPromise {
        let id = self.toast(
            app,
            window,
            ToastRequest::new(loading)
                .variant(ToastVariant::Loading)
                .duration(None)
                .promise(true),
        );
        ToastPromise {
            sonner: self.clone(),
            window,
            id,
        }
    }

    pub fn toast_promise_with(
        &self,
        app: &mut Application,
        window: AppWindowId,
        loading: ToastRequest,
    ) -> ToastPromise {
        let id = self.toast(
            app,
            window,
            loading
                .variant(ToastVariant::Loading)
                .duration(None)
                .promise(true),
        );
        ToastPromise {
            sonner: self.clone(),
            window,
            id,
        }
    }
}

impl Sonner {
    /// Dispatches a toast request from an element action handler.
    pub fn toast_action(&self, action_cx: &mut ActionCx<'_>, request: ToastRequest) -> ToastId {
        OverlayController::show_toast_action(action_cx, self.store.clone(), request)
    }

    pub fn toast_message_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Default),
                options,
            ),
        )
    }

    pub fn toast_message_update_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        id: ToastId,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast_update_action(
            action_cx,
            id,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Default),
                options,
            ),
        )
    }

    pub fn toast_success_message_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Success),
                options,
            ),
        )
    }

    pub fn toast_error_message_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Error),
                options,
            ),
        )
    }

    pub fn toast_info_message_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Info),
                options,
            ),
        )
    }

    pub fn toast_warning_message_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Warning),
                options,
            ),
        )
    }

    pub fn toast_loading_message_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Loading),
                options,
            ),
        )
    }

    pub fn toast_update_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        id: ToastId,
        request: ToastRequest,
    ) -> ToastId {
        self.toast_action(action_cx, request.id(id))
    }

    pub fn toast_loading_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            ToastRequest::new(title).variant(ToastVariant::Loading),
        )
    }

    pub fn toast_loading_update_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        id: ToastId,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.toast_update_action(
            action_cx,
            id,
            ToastRequest::new(title).variant(ToastVariant::Loading),
        )
    }

    pub fn toast_success_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            ToastRequest::new(title).variant(ToastVariant::Success),
        )
    }

    pub fn toast_success_update_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        id: ToastId,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.toast_update_action(
            action_cx,
            id,
            ToastRequest::new(title).variant(ToastVariant::Success),
        )
    }

    pub fn toast_error_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            ToastRequest::new(title).variant(ToastVariant::Error),
        )
    }

    pub fn toast_error_update_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        id: ToastId,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.toast_update_action(
            action_cx,
            id,
            ToastRequest::new(title).variant(ToastVariant::Error),
        )
    }

    pub fn toast_info_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            ToastRequest::new(title).variant(ToastVariant::Info),
        )
    }

    pub fn toast_info_update_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        id: ToastId,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.toast_update_action(
            action_cx,
            id,
            ToastRequest::new(title).variant(ToastVariant::Info),
        )
    }

    pub fn toast_warning_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.toast_action(
            action_cx,
            ToastRequest::new(title).variant(ToastVariant::Warning),
        )
    }

    pub fn toast_warning_update_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        id: ToastId,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.toast_update_action(
            action_cx,
            id,
            ToastRequest::new(title).variant(ToastVariant::Warning),
        )
    }

    pub fn dismiss_action(&self, action_cx: &mut ActionCx<'_>, id: ToastId) -> bool {
        OverlayController::dismiss_toast_action(action_cx, self.store.clone(), id)
    }

    pub fn dismiss_all_action(&self, action_cx: &mut ActionCx<'_>) -> usize {
        OverlayController::dismiss_all_toasts_action(action_cx, self.store.clone())
    }

    pub fn toast_promise_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        loading: impl Into<Arc<str>>,
    ) -> ToastPromise {
        let window = action_cx.window();
        let id = self.toast_action(
            action_cx,
            ToastRequest::new(loading)
                .variant(ToastVariant::Loading)
                .duration(None)
                .promise(true),
        );
        ToastPromise {
            sonner: self.clone(),
            window,
            id,
        }
    }

    pub fn toast_promise_with_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        loading: ToastRequest,
    ) -> ToastPromise {
        let window = action_cx.window();
        let id = self.toast_action(
            action_cx,
            loading
                .variant(ToastVariant::Loading)
                .duration(None)
                .promise(true),
        );
        ToastPromise {
            sonner: self.clone(),
            window,
            id,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToastPromise {
    sonner: Sonner,
    window: AppWindowId,
    id: ToastId,
}

impl ToastPromise {
    pub fn id(&self) -> ToastId {
        self.id
    }

    pub fn update(&self, app: &mut Application, request: ToastRequest) -> ToastId {
        self.sonner.toast_update(app, self.window, self.id, request)
    }

    pub fn success(&self, app: &mut Application, title: impl Into<std::sync::Arc<str>>) -> ToastId {
        self.sonner
            .toast_success_update(app, self.window, self.id, title)
    }

    pub fn success_with(
        &self,
        app: &mut Application,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.update(
            app,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Success),
                options,
            ),
        )
    }

    pub fn error(&self, app: &mut Application, title: impl Into<std::sync::Arc<str>>) -> ToastId {
        self.sonner
            .toast_error_update(app, self.window, self.id, title)
    }

    pub fn error_with(
        &self,
        app: &mut Application,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.update(
            app,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Error),
                options,
            ),
        )
    }

    pub fn dismiss(&self, app: &mut Application) -> bool {
        self.sonner.dismiss(app, self.window, self.id)
    }
}

impl ToastPromise {
    pub fn update_action(&self, action_cx: &mut ActionCx<'_>, request: ToastRequest) -> ToastId {
        self.sonner.toast_update_action(action_cx, self.id, request)
    }

    pub fn success_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.sonner
            .toast_success_update_action(action_cx, self.id, title)
    }

    pub fn success_with_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.update_action(
            action_cx,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Success),
                options,
            ),
        )
    }

    pub fn error_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
    ) -> ToastId {
        self.sonner
            .toast_error_update_action(action_cx, self.id, title)
    }

    pub fn error_with_action(
        &self,
        action_cx: &mut ActionCx<'_>,
        title: impl Into<Arc<str>>,
        options: ToastMessageOptions,
    ) -> ToastId {
        self.update_action(
            action_cx,
            apply_toast_message_options(
                base_message_request(title.into(), ToastVariant::Error),
                options,
            ),
        )
    }

    pub fn dismiss_action(&self, action_cx: &mut ActionCx<'_>) -> bool {
        self.sonner.dismiss_action(action_cx, self.id)
    }
}

fn base_message_request(title: Arc<str>, variant: ToastVariant) -> ToastRequest {
    ToastRequest::new(title).variant(variant)
}

fn apply_toast_message_options(
    mut req: ToastRequest,
    options: ToastMessageOptions,
) -> ToastRequest {
    if let Some(description) = options.description {
        req = req.description(description);
    }
    if let Some(action) = options.action {
        req = req.action(action);
    }
    if let Some(cancel) = options.cancel {
        req = req.cancel(cancel);
    }
    if let Some(icon) = options.icon {
        req = req.icon(icon);
    }
    if let Some(duration) = options.duration {
        req = req.duration(duration);
    }
    if let Some(dismissible) = options.dismissible {
        req = req.dismissible(dismissible);
    }
    req
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use fret_runtime::FrameId;
    use fret_ui::element::ElementKind;
    use fret_ui::tree::UiTree;

    #[derive(Default)]
    struct FakeServices;

    impl fret_core::TextService for FakeServices {
        fn prepare(
            &mut self,
            _input: &fret_core::TextInput,
            _constraints: fret_core::TextConstraints,
        ) -> (fret_core::TextBlobId, fret_core::TextMetrics) {
            (
                fret_core::TextBlobId::default(),
                fret_core::TextMetrics {
                    size: fret_core::Size::new(Px(10.0), Px(10.0)),
                    baseline: Px(8.0),
                },
            )
        }

        fn release(&mut self, _blob: fret_core::TextBlobId) {}
    }

    impl fret_core::PathService for FakeServices {
        fn prepare(
            &mut self,
            _commands: &[fret_core::PathCommand],
            _style: fret_core::PathStyle,
            _constraints: fret_core::PathConstraints,
        ) -> (fret_core::PathId, fret_core::PathMetrics) {
            (
                fret_core::PathId::default(),
                fret_core::PathMetrics::default(),
            )
        }

        fn release(&mut self, _path: fret_core::PathId) {}
    }

    impl fret_core::SvgService for FakeServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
            fret_core::SvgId::default()
        }

        fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
            true
        }
    }

    impl fret_core::MaterialService for FakeServices {
        fn register_material(
            &mut self,
            _desc: fret_core::MaterialDescriptor,
        ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
            Ok(fret_core::MaterialId::default())
        }

        fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
            true
        }
    }

    fn bounds() -> fret_core::Rect {
        fret_core::Rect::new(
            fret_core::Point::new(Px(0.0), Px(0.0)),
            fret_core::Size::new(Px(800.0), Px(600.0)),
        )
    }

    fn apply_theme(app: &mut fret_runtime::Application) {
        crate::shadcn_themes::apply_shadcn_new_york(
            app,
            crate::shadcn_themes::ShadcnBaseColor::Neutral,
            crate::shadcn_themes::ShadcnColorScheme::Light,
        );
    }

    fn render_frame(
        ui: &mut UiTree,
        app: &mut fret_runtime::Application,
        services: &mut dyn fret_core::UiServices,
        window: AppWindowId,
        frame_id: u64,
        f: impl FnOnce(&mut ElementContext<'_>) -> Vec<AnyElement>,
    ) {
        app.set_frame_id(FrameId(frame_id));
        apply_theme(app);
        OverlayController::begin_frame(app, window);

        let root =
            fret_ui::declarative::render_root(ui, app, services, window, bounds(), "test", f);
        ui.set_root(root);
        OverlayController::render(ui, app, services, window, bounds());
        ui.request_semantics_snapshot();
        ui.layout_all(app, services, bounds(), 1.0);
    }

    #[test]
    fn toast_message_options_apply_description_action_cancel_and_duration() {
        let opts = ToastMessageOptions::new()
            .description("desc")
            .action_id("Undo", "toast.undo")
            .cancel_id("Cancel", "toast.cancel")
            .icon(ToastIconOverride::glyph("!"))
            .pinned()
            .dismissible(false);

        let req = apply_toast_message_options(
            base_message_request(Arc::from("Hello"), ToastVariant::Default),
            opts,
        );

        assert_eq!(req.title.as_ref(), "Hello");
        assert!(matches!(
            req.description.as_ref(),
            Some(fret_ui_kit::ToastDescription::Text(text)) if text.as_ref() == "desc"
        ));
        assert!(matches!(req.duration, fret_ui_kit::ToastDuration::Pinned));
        assert_eq!(req.dismissible, Some(false));
        assert!(matches!(req.icon, Some(ToastIconOverride::Glyph(_))));
        assert_eq!(req.action.as_ref().map(|a| a.label.as_ref()), Some("Undo"));
        assert_eq!(
            req.cancel.as_ref().map(|a| a.label.as_ref()),
            Some("Cancel")
        );
    }

    #[test]
    fn toast_loading_message_defaults_to_use_default_duration() {
        let req = base_message_request(Arc::from("Loading..."), ToastVariant::Loading);
        assert!(matches!(
            req.duration,
            fret_ui_kit::ToastDuration::UseDefault
        ));
    }

    #[test]
    fn toaster_defaults_install_shadcn_lucide_icons() {
        let toaster = Toaster::new();

        assert!(matches!(
            toaster.icons.close_button,
            Some(ToastIconOverride::IconId(id)) if id == IconId::new_static("lucide.x")
        ));
        assert!(matches!(
            toaster.icons.success,
            Some(ToastIconOverride::IconId(id))
                if id == IconId::new_static("lucide.circle-check")
        ));
        assert!(matches!(
            toaster.icons.info,
            Some(ToastIconOverride::IconId(id)) if id == IconId::new_static("lucide.info")
        ));
        assert!(matches!(
            toaster.icons.warning,
            Some(ToastIconOverride::IconId(id))
                if id == IconId::new_static("lucide.triangle-alert")
        ));
        assert!(matches!(
            toaster.icons.error,
            Some(ToastIconOverride::IconId(id)) if id == IconId::new_static("lucide.octagon-x")
        ));
        assert!(
            toaster.icons.loading.is_none(),
            "loading icon should stay renderer-owned so it can animate"
        );
    }

    #[test]
    fn toaster_into_element_is_layout_neutral() {
        let window = AppWindowId::default();
        let mut app = fret_runtime::Application::new();
        apply_theme(&mut app);

        let element =
            fret_ui::elements::with_element_cx(&mut app, window, bounds(), "test", |cx| {
                Toaster::new().into_element(cx)
            });

        let ElementKind::Spacer(props) = &element.kind else {
            panic!("expected Toaster to render as a spacer");
        };
        assert_eq!(props.layout.size.width, Length::Px(Px(0.0)));
        assert_eq!(props.layout.size.height, Length::Px(Px(0.0)));
        assert_eq!(props.layout.flex.grow, 0.0);
        assert_eq!(props.layout.flex.shrink, 0.0);
        assert_eq!(props.layout.flex.basis, Length::Px(Px(0.0)));
        assert_eq!(props.min, Px(0.0));
    }

    #[test]
    fn toaster_installs_toast_layer_and_visibility_tracks_toast_presence() {
        let window = AppWindowId::default();
        let mut app = fret_runtime::Application::new();
        let mut ui: UiTree = UiTree::new();
        ui.set_window(window);
        let mut services = FakeServices;

        render_frame(&mut ui, &mut app, &mut services, window, 1, |cx| {
            vec![Toaster::new().into_element(cx)]
        });

        let snap = OverlayController::stack_snapshot_for_window(&ui, &mut app, window);
        let toast_entry = snap
            .stack
            .iter()
            .find(|e| e.kind == fret_ui_kit::OverlayStackEntryKind::ToastLayer)
            .expect("toast layer stack entry");
        assert!(!toast_entry.visible);
        assert!(!toast_entry.hit_testable);

        let sonner = Sonner::global(&mut app);
        let _ = sonner.toast(&mut app, window, ToastRequest::new("Hello").duration(None));

        render_frame(&mut ui, &mut app, &mut services, window, 2, |cx| {
            vec![Toaster::new().into_element(cx)]
        });

        let snap = OverlayController::stack_snapshot_for_window(&ui, &mut app, window);
        let topmost_toast_layer = snap
            .stack
            .iter()
            .rev()
            .find(|e| e.kind == fret_ui_kit::OverlayStackEntryKind::ToastLayer && e.visible)
            .and_then(|e| e.id)
            .expect("visible toast layer id (after toast)");
        assert_eq!(snap.topmost_overlay, Some(topmost_toast_layer));
    }

    #[test]
    fn toast_dismiss_all_closes_all_active_toasts() {
        let window = AppWindowId::default();
        let mut app = fret_runtime::Application::new();
        let sonner = Sonner::global(&mut app);

        let _ = sonner.toast(&mut app, window, ToastRequest::new("A").duration(None));
        let _ = sonner.toast(&mut app, window, ToastRequest::new("B").duration(None));

        let dismissed = sonner.dismiss_all(&mut app, window);
        assert_eq!(dismissed, 2);

        let counts = app
            .models()
            .read(&sonner.store, |st| st.window_counts(window))
            .expect("toast store readable");
        assert_eq!(counts.open, 0);
        assert_eq!(counts.removing, 2);
    }
}
