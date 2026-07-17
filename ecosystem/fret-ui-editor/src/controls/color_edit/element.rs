use fret_core::Color;
use fret_runtime::Model;
use fret_ui::ElementContext;
use fret_ui::element::AnyElement;

mod affordance;
mod frame;
mod keying;
mod test_ids;

use self::frame::color_edit_into_element_keyed;
use self::keying::color_edit_into_element;

use super::options::ColorEditOptions;

#[derive(Clone)]
pub struct ColorEdit {
    model: Model<Color>,
    options: ColorEditOptions,
}

impl ColorEdit {
    pub fn new(model: Model<Color>) -> Self {
        Self {
            model,
            options: ColorEditOptions::default(),
        }
    }

    pub fn options(mut self, options: ColorEditOptions) -> Self {
        self.options = options;
        self
    }

    #[track_caller]
    pub fn into_element(self, cx: &mut ElementContext<'_>) -> AnyElement {
        color_edit_into_element(self, cx)
    }

    fn into_element_keyed(self, cx: &mut ElementContext<'_>) -> AnyElement {
        color_edit_into_element_keyed(self, cx)
    }
}
