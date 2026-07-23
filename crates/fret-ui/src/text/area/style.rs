use fret_core::{Color, Corners, Edges, Px};

#[derive(Debug, Clone)]
pub struct TextAreaStyle {
    pub padding_x: Px,
    pub padding_y: Px,
    pub background: Color,
    pub border: Edges,
    pub border_color: Color,
    /// Border color applied when the textarea itself is focused and focus-visible is active.
    ///
    /// This aligns with shadcn/ui-style `focus-visible:border-ring` outcomes without requiring
    /// wrapper containers to own the textarea border.
    pub border_color_focused: Color,
    pub focus_ring: Option<crate::element::RingStyle>,
    pub corner_radii: Corners,
    pub text_color: Color,
    pub placeholder_color: Color,
    pub selection_color: Color,
    pub caret_color: Color,
    pub preedit_bg_color: Color,
    pub preedit_underline_color: Color,
}

impl Default for TextAreaStyle {
    fn default() -> Self {
        let border_color = Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.35,
        };
        Self {
            padding_x: Px(10.0),
            padding_y: Px(10.0),
            background: Color {
                r: 0.12,
                g: 0.12,
                b: 0.16,
                a: 1.0,
            },
            border: Edges::all(Px(1.0)),
            border_color,
            border_color_focused: border_color,
            focus_ring: None,
            corner_radii: Corners::all(Px(8.0)),
            text_color: Color {
                r: 0.92,
                g: 0.92,
                b: 0.92,
                a: 1.0,
            },
            placeholder_color: Color {
                r: 0.92,
                g: 0.92,
                b: 0.92,
                a: 0.5,
            },
            selection_color: Color {
                r: 0.24,
                g: 0.34,
                b: 0.52,
                a: 0.65,
            },
            caret_color: Color {
                r: 0.90,
                g: 0.90,
                b: 0.92,
                a: 1.0,
            },
            preedit_bg_color: Color {
                r: 0.24,
                g: 0.34,
                b: 0.52,
                a: 0.22,
            },
            preedit_underline_color: Color {
                r: 0.65,
                g: 0.82,
                b: 1.0,
                a: 0.95,
            },
        }
    }
}
