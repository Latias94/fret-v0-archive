use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use fret_core::{Color, Px};
use fret_ui::element::{
    LayoutStyle, Length, Overflow, SizeStyle, VirtualListKeyCacheMode, VirtualListOptions,
};
use fret_ui::scroll::VirtualListScrollHandle;
use fret_ui::{ActivateOutcome, IntoElement, ItemKey, ParentElement, ScrollStrategy, View, ViewCx};
use fret_ui_primitives::{column, container, pressable, row, text};

use super::fixed_height;
use crate::report::{ScrollSnapshot, VirtualSnapshot};

pub(crate) const VIEWPORT_HEIGHT: f32 = 440.0;

pub(crate) struct Signals {
    pub logical_rows: usize,
    pub handle: VirtualListScrollHandle,
    pub authored_indices: RefCell<Vec<usize>>,
    pub row_builds_total: Cell<u64>,
    pub renders: Cell<u64>,
}

impl Signals {
    pub fn new(logical_rows: usize) -> Self {
        Self {
            logical_rows,
            handle: VirtualListScrollHandle::new(),
            authored_indices: RefCell::new(Vec::new()),
            row_builds_total: Cell::new(0),
            renders: Cell::new(0),
        }
    }

    pub fn snapshot(&self, panel_updates: u64) -> VirtualSnapshot {
        VirtualSnapshot {
            logical_rows: self.logical_rows,
            scroll: ScrollSnapshot::capture(self.handle.base_handle()),
            authored_indices: self.authored_indices.borrow().clone(),
            row_builds_total: self.row_builds_total.get(),
            panel_updates,
        }
    }
}

pub(crate) struct Panel {
    keys: Arc<[ItemKey]>,
    signals: Rc<Signals>,
}

impl Panel {
    pub(super) fn new(signals: Rc<Signals>) -> Self {
        Self {
            keys: (0..signals.logical_rows)
                .map(|index| index as ItemKey + 1)
                .collect(),
            signals,
        }
    }
}

impl View for Panel {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.signals.renders.set(self.signals.renders.get() + 1);
        self.signals.authored_indices.borrow_mut().clear();
        let mut options = VirtualListOptions::fixed(Px(22.0), 2);
        options.items_revision = 1;
        options.key_cache = VirtualListKeyCacheMode::VisibleOnly;
        let observed = Rc::clone(&self.signals);
        let list = cx.virtual_list(
            Arc::clone(&self.keys),
            options,
            &self.signals.handle,
            move |index, key| {
                assert_eq!(key, index as ItemKey + 1);
                observed.authored_indices.borrow_mut().push(index);
                observed
                    .row_builds_total
                    .set(observed.row_builds_total.get() + 1);
                container()
                    .layout(fixed_height(22.0))
                    .background(Color::from_srgb_hex_rgb(if index.is_multiple_of(2) {
                        0x222936
                    } else {
                        0x293140
                    }))
                    .child(
                        text(format!("Virtual row {index:05}"))
                            .color(Color::from_srgb_hex_rgb(0x3dbb99)),
                    )
            },
        );
        let button = LayoutStyle {
            size: SizeStyle {
                width: Length::Px(Px(160.0)),
                height: Length::Px(Px(40.0)),
                ..Default::default()
            },
            ..Default::default()
        };
        container().layout(fixed_height(480.0)).child(
            column().fill().children((
                row().layout(fixed_height(40.0)).children((
                    pressable()
                        .layout(button)
                        .test_id("probe.virtual.end")
                        .on_activate(cx.listener(|view, _, _| {
                            view.signals.handle.scroll_to_bottom();
                            Ok(ActivateOutcome::none())
                        }))
                        .child(text("End results")),
                    pressable()
                        .layout(button)
                        .test_id("probe.virtual.start")
                        .on_activate(cx.listener(|view, _, _| {
                            view.signals.handle.scroll_to_item(0, ScrollStrategy::Start);
                            Ok(ActivateOutcome::none())
                        }))
                        .child(text("Start results")),
                )),
                container()
                    .layout(LayoutStyle {
                        overflow: Overflow::Clip,
                        ..fixed_height(VIEWPORT_HEIGHT)
                    })
                    .child(list),
            )),
        )
    }
}
