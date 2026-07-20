use fret_core::Px;
use fret_ui::authoring::ElementNode;
use fret_ui::element::{
    ElementKind, InsetStyle, LayoutStyle, Length, OpacityProps, Overflow, PositionStyle,
    SemanticsProps, SizeStyle,
};
use fret_ui::{ComponentCx, IntoElement, ParentElement, RenderOnce};

/// Keeps content in the accessibility tree while clipping it from visual presentation.
#[derive(Debug)]
pub struct VisuallyHidden<T> {
    child: T,
}

impl<T> VisuallyHidden<T>
where
    T: IntoElement,
{
    pub fn new(child: T) -> Self {
        Self { child }
    }
}

impl<T> RenderOnce for VisuallyHidden<T>
where
    T: IntoElement + 'static,
{
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<T> {
        let semantics = semantics_props();
        let hidden_paint = hidden_paint_props();

        ElementNode::new(ElementKind::Semantics(semantics))
            .child(ElementNode::new(ElementKind::Opacity(hidden_paint)).child(self.child))
    }
}

fn hidden_paint_props() -> OpacityProps {
    OpacityProps {
        opacity: 0.0,
        ..Default::default()
    }
}

fn semantics_props() -> SemanticsProps {
    SemanticsProps {
        layout: LayoutStyle {
            size: SizeStyle {
                width: Length::Px(Px(1.0)),
                height: Length::Px(Px(1.0)),
                ..Default::default()
            },
            overflow: Overflow::Clip,
            position: PositionStyle::Absolute,
            inset: InsetStyle {
                top: Px(0.0).into(),
                left: Px(0.0).into(),
                ..Default::default()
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
    fn semantics_are_clipped_to_one_pixel_without_removing_the_subtree() {
        let props = semantics_props();
        assert_eq!(props.layout.size.width, Length::Px(Px(1.0)));
        assert_eq!(props.layout.size.height, Length::Px(Px(1.0)));
        assert_eq!(props.layout.overflow, Overflow::Clip);
        assert_eq!(props.layout.position, PositionStyle::Absolute);
        assert_eq!(props.layout.inset.top, Px(0.0).into());
        assert_eq!(props.layout.inset.left, Px(0.0).into());

        assert_eq!(hidden_paint_props().opacity, 0.0);
    }
}
