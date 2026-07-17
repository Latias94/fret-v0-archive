use super::super::{DragSourceOptions, DropTargetOptions, ResponseExt};
use super::{drag_source_with_options, drop_target_with_options};

use fret_authoring::UiWriter;
use fret_runtime::Application;
use fret_ui::ElementContext;
use fret_ui::element::AnyElement;

struct TestWriter<'cx, 'a> {
    cx: &'cx mut ElementContext<'a>,
    out: &'cx mut Vec<AnyElement>,
}

impl<'cx, 'a> UiWriter<Application> for TestWriter<'cx, 'a> {
    fn with_cx_mut<R>(&mut self, f: impl FnOnce(&mut ElementContext<'_>) -> R) -> R {
        f(self.cx)
    }

    fn add(&mut self, element: AnyElement) {
        self.out.push(element);
    }
}

mod source;
mod target;
