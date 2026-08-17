use fret_ui::authoring::{
    ActionFailure, ActivateOutcome, Element, ElementLoweringCx, ElementOutput, Listener,
    OverlayDismissReason,
};
use fret_ui::{IntoElement, authoring};

/// Design-system-neutral modal dialog composition.
///
/// The trigger stays in the ordinary Window layer. While open, the backdrop and content are
/// lowered into publication-owned overlay roots. The retained UI product keeps only the
/// runtime-issued dismissal handler identifier; author code remains owned by the publication.
pub struct Dialog<T, B, C> {
    open: bool,
    dismiss_on_escape: bool,
    dismiss_on_outside_press: bool,
    trigger: T,
    backdrop: B,
    content: C,
    on_dismiss: Option<Listener<OverlayDismissReason, Result<ActivateOutcome, ActionFailure>>>,
}

/// Compose a controlled modal dialog from neutral trigger, backdrop, and content elements.
pub fn dialog<T, B, C>(open: bool, trigger: T, backdrop: B, content: C) -> Dialog<T, B, C>
where
    T: IntoElement,
    B: IntoElement,
    C: IntoElement,
{
    Dialog::new(open, trigger, backdrop, content)
}

impl<T, B, C> Dialog<T, B, C>
where
    T: IntoElement,
    B: IntoElement,
    C: IntoElement,
{
    pub fn new(open: bool, trigger: T, backdrop: B, content: C) -> Self {
        Self {
            open,
            dismiss_on_escape: true,
            dismiss_on_outside_press: true,
            trigger,
            backdrop,
            content,
            on_dismiss: None,
        }
    }

    pub fn dismiss_on_escape(mut self, dismiss: bool) -> Self {
        self.dismiss_on_escape = dismiss;
        self
    }

    pub fn dismiss_on_outside_press(mut self, dismiss: bool) -> Self {
        self.dismiss_on_outside_press = dismiss;
        self
    }

    pub fn on_dismiss(
        mut self,
        listener: Listener<OverlayDismissReason, Result<ActivateOutcome, ActionFailure>>,
    ) -> Self {
        self.on_dismiss = Some(listener);
        self
    }
}

impl<T, B, C> IntoElement for Dialog<T, B, C>
where
    T: IntoElement,
    B: IntoElement,
    C: IntoElement,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<T, B, C> Element for Dialog<T, B, C>
where
    T: IntoElement,
    B: IntoElement,
    C: IntoElement,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let Self {
            open,
            dismiss_on_escape,
            dismiss_on_outside_press,
            trigger,
            backdrop,
            content,
            on_dismiss,
        } = self;

        let mut overlay = authoring::overlay::publication_overlay(open, trigger, backdrop, content)
            .dismiss_on_escape(dismiss_on_escape)
            .dismiss_on_outside_press(dismiss_on_outside_press);
        if let Some(listener) = on_dismiss {
            overlay = overlay.on_dismiss(listener);
        }
        overlay.lower(cx, output);
    }
}

pub use fret_ui::authoring::OverlayDismissReason as DialogDismissReason;
