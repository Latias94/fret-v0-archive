use std::sync::Arc;

use fret_core::{Color, Corners, Edges, Px, SemanticsRole};
use fret_ui::authoring::{
    ActionFailure, ActivateOutcome, Element, ElementLoweringCx, ElementOutput, Listener,
    OverlayDismissReason,
};
use fret_ui::element::{
    LayoutStyle, Length, MarginEdge, MarginEdges, ShadowLayerStyle, ShadowStyle, SizeStyle,
    SpacingEdges,
};
use fret_ui::{IntoElement, ParentElement};
use fret_ui_primitives::{container, dialog as primitive_dialog};

/// Visual tokens for the shadcn-aligned vNext Dialog shell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogTokens {
    pub scrim: Color,
    pub panel_background: Color,
    pub panel_border: Color,
    pub panel_border_width: Px,
    pub panel_radius: Px,
    pub panel_padding: Px,
    pub panel_max_width: Px,
    pub panel_shadow: ShadowStyle,
}

impl Default for DialogTokens {
    fn default() -> Self {
        let mut scrim = Color::from_srgb_hex_rgb(0x00_00_00);
        scrim.a = 0.5;
        let radii = Corners::all(Px(8.0));
        Self {
            scrim,
            panel_background: Color::from_srgb_hex_rgb(0xff_ff_ff),
            panel_border: Color::from_srgb_hex_rgb(0xe4_e4_e7),
            panel_border_width: Px(1.0),
            panel_radius: Px(8.0),
            panel_padding: Px(24.0),
            panel_max_width: Px(512.0),
            panel_shadow: ShadowStyle {
                primary: ShadowLayerStyle {
                    color: color_with_alpha(0x00_00_00, 0.10),
                    offset_x: Px(0.0),
                    offset_y: Px(10.0),
                    blur: Px(15.0),
                    spread: Px(-3.0),
                },
                secondary: Some(ShadowLayerStyle {
                    color: color_with_alpha(0x00_00_00, 0.10),
                    offset_x: Px(0.0),
                    offset_y: Px(4.0),
                    blur: Px(6.0),
                    spread: Px(-4.0),
                }),
                corner_radii: radii,
            },
        }
    }
}

fn color_with_alpha(rgb: u32, alpha: f32) -> Color {
    let mut color = Color::from_srgb_hex_rgb(rgb);
    color.a = alpha;
    color
}

/// shadcn/ui v4-aligned Dialog shell on the vNext publication path.
///
/// State remains controlled by the caller. The caller supplies the trigger and panel contents;
/// this recipe owns only the modal shell, chrome, semantics, and dismissal policy.
pub struct Dialog<T, C> {
    open: bool,
    trigger: T,
    content: C,
    tokens: DialogTokens,
    dismiss_on_escape: bool,
    dismiss_on_outside_press: bool,
    on_dismiss: Option<Listener<OverlayDismissReason, Result<ActivateOutcome, ActionFailure>>>,
    label: Option<Arc<str>>,
    backdrop_test_id: Arc<str>,
    content_test_id: Arc<str>,
}

/// Create a controlled shadcn-aligned Dialog shell.
pub fn dialog<T, C>(open: bool, trigger: T, content: C) -> Dialog<T, C>
where
    T: IntoElement,
    C: IntoElement,
{
    Dialog::new(open, trigger, content)
}

impl<T, C> Dialog<T, C>
where
    T: IntoElement,
    C: IntoElement,
{
    pub fn new(open: bool, trigger: T, content: C) -> Self {
        Self {
            open,
            trigger,
            content,
            tokens: DialogTokens::default(),
            dismiss_on_escape: true,
            dismiss_on_outside_press: true,
            on_dismiss: None,
            label: None,
            backdrop_test_id: Arc::from("dialog.overlay"),
            content_test_id: Arc::from("dialog.content"),
        }
    }

    pub fn tokens(mut self, tokens: DialogTokens) -> Self {
        self.tokens = tokens;
        self
    }

    pub fn label(mut self, label: impl Into<Arc<str>>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn backdrop_test_id(mut self, test_id: impl Into<Arc<str>>) -> Self {
        self.backdrop_test_id = test_id.into();
        self
    }

    pub fn content_test_id(mut self, test_id: impl Into<Arc<str>>) -> Self {
        self.content_test_id = test_id.into();
        self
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

impl<T, C> IntoElement for Dialog<T, C>
where
    T: IntoElement,
    C: IntoElement,
{
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<T, C> Element for Dialog<T, C>
where
    T: IntoElement,
    C: IntoElement,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        let Self {
            open,
            trigger,
            content,
            tokens,
            dismiss_on_escape,
            dismiss_on_outside_press,
            on_dismiss,
            label,
            backdrop_test_id,
            content_test_id,
        } = self;

        let backdrop = container()
            .fill()
            .background(tokens.scrim)
            .test_id(backdrop_test_id);
        let panel_layout = LayoutStyle {
            size: SizeStyle {
                width: Length::Fraction(1.0),
                max_width: Some(Length::Px(tokens.panel_max_width)),
                ..Default::default()
            },
            margin: MarginEdges::all(MarginEdge::Auto),
            ..Default::default()
        };
        let border = Edges::all(tokens.panel_border_width);
        let mut panel = container()
            .layout(panel_layout)
            .padding(SpacingEdges::all(tokens.panel_padding.into()))
            .background(tokens.panel_background)
            .border(border, tokens.panel_border)
            .rounded(tokens.panel_radius)
            .shadow(ShadowStyle {
                corner_radii: Corners::all(tokens.panel_radius),
                ..tokens.panel_shadow
            })
            .role(SemanticsRole::Dialog)
            .test_id(content_test_id);
        if let Some(label) = label {
            panel = panel.label(label);
        }
        let content = panel.child(content);

        let mut dialog = primitive_dialog(open, trigger, backdrop, content)
            .dismiss_on_escape(dismiss_on_escape)
            .dismiss_on_outside_press(dismiss_on_outside_press);
        if let Some(listener) = on_dismiss {
            dialog = dialog.on_dismiss(listener);
        }
        dialog.lower(cx, output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_york_defaults_match_the_pinned_dialog_shell_contract() {
        let tokens = DialogTokens::default();
        assert_eq!(tokens.scrim.a, 0.5);
        assert_eq!(tokens.panel_border_width, Px(1.0));
        assert_eq!(tokens.panel_radius, Px(8.0));
        assert_eq!(tokens.panel_padding, Px(24.0));
        assert_eq!(tokens.panel_max_width, Px(512.0));
    }

    #[test]
    fn vnext_dialog_recipe_does_not_import_the_frozen_ui_kit() {
        let source = include_str!("dialog_vnext.rs");
        let forbidden = ["fret_ui", "_kit"].concat();
        assert!(!source.contains(&forbidden));
    }
}
