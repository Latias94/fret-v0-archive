use fret_ui::authoring::{ElementLoweringCx, ElementOutput, children};
use fret_ui::element::{ElementKind, LayoutStyle, Length, SemanticsDecoration};

pub(crate) fn emit<C>(
    kind: ElementKind,
    semantics: Option<SemanticsDecoration>,
    children: C,
    cx: &mut ElementLoweringCx<'_, '_, '_>,
    output: &mut ElementOutput<'_>,
) where
    C: children::Children,
{
    let mut lowered = Vec::new();
    children.lower(cx, &mut lowered);
    let element = cx.element(kind, lowered);
    output.emit(match semantics {
        Some(semantics) => element.attach_semantics(semantics),
        None => element,
    });
}

pub(crate) fn fill(mut layout: LayoutStyle) -> LayoutStyle {
    layout.size.width = Length::Fill;
    layout.size.height = Length::Fill;
    layout
}
