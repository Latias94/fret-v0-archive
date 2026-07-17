use std::sync::Arc;

use fret_authoring::UiWriter;
use fret_core::{AppWindowId, Px, Rect, TextOverflow, TextWrap};
use fret_runtime::Application;
use fret_ui::element::{AnyElement, ElementKind, Length};
use fret_ui::{ElementContext, elements};

use super::text::{tooltip_body_text, tooltip_text_with_options};
use crate::imui::{ResponseExt, TooltipOptions};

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

mod mount;
mod options;
mod text_role;
