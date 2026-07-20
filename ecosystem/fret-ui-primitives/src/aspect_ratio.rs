use fret_core::Px;
use fret_ui::authoring::ElementNode;
use fret_ui::element::{
    ContainerProps, ElementKind, InsetStyle, LayoutStyle, Length, Overflow, PositionStyle,
    SizeStyle,
};
use fret_ui::{ComponentCx, IntoElement, ParentElement, RenderOnce};

const FALLBACK_RATIO: f32 = 1.0;

/// A layout wrapper that preserves a fixed width-to-height ratio.
#[derive(Debug)]
pub struct AspectRatio<T> {
    ratio: f32,
    child: T,
    overflow: Overflow,
}

impl<T> AspectRatio<T>
where
    T: IntoElement,
{
    /// Wrap a child in a fixed width-to-height ratio.
    ///
    /// Zero, negative, or non-finite ratios normalize to a square.
    pub fn new(ratio: f32, child: T) -> Self {
        Self {
            ratio: normalize_ratio(ratio),
            child,
            overflow: Overflow::Visible,
        }
    }

    pub fn square(child: T) -> Self {
        Self::new(1.0, child)
    }

    /// Replace the ratio, normalizing invalid values to a square.
    pub fn ratio(mut self, ratio: f32) -> Self {
        self.ratio = normalize_ratio(ratio);
        self
    }

    pub fn overflow(mut self, overflow: Overflow) -> Self {
        self.overflow = overflow;
        self
    }
}

impl<T> RenderOnce for AspectRatio<T>
where
    T: IntoElement + 'static,
{
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<T> {
        let outer = outer_props(self.ratio, self.overflow);
        let content = content_props();

        ElementNode::new(ElementKind::Container(outer))
            .child(ElementNode::new(ElementKind::Container(content)).child(self.child))
    }
}

fn normalize_ratio(ratio: f32) -> f32 {
    if ratio.is_finite() && ratio > 0.0 {
        ratio
    } else {
        FALLBACK_RATIO
    }
}

fn outer_props(ratio: f32, overflow: Overflow) -> ContainerProps {
    ContainerProps {
        layout: LayoutStyle {
            size: SizeStyle {
                width: Length::Fill,
                ..Default::default()
            },
            overflow,
            position: PositionStyle::Relative,
            aspect_ratio: Some(ratio),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn content_props() -> ContainerProps {
    ContainerProps {
        layout: LayoutStyle {
            size: SizeStyle {
                width: Length::Fill,
                height: Length::Fill,
                ..Default::default()
            },
            position: PositionStyle::Absolute,
            inset: InsetStyle {
                top: Px(0.0).into(),
                right: Px(0.0).into(),
                bottom: Px(0.0).into(),
                left: Px(0.0).into(),
            },
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_ratios_fall_back_to_square() {
        for ratio in [0.0, -1.0, f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert_eq!(normalize_ratio(ratio), FALLBACK_RATIO);
        }
        assert_eq!(normalize_ratio(16.0 / 9.0), 16.0 / 9.0);
    }

    #[test]
    fn layout_props_pin_the_ratio_and_fill_the_content_host() {
        let outer = outer_props(16.0 / 9.0, Overflow::Clip);
        assert_eq!(outer.layout.size.width, Length::Fill);
        assert_eq!(outer.layout.position, PositionStyle::Relative);
        assert_eq!(outer.layout.overflow, Overflow::Clip);
        assert_eq!(outer.layout.aspect_ratio, Some(16.0 / 9.0));

        let content = content_props();
        assert_eq!(content.layout.size.width, Length::Fill);
        assert_eq!(content.layout.size.height, Length::Fill);
        assert_eq!(content.layout.position, PositionStyle::Absolute);
        assert_eq!(
            content.layout.inset,
            InsetStyle {
                top: Px(0.0).into(),
                right: Px(0.0).into(),
                bottom: Px(0.0).into(),
                left: Px(0.0).into(),
            }
        );
    }
}
