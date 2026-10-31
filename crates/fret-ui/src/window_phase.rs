use std::any::Any;
use std::borrow::Cow;
use std::sync::Arc;

use fret_core::{AppWindowId, FrameId, NodeId};
use fret_runtime::window_publication::WindowPublicationId;
use fret_runtime::{Application, LegacyGlobalId, ModelId};
use slotmap::SecondaryMap;

use crate::declarative::frame::{
    AccessibilityHookStamp, FrameElementRecord, FrameRecordHandle, WindowFrame,
};
use crate::element::LayoutStyle;
use crate::elements::{GlobalElementId, WindowElementState};
use crate::widget::Invalidation;

/// Borrowed access to the UI state participating in one Window phase.
///
/// Published phases borrow the exact product addressed by the runtime Window head. The legacy
/// variant is a migration adapter for retained callers that still keep their Window state in
/// `Application` globals; U9b removes it with that storage generation.
pub(crate) enum WindowUiPhase<'a> {
    Published {
        window: AppWindowId,
        publication: WindowPublicationId,
        frame: &'a WindowFrame,
        virtual_windows: Option<
            &'a std::collections::HashMap<
                GlobalElementId,
                crate::virtual_list::VirtualWindowProduct,
            >,
        >,
        view_placement_elements: Option<&'a crate::interaction_snapshot::ViewPlacementElementIndex>,
        elements: &'a mut WindowElementState,
        dispatch_error: &'a mut Option<crate::AuthoringError>,
        node_work: Option<&'a mut crate::publication::WindowUiNodeWork>,
    },
    Legacy {
        window: Option<AppWindowId>,
    },
}

impl<'a> WindowUiPhase<'a> {
    pub(crate) fn uses_scoped_environment(&self) -> bool {
        matches!(self, Self::Published { .. })
    }

    pub(crate) fn has_stable_frame_data(&self) -> bool {
        matches!(self, Self::Published { frame, .. } if frame.data_proof().is_some())
    }

    fn environment(&self) -> Option<&crate::environment::PublishedEnvironment> {
        match self {
            Self::Published { frame, .. } => Some(
                frame
                    .environment
                    .as_ref()
                    .expect("published phase environment is installed before mounting"),
            ),
            Self::Legacy { .. } => None,
        }
    }

    pub(crate) fn theme<'cx>(&'cx self, app: &'cx Application) -> &'cx crate::Theme {
        match self.environment() {
            Some(environment) => environment.theme(),
            None => crate::Theme::global(app),
        }
    }

    pub(crate) fn environment_cache_key(
        &self,
        app: &Application,
    ) -> crate::environment::EnvironmentCacheKey {
        match self.environment() {
            Some(environment) => environment.cache_key(),
            None => crate::environment::EnvironmentCacheKey::legacy(
                crate::Theme::global(app).revision(),
                app.global::<fret_runtime::TextFontStackKey>()
                    .map_or(0, |key| key.0),
            ),
        }
    }

    pub(crate) fn text_font_stack_key(&self, app: &Application) -> u64 {
        match self.environment() {
            Some(environment) => environment.text_cache_key(),
            None => app
                .global::<fret_runtime::TextFontStackKey>()
                .map_or(0, |key| key.0),
        }
    }

    #[cfg(test)]
    pub(crate) fn published(
        window: AppWindowId,
        publication: WindowPublicationId,
        frame: &'a WindowFrame,
        elements: &'a mut WindowElementState,
        dispatch_error: &'a mut Option<crate::AuthoringError>,
    ) -> Self {
        Self::Published {
            window,
            publication,
            frame,
            virtual_windows: None,
            view_placement_elements: None,
            elements,
            dispatch_error,
            node_work: None,
        }
    }

    pub(crate) fn published_with_virtual_windows(
        window: AppWindowId,
        publication: WindowPublicationId,
        frame: &'a WindowFrame,
        virtual_windows: &'a std::collections::HashMap<
            GlobalElementId,
            crate::virtual_list::VirtualWindowProduct,
        >,
        view_placement_elements: &'a crate::interaction_snapshot::ViewPlacementElementIndex,
        elements: &'a mut WindowElementState,
        dispatch_error: &'a mut Option<crate::AuthoringError>,
        node_work: Option<&'a mut crate::publication::WindowUiNodeWork>,
    ) -> Self {
        Self::Published {
            window,
            publication,
            frame,
            virtual_windows: Some(virtual_windows),
            view_placement_elements: Some(view_placement_elements),
            elements,
            dispatch_error,
            node_work,
        }
    }

    pub(crate) const fn legacy(window: Option<AppWindowId>) -> Self {
        Self::Legacy { window }
    }

    pub(crate) fn reborrow(&mut self) -> WindowUiPhase<'_> {
        match self {
            Self::Published {
                window,
                publication,
                frame,
                virtual_windows,
                view_placement_elements,
                elements,
                dispatch_error,
                node_work,
            } => WindowUiPhase::Published {
                window: *window,
                publication: *publication,
                frame,
                virtual_windows: *virtual_windows,
                view_placement_elements: *view_placement_elements,
                elements,
                dispatch_error,
                node_work: node_work.as_deref_mut(),
            },
            Self::Legacy { window } => WindowUiPhase::Legacy { window: *window },
        }
    }

    pub(crate) fn node_work(&mut self) -> Option<&mut crate::publication::WindowUiNodeWork> {
        match self {
            Self::Published { node_work, .. } => node_work.as_deref_mut(),
            Self::Legacy { .. } => None,
        }
    }

    pub(crate) fn reject_dispatch(&mut self, error: impl Into<crate::AuthoringError>) {
        let error = error.into();
        match self {
            Self::Published { dispatch_error, .. } => {
                if dispatch_error.is_none() {
                    **dispatch_error = Some(error);
                }
            }
            Self::Legacy { .. } => {
                tracing::error!(
                    ?error,
                    "a legacy UI dispatch path rejected a typed Window handler"
                );
            }
        }
    }

    pub(crate) fn matches_publication(
        &self,
        window: AppWindowId,
        publication: WindowPublicationId,
    ) -> bool {
        matches!(
            self,
            Self::Published {
                window: phase_window,
                publication: phase_publication,
                ..
            } if *phase_window == window && *phase_publication == publication
        )
    }

    /// Resolve an element only from the exact current published frame.
    ///
    /// The legacy retained element cache is intentionally not an admission oracle for typed
    /// handler requests. A stale retained node must never make a callback executable.
    pub(crate) fn current_published_node_for_element(
        &self,
        window: AppWindowId,
        element: crate::GlobalElementId,
    ) -> Option<NodeId> {
        match self {
            Self::Published {
                window: phase_window,
                frame,
                ..
            } => {
                assert_eq!(
                    *phase_window, window,
                    "a published UI phase cannot access another Window's frame"
                );
                frame.instances.node_for_element(element)
            }
            Self::Legacy { .. } => None,
        }
    }

    pub(crate) fn has_published_virtual_windows(&self) -> bool {
        matches!(
            self,
            Self::Published {
                virtual_windows: Some(_),
                ..
            }
        )
    }

    pub(crate) fn virtual_window_product(
        &self,
        element: GlobalElementId,
        item_count: usize,
        items_revision: u64,
    ) -> Option<crate::virtual_list::VirtualWindowSnapshot> {
        let Self::Published {
            publication,
            virtual_windows: Some(virtual_windows),
            view_placement_elements: Some(view_placement_elements),
            ..
        } = self
        else {
            return None;
        };
        let product = virtual_windows.get(&element)?;
        (product.binding.publication == *publication
            && product.binding.element == element
            && view_placement_elements.contains(product.binding.placement, element)
            && product.item_count == item_count
            && product.items_revision == items_revision)
            .then(|| product.snapshot())
    }

    pub(crate) fn prepare_for_execution(&mut self, frame_id: FrameId) {
        if let Self::Published { elements, .. } = self {
            elements
                .prepare_detached_for_frame(frame_id)
                .resume_primary_if_panicked();
        }
    }

    pub(crate) fn with_window_state<R>(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        f: impl FnOnce(&mut WindowElementState) -> R,
    ) -> R {
        match self {
            Self::Published {
                window: phase_window,
                elements,
                ..
            } => {
                assert_eq!(
                    *phase_window, window,
                    "a published UI phase cannot access another Window's element state"
                );
                f(elements)
            }
            Self::Legacy {
                window: phase_window,
            } => {
                if let Some(phase_window) = phase_window {
                    assert_eq!(
                        *phase_window, window,
                        "a legacy UI phase cannot access another Window's element state"
                    );
                }
                crate::elements::with_window_state(app, window, f)
            }
        }
    }

    pub(crate) fn with_element_state<S: Any, R>(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        element: GlobalElementId,
        init: impl FnOnce() -> S,
        f: impl FnOnce(&mut S) -> R,
    ) -> R {
        let state_kind = app.legacy_element_state_kind_id::<S>();
        self.with_window_state(app, window, |state| {
            state.with_state_mut(element, state_kind, init, f)
        })
    }

    pub(crate) fn with_observed_deps_for_element<R>(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        element: GlobalElementId,
        f: impl FnOnce(&[(ModelId, Invalidation)], &[(LegacyGlobalId, Invalidation)]) -> R,
    ) -> R {
        self.with_window_state(app, window, |state| {
            state.with_observed_deps_for_element(element, f)
        })
    }

    pub(crate) fn try_with_element_state<S: Any, R>(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        element: GlobalElementId,
        f: impl FnOnce(&mut S) -> R,
    ) -> Option<R> {
        let state_kind = app.legacy_element_state_kind_id_if_registered::<S>()?;
        self.with_window_state(app, window, |state| {
            state.try_with_state_mut(element, state_kind, f)
        })
    }

    pub(crate) fn live_node_for_element(
        &mut self,
        app: &mut Application,
        window: AppWindowId,
        element: GlobalElementId,
    ) -> Option<NodeId> {
        let frame_id = app.frame_id();
        self.with_window_state(app, window, |state| {
            state
                .node_entry(element)
                .and_then(|entry| (entry.last_seen_frame == frame_id).then_some(entry.node))
        })
    }

    pub(crate) fn node_for_element(
        &self,
        app: &mut Application,
        window: AppWindowId,
        element: GlobalElementId,
    ) -> Option<NodeId> {
        match self {
            Self::Published {
                window: phase_window,
                frame,
                ..
            } => {
                assert_eq!(
                    *phase_window, window,
                    "a published UI phase cannot access another Window's frame"
                );
                frame.instances.node_for_element(element)
            }
            Self::Legacy {
                window: phase_window,
            } => {
                if let Some(phase_window) = phase_window {
                    assert_eq!(
                        *phase_window, window,
                        "a legacy UI phase cannot access another Window's frame"
                    );
                }
                crate::declarative::node_for_element_in_window_frame(app, window, element)
            }
        }
    }

    pub(crate) fn frame_record_for_node(
        &self,
        app: &mut Application,
        window: AppWindowId,
        node: NodeId,
    ) -> Option<FrameRecordHandle> {
        match self {
            Self::Published {
                window: phase_window,
                frame,
                ..
            } => {
                assert_eq!(
                    *phase_window, window,
                    "a published UI phase cannot access another Window's frame"
                );
                frame.instances.pin(node)
            }
            Self::Legacy {
                window: phase_window,
            } => {
                assert!(phase_window.is_none_or(|phase_window| phase_window == window));
                crate::declarative::frame::frame_element_record_for_node(app, window, node)
            }
        }
    }

    pub(crate) fn layout_style_for_node(
        &self,
        app: &mut Application,
        window: AppWindowId,
        node: NodeId,
    ) -> LayoutStyle {
        self.with_frame_record(app, window, node, |record| {
            crate::declarative::frame::layout_style_for_instance(&record.instance)
        })
        .unwrap_or_default()
    }

    pub(crate) fn layout_direction_for_node(
        &self,
        app: &mut Application,
        window: AppWindowId,
        node: NodeId,
    ) -> fret_core::LayoutDirection {
        self.with_frame_record(app, window, node, |record| record.layout_direction)
            .unwrap_or_default()
    }

    pub(crate) fn ordered_flex_children<'b>(
        &self,
        app: &mut Application,
        window: AppWindowId,
        children: &'b [NodeId],
    ) -> Cow<'b, [NodeId]> {
        if children.is_empty() {
            return Cow::Borrowed(children);
        }

        let needs_sort = children
            .iter()
            .copied()
            .any(|child| self.layout_style_for_node(app, window, child).flex.order != 0);
        if !needs_sort {
            return Cow::Borrowed(children);
        }

        let mut ordered: Vec<(i32, usize, NodeId)> = children
            .iter()
            .copied()
            .enumerate()
            .map(|(index, child)| {
                let order = self.layout_style_for_node(app, window, child).flex.order;
                (order, index, child)
            })
            .collect();
        ordered.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
        Cow::Owned(ordered.into_iter().map(|(_, _, child)| child).collect())
    }

    pub(crate) fn with_frame_record<R>(
        &self,
        app: &mut Application,
        window: AppWindowId,
        node: NodeId,
        f: impl FnOnce(&FrameElementRecord) -> R,
    ) -> Option<R> {
        match self {
            Self::Published {
                window: phase_window,
                frame,
                ..
            } => {
                assert_eq!(
                    *phase_window, window,
                    "a published UI phase cannot access another Window's frame"
                );
                frame.instances.get(node).map(f)
            }
            Self::Legacy {
                window: phase_window,
            } => {
                if let Some(phase_window) = phase_window {
                    assert_eq!(
                        *phase_window, window,
                        "a legacy UI phase cannot access another Window's frame"
                    );
                }
                crate::declarative::frame::with_frame_element_record_for_node(app, window, node, f)
            }
        }
    }

    pub(crate) fn accessibility_hook_stamp_for_node(
        &self,
        app: &Application,
        window: AppWindowId,
        node: NodeId,
    ) -> AccessibilityHookStamp {
        match self {
            Self::Published {
                window: phase_window,
                frame,
                ..
            } => {
                assert_eq!(
                    *phase_window, window,
                    "a published UI phase cannot access another Window's frame"
                );
                frame
                    .accessibility_hook_stamps
                    .get(node)
                    .copied()
                    .unwrap_or_default()
            }
            Self::Legacy {
                window: phase_window,
            } => {
                if let Some(phase_window) = phase_window {
                    assert_eq!(
                        *phase_window, window,
                        "a legacy UI phase cannot access another Window's frame"
                    );
                }
                crate::declarative::frame::accessibility_hook_stamp_for_node(app, window, node)
            }
        }
    }

    pub(crate) fn for_each_frame_record(
        &self,
        app: &mut Application,
        window: AppWindowId,
        mut f: impl FnMut(NodeId, &FrameElementRecord),
    ) {
        match self {
            Self::Published {
                window: phase_window,
                frame,
                ..
            } => {
                assert_eq!(
                    *phase_window, window,
                    "a published UI phase cannot access another Window's frame"
                );
                for (node, record) in frame.instances.iter() {
                    f(node, record);
                }
            }
            Self::Legacy {
                window: phase_window,
            } => {
                if let Some(phase_window) = phase_window {
                    assert_eq!(
                        *phase_window, window,
                        "a legacy UI phase cannot access another Window's frame"
                    );
                }
                crate::declarative::with_window_frame(app, window, |frame| {
                    let Some(frame) = frame else {
                        return;
                    };
                    for (node, record) in frame.instances.iter() {
                        f(node, record);
                    }
                });
            }
        }
    }

    pub(crate) fn window_frame_children(
        &self,
        app: &mut Application,
        window: AppWindowId,
    ) -> SecondaryMap<NodeId, Arc<[NodeId]>> {
        match self {
            Self::Published {
                window: phase_window,
                frame,
                ..
            } => {
                assert_eq!(
                    *phase_window, window,
                    "a published UI phase cannot access another Window's frame"
                );
                frame.children.clone()
            }
            Self::Legacy {
                window: phase_window,
            } => {
                if let Some(phase_window) = phase_window {
                    assert_eq!(
                        *phase_window, window,
                        "a legacy UI phase cannot access another Window's frame"
                    );
                }
                crate::declarative::with_window_frame(app, window, |frame| {
                    frame
                        .map(|frame| frame.children.clone())
                        .unwrap_or_default()
                })
            }
        }
    }

    pub(crate) fn children_for_node(
        &self,
        app: &mut Application,
        window: AppWindowId,
        node: NodeId,
    ) -> Vec<NodeId> {
        match self {
            Self::Published {
                window: phase_window,
                frame,
                ..
            } => {
                assert_eq!(
                    *phase_window, window,
                    "a published UI phase cannot access another Window's frame"
                );
                frame
                    .children
                    .get(node)
                    .map(|children| children.to_vec())
                    .unwrap_or_default()
            }
            Self::Legacy {
                window: phase_window,
            } => {
                if let Some(phase_window) = phase_window {
                    assert_eq!(
                        *phase_window, window,
                        "a legacy UI phase cannot access another Window's frame"
                    );
                }
                crate::declarative::with_window_frame(app, window, |frame| {
                    frame
                        .and_then(|frame| frame.children.get(node))
                        .map(|children| children.to_vec())
                        .unwrap_or_default()
                })
            }
        }
    }
}
