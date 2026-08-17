//! Publication-owned overlay lowering used by neutral ecosystem primitives.

use super::{
    ActionFailure, ActivateOutcome, Element, ElementLoweringCx, ElementOutput, IntoElement,
    Listener, OverlayDismissReason, WindowOverlayLowering,
};

/// Hidden mechanism carrier for one modal overlay pair.
///
/// The trigger remains in the base layer. An open overlay contributes a backdrop barrier layer and
/// a separate content layer whose root owns the typed dismissal handler. No callback or author
/// value is retained by the UI product; only runtime-issued handler bindings survive publication.
#[doc(hidden)]
pub struct PublicationOverlay<T, B, C> {
    open: bool,
    dismiss_on_escape: bool,
    dismiss_on_outside_press: bool,
    trigger: T,
    backdrop: B,
    content: C,
    on_dismiss: Option<Listener<OverlayDismissReason, Result<ActivateOutcome, ActionFailure>>>,
}

#[doc(hidden)]
pub fn publication_overlay<T, B, C>(
    open: bool,
    trigger: T,
    backdrop: B,
    content: C,
) -> PublicationOverlay<T, B, C>
where
    T: IntoElement,
    B: IntoElement,
    C: IntoElement,
{
    PublicationOverlay {
        open,
        dismiss_on_escape: true,
        dismiss_on_outside_press: true,
        trigger,
        backdrop,
        content,
        on_dismiss: None,
    }
}

impl<T, B, C> PublicationOverlay<T, B, C> {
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

impl<T, B, C> IntoElement for PublicationOverlay<T, B, C>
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

impl<T, B, C> Element for PublicationOverlay<T, B, C>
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

        let restore_focus_scope = cx.current_id();
        let mut trigger_elements = Vec::new();
        {
            let build = &mut *cx.build;
            cx.elements
                .framework_scope("fret-ui.publication-overlay.trigger.v1", |elements| {
                    ElementLoweringCx::new(elements, build)
                        .lower_current(trigger, &mut trigger_elements);
                });
        }
        output.emit(cx.element(
            crate::element::ElementKind::Stack(crate::element::StackProps::default()),
            trigger_elements,
        ));

        if !open || cx.has_failed() {
            return;
        }

        let mut backdrop_root = None;
        let mut backdrop_elements = Vec::new();
        {
            let build = &mut *cx.build;
            cx.elements
                .framework_scope("fret-ui.publication-overlay.backdrop.v1", |elements| {
                    backdrop_root = Some(elements.root_id());
                    elements.framework_scope(
                        "fret-ui.publication-overlay.backdrop-content.v1",
                        |elements| {
                            ElementLoweringCx::new(elements, build)
                                .lower_current(backdrop, &mut backdrop_elements);
                        },
                    );
                });
        }
        if cx.has_failed() {
            return;
        }

        let mut content_root = None;
        let build = &mut *cx.build;
        cx.elements
            .framework_scope("fret-ui.publication-overlay.content.v1", |elements| {
                let root = elements.root_id();
                content_root = Some(root);
                let overlay_index = {
                    let mut overlay_cx = ElementLoweringCx::new(elements, build);
                    let overlay_index = overlay_cx.reserve_overlay(WindowOverlayLowering {
                        backdrop_root: backdrop_root
                            .expect("an open publication overlay lowered its backdrop root"),
                        backdrop_elements,
                        content_root: root,
                        content_elements: Vec::new(),
                        restore_focus_scope,
                        dismiss_on_escape: dismiss_on_escape && on_dismiss.is_some(),
                        dismiss_on_outside_press: dismiss_on_outside_press && on_dismiss.is_some(),
                    });
                    if let Some(listener) = on_dismiss {
                        overlay_cx.bind_overlay_dismiss_listener(listener);
                    }
                    overlay_index
                };
                let mut content_elements = Vec::new();
                elements.framework_scope(
                    "fret-ui.publication-overlay.content-body.v1",
                    |elements| {
                        ElementLoweringCx::new(elements, build)
                            .lower_current(content, &mut content_elements);
                    },
                );
                build.overlays[overlay_index].content_elements = content_elements;
            });
        debug_assert!(content_root.is_some());
    }
}
