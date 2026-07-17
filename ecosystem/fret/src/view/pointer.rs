use std::sync::Arc;

use fret_core::Px;
pub use fret_core::{CursorIcon, MouseButton, Point, PointerId};
use fret_ui::action::PointerActionCx;
pub use fret_ui::action::{
    PointerCancelCx as PointerCancel, PointerDownCx as PointerDown, PointerMoveCx as PointerMove,
    PointerUpCx as PointerUp, WheelCx as Wheel,
};
use fret_ui::element::Length;

use super::AppUi;

/// App-facing pointer listener region props.
///
/// This is the default-lane wrapper around `fret-ui`'s mechanism-level `PointerRegionProps`.
/// It exposes the stable authoring knobs ordinary app code needs without teaching raw element
/// props or pointer action host plumbing.
#[derive(Debug, Clone)]
pub struct PointerRegion {
    props: fret_ui::element::PointerRegionProps,
}

impl Default for PointerRegion {
    fn default() -> Self {
        Self::new()
    }
}

impl PointerRegion {
    pub fn new() -> Self {
        Self {
            props: fret_ui::element::PointerRegionProps::default(),
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.props.enabled = enabled;
        self
    }

    pub fn fill_width(mut self) -> Self {
        self.props.layout.size.width = Length::Fill;
        self
    }

    pub fn fill_height(mut self) -> Self {
        self.props.layout.size.height = Length::Fill;
        self
    }

    pub fn size_full(mut self) -> Self {
        self.props.layout.size.width = Length::Fill;
        self.props.layout.size.height = Length::Fill;
        self
    }

    pub fn width_px(mut self, width: Px) -> Self {
        self.props.layout.size.width = Length::Px(width);
        self
    }

    pub fn height_px(mut self, height: Px) -> Self {
        self.props.layout.size.height = Length::Px(height);
        self
    }

    pub fn capture_phase_pointer_moves(mut self, enabled: bool) -> Self {
        self.props.capture_phase_pointer_moves = enabled;
        self
    }

    pub(crate) fn into_raw(self) -> fret_ui::element::PointerRegionProps {
        self.props
    }
}

/// Builder passed to `AppUi::pointer_region(...)`.
#[doc(hidden)]
pub struct AppPointerRegion<'cx, 'a> {
    cx: &'cx mut fret_ui::ElementContext<'a>,
}

impl<'cx, 'a> AppPointerRegion<'cx, 'a> {
    pub fn on_pointer_down(
        &mut self,
        handler: impl Fn(&mut PointerActionCx<'_>, PointerDown) -> bool + 'static,
    ) -> &mut Self {
        self.cx
            .pointer_region_on_pointer_down(Arc::new(move |action_cx, down| {
                handler(action_cx, down)
            }));
        self
    }

    pub fn on_pointer_move(
        &mut self,
        handler: impl Fn(&mut PointerActionCx<'_>, PointerMove) -> bool + 'static,
    ) -> &mut Self {
        self.cx
            .pointer_region_on_pointer_move(Arc::new(move |action_cx, mv| handler(action_cx, mv)));
        self
    }

    pub fn on_pointer_up(
        &mut self,
        handler: impl Fn(&mut PointerActionCx<'_>, PointerUp) -> bool + 'static,
    ) -> &mut Self {
        self.cx
            .pointer_region_on_pointer_up(Arc::new(move |action_cx, up| handler(action_cx, up)));
        self
    }

    pub fn on_pointer_cancel(
        &mut self,
        handler: impl Fn(&mut PointerActionCx<'_>, PointerCancel) -> bool + 'static,
    ) -> &mut Self {
        self.cx
            .pointer_region_on_pointer_cancel(Arc::new(move |action_cx, cancel| {
                handler(action_cx, cancel)
            }));
        self
    }

    pub fn on_wheel(
        &mut self,
        handler: impl Fn(&mut PointerActionCx<'_>, Wheel) -> bool + 'static,
    ) -> &mut Self {
        self.cx
            .pointer_region_on_wheel(Arc::new(move |action_cx, wheel| handler(action_cx, wheel)));
        self
    }
}

impl<'cx, 'a> AppUi<'cx, 'a> {
    #[track_caller]
    pub fn pointer_region<I>(
        &mut self,
        region: PointerRegion,
        f: impl for<'b> FnOnce(&mut AppPointerRegion<'b, 'a>) -> I,
    ) -> fret_ui::element::AnyElement
    where
        I: IntoIterator,
        I::Item: fret_ui_kit::IntoUiElement,
    {
        self.cx.pointer_region(region.into_raw(), |cx| {
            let mut pointer = AppPointerRegion { cx };
            let built = f(&mut pointer);
            let mut children = Vec::new();
            for child in built {
                children.push(fret_ui_kit::land_child(&mut *pointer.cx, child));
            }
            children
        })
    }
}
