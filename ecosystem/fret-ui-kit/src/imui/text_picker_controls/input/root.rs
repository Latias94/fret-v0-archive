use fret_ui::ElementContext;
use fret_ui::element::{AnyElement, ContainerProps, Length};

pub(super) fn build_text_picker_input_root_container(
    cx: &mut ElementContext<'_>,
    input_element: AnyElement,
) -> AnyElement {
    let mut props = ContainerProps::default();
    props.layout.size.width = Length::Fill;
    props.layout.size.height = Length::Auto;

    cx.container(props, |_cx| vec![input_element])
}
