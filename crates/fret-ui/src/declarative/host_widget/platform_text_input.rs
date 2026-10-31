use super::super::frame::ElementInstance;
use super::super::{KernelElementKind, KernelPlatformTextInputRoute};
use super::ElementKernelState;
use crate::Invalidation;
use crate::elements::GlobalElementId;
use crate::text_input::BoundTextInput;
use fret_core::{Point, Rect};
use fret_runtime::ModelId;

// Region hooks expose the complete props while mutating Application, so this frame-local
// projection must own the validated snapshot rather than borrow the current frame. Keep it on the
// stack: boxing would allocate for every focused Region platform query or edit.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub(crate) enum PlatformTextInputFrame {
    Controlled {
        props: crate::element::TextInputProps,
    },
    Input {
        model: ModelId,
        text_change_invalidation: Invalidation,
    },
    Area {
        model: ModelId,
    },
    Region {
        element: GlobalElementId,
        props: crate::element::TextInputRegionProps,
    },
}

impl PlatformTextInputFrame {
    pub(crate) fn model_is_live(&self, app: &fret_runtime::Application) -> bool {
        match self {
            Self::Input { model, .. } | Self::Area { model } => {
                app.models().revision_by_id(*model).is_some()
            }
            Self::Region { .. } | Self::Controlled { .. } => true,
        }
    }

    pub(crate) fn text_change_invalidation(&self) -> Invalidation {
        match self {
            Self::Input {
                text_change_invalidation,
                ..
            } => *text_change_invalidation,
            Self::Area { .. } | Self::Region { .. } | Self::Controlled { .. } => {
                Invalidation::Layout
            }
        }
    }
}

enum PlatformTextInputLocal<'a> {
    TextInput(&'a BoundTextInput),
    Controlled(&'a crate::text_input::TextInput),
    TextArea(&'a crate::text_area::BoundTextArea),
}

impl PlatformTextInputLocal<'_> {
    fn snapshot(self) -> Option<fret_runtime::WindowTextInputSnapshot> {
        match self {
            Self::Controlled(input) => {
                crate::text_input::TextInput::platform_text_input_snapshot(input)
            }
            Self::TextInput(input) => BoundTextInput::platform_text_input_snapshot(input),
            Self::TextArea(area) => {
                crate::text_area::BoundTextArea::platform_text_input_snapshot(area)
            }
        }
    }

    fn selected_range_utf16(self) -> Option<fret_runtime::Utf16Range> {
        match self {
            Self::Controlled(input) => {
                crate::text_input::TextInput::platform_text_input_selected_range_utf16(input)
            }
            Self::TextInput(input) => {
                BoundTextInput::platform_text_input_selected_range_utf16(input)
            }
            Self::TextArea(area) => {
                crate::text_area::BoundTextArea::platform_text_input_selected_range_utf16(area)
            }
        }
    }

    fn marked_range_utf16(self) -> Option<fret_runtime::Utf16Range> {
        match self {
            Self::Controlled(input) => {
                crate::text_input::TextInput::platform_text_input_marked_range_utf16(input)
            }
            Self::TextInput(input) => BoundTextInput::platform_text_input_marked_range_utf16(input),
            Self::TextArea(area) => {
                crate::text_area::BoundTextArea::platform_text_input_marked_range_utf16(area)
            }
        }
    }

    fn text_for_range_utf16(self, range: fret_runtime::Utf16Range) -> Option<String> {
        match self {
            Self::Controlled(input) => {
                crate::text_input::TextInput::platform_text_input_text_for_range_utf16(input, range)
            }
            Self::TextInput(input) => {
                BoundTextInput::platform_text_input_text_for_range_utf16(input, range)
            }
            Self::TextArea(area) => {
                crate::text_area::BoundTextArea::platform_text_input_text_for_range_utf16(
                    area, range,
                )
            }
        }
    }
}

enum PlatformTextInputLocalMut<'a> {
    TextInput(&'a mut BoundTextInput),
    Controlled(&'a mut crate::text_input::ControlledTextInput),
    TextArea(&'a mut crate::text_area::BoundTextArea),
}

impl PlatformTextInputLocalMut<'_> {
    fn bounds_for_range_utf16(
        self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
    ) -> Option<Rect> {
        match self {
            Self::Controlled(input) => {
                crate::text_input::TextInput::platform_text_input_bounds_for_range_utf16(
                    input.input_mut(),
                    cx,
                    range,
                )
            }
            Self::TextInput(input) => {
                BoundTextInput::platform_text_input_bounds_for_range_utf16(input, cx, range)
            }
            Self::TextArea(area) => {
                crate::text_area::BoundTextArea::platform_text_input_bounds_for_range_utf16(
                    area, cx, range,
                )
            }
        }
    }

    fn character_index_for_point_utf16(
        self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        point: Point,
    ) -> Option<u32> {
        match self {
            Self::Controlled(input) => {
                crate::text_input::TextInput::platform_text_input_character_index_for_point_utf16(
                    input.input_mut(),
                    cx,
                    point,
                )
            }
            Self::TextInput(input) => {
                BoundTextInput::platform_text_input_character_index_for_point_utf16(
                    input, cx, point,
                )
            }
            Self::TextArea(area) => {
                crate::text_area::BoundTextArea::platform_text_input_character_index_for_point_utf16(
                    area, cx, point,
                )
            }
        }
    }

    fn replace_text_in_range_utf16(
        self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        match self {
            Self::Controlled(input) => input.platform_replace(cx, range, text),
            Self::TextInput(input) => {
                BoundTextInput::platform_text_input_replace_text_in_range_utf16(
                    input, cx, range, text,
                )
            }
            Self::TextArea(area) => {
                crate::text_area::BoundTextArea::platform_text_input_replace_text_in_range_utf16(
                    area, cx, range, text,
                )
            }
        }
    }

    fn replace_and_mark_text_in_range_utf16(
        self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> bool {
        match self {
            Self::Controlled(input) => input.platform_mark(cx, range, text, marked, selected),
            Self::TextInput(input) => {
                BoundTextInput::platform_text_input_replace_and_mark_text_in_range_utf16(
                    input, cx, range, text, marked, selected,
                )
            }
            Self::TextArea(area) => {
                crate::text_area::BoundTextArea::platform_text_input_replace_and_mark_text_in_range_utf16(
                    area, cx, range, text, marked, selected,
                )
            }
        }
    }
}

impl ElementKernelState {
    pub(crate) fn sync_platform_text_input_binding_in_phase(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
    ) -> bool {
        let Some(window) = cx.window else {
            return false;
        };
        let Some(frame) =
            self.platform_text_input_frame_in_phase(&cx.phase, cx.app, window, cx.node)
        else {
            return false;
        };

        match frame {
            PlatformTextInputFrame::Controlled { props } => {
                self.controlled_text(&props);
                true
            }
            PlatformTextInputFrame::Input { model, .. } => self
                .text_input_for_model(cx.app, cx.window, model)
                .sync_platform_text_input_binding(cx),
            PlatformTextInputFrame::Area { model } => self
                .text_area_for_model(cx.app, cx.window, model)
                .sync_platform_text_input_binding(cx),
            PlatformTextInputFrame::Region { .. } => true,
        }
    }

    pub(crate) fn platform_text_input_is_live_in_phase(
        &self,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        app: &mut fret_runtime::Application,
        window: fret_core::AppWindowId,
        node: fret_core::NodeId,
    ) -> bool {
        if self.record.kind().platform_text_input_route()
            == Some(KernelPlatformTextInputRoute::Region)
        {
            return self
                .frame_props_in_phase(
                    phase,
                    app,
                    window,
                    node,
                    KernelElementKind::TextInputRegion,
                    |instance| {
                        matches!(instance, ElementInstance::TextInputRegion(_)).then_some(())
                    },
                )
                .is_some();
        }

        let Some(frame) = self.platform_text_input_frame_in_phase(phase, app, window, node) else {
            return false;
        };
        frame.model_is_live(app)
    }

    pub(crate) fn platform_text_input_frame_in_phase(
        &self,
        phase: &crate::window_phase::WindowUiPhase<'_>,
        app: &mut fret_runtime::Application,
        window: fret_core::AppWindowId,
        node: fret_core::NodeId,
    ) -> Option<PlatformTextInputFrame> {
        match self.record.kind().platform_text_input_route() {
            Some(KernelPlatformTextInputRoute::Input) => self.frame_props_in_phase(
                phase,
                app,
                window,
                node,
                KernelElementKind::TextInput,
                |instance| match instance {
                    ElementInstance::TextInput(props) => {
                        Some(if props.controlled_value().is_some() {
                            PlatformTextInputFrame::Controlled {
                                props: props.clone(),
                            }
                        } else {
                            PlatformTextInputFrame::Input {
                                model: props.model_id().expect("legacy text input"),
                                text_change_invalidation:
                                    super::text_input_text_change_invalidation(props),
                            }
                        })
                    }
                    _ => None,
                },
            ),
            Some(KernelPlatformTextInputRoute::Area) => self.frame_props_in_phase(
                phase,
                app,
                window,
                node,
                KernelElementKind::TextArea,
                |instance| match instance {
                    ElementInstance::TextArea(props) => Some(PlatformTextInputFrame::Area {
                        model: props.model_id(),
                    }),
                    _ => None,
                },
            ),
            Some(KernelPlatformTextInputRoute::Region) => self.frame_props_in_phase(
                phase,
                app,
                window,
                node,
                KernelElementKind::TextInputRegion,
                |instance| match instance {
                    ElementInstance::TextInputRegion(props) => {
                        Some(PlatformTextInputFrame::Region {
                            element: self.record.element(),
                            props: props.clone(),
                        })
                    }
                    _ => None,
                },
            ),
            None => {
                self.frame_props_in_phase(phase, app, window, node, self.record.kind(), |_| {
                    Some(())
                })?;
                None
            }
        }
    }

    fn platform_text_input_local(&self) -> Option<PlatformTextInputLocal<'_>> {
        match self.record.kind().platform_text_input_route() {
            Some(KernelPlatformTextInputRoute::Input) => self
                .local
                .text_input
                .as_deref()
                .map(PlatformTextInputLocal::TextInput)
                .or_else(|| {
                    self.local
                        .controlled_text
                        .as_ref()
                        .map(|input| PlatformTextInputLocal::Controlled(input.input()))
                }),
            Some(KernelPlatformTextInputRoute::Area) => self
                .local
                .text_area
                .as_deref()
                .map(PlatformTextInputLocal::TextArea),
            Some(KernelPlatformTextInputRoute::Region) | None => None,
        }
    }

    fn platform_text_input_local_mut(&mut self) -> Option<PlatformTextInputLocalMut<'_>> {
        match self.record.kind().platform_text_input_route() {
            Some(KernelPlatformTextInputRoute::Input) => self
                .local
                .text_input
                .as_deref_mut()
                .map(PlatformTextInputLocalMut::TextInput)
                .or_else(|| {
                    self.local
                        .controlled_text
                        .as_mut()
                        .map(|input| PlatformTextInputLocalMut::Controlled(input))
                }),
            Some(KernelPlatformTextInputRoute::Area) => self
                .local
                .text_area
                .as_deref_mut()
                .map(PlatformTextInputLocalMut::TextArea),
            Some(KernelPlatformTextInputRoute::Region) | None => None,
        }
    }

    pub(crate) fn is_text_input(&self) -> bool {
        self.record.kind().platform_text_input_route().is_some()
    }

    pub(crate) fn platform_text_input_snapshot(
        &self,
    ) -> Option<fret_runtime::WindowTextInputSnapshot> {
        self.platform_text_input_local()?.snapshot()
    }

    pub(crate) fn platform_text_input_selected_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        self.platform_text_input_local()?.selected_range_utf16()
    }

    pub(crate) fn platform_text_input_marked_range_utf16(
        &self,
    ) -> Option<fret_runtime::Utf16Range> {
        self.platform_text_input_local()?.marked_range_utf16()
    }

    pub(crate) fn platform_text_input_text_for_range_utf16(
        &self,
        range: fret_runtime::Utf16Range,
    ) -> Option<String> {
        self.platform_text_input_local()?
            .text_for_range_utf16(range)
    }

    pub(crate) fn platform_text_input_bounds_for_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
    ) -> Option<Rect> {
        self.platform_text_input_local_mut()?
            .bounds_for_range_utf16(cx, range)
    }

    pub(crate) fn platform_text_input_character_index_for_point_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        point: Point,
    ) -> Option<u32> {
        self.platform_text_input_local_mut()?
            .character_index_for_point_utf16(cx, point)
    }

    pub(crate) fn platform_text_input_replace_text_in_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
    ) -> bool {
        self.platform_text_input_local_mut()
            .is_some_and(|local| local.replace_text_in_range_utf16(cx, range, text))
    }

    pub(crate) fn platform_text_input_replace_and_mark_text_in_range_utf16(
        &mut self,
        cx: &mut crate::widget::PlatformTextInputCx<'_>,
        range: fret_runtime::Utf16Range,
        text: &str,
        marked: Option<fret_runtime::Utf16Range>,
        selected: Option<fret_runtime::Utf16Range>,
    ) -> bool {
        self.platform_text_input_local_mut().is_some_and(|local| {
            local.replace_and_mark_text_in_range_utf16(cx, range, text, marked, selected)
        })
    }
}
