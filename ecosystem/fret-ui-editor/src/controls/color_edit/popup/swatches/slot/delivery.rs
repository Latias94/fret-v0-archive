use fret_runtime::Model;
use fret_ui::{ElementContext, GlobalElementId, UiTree};

use super::super::super::super::drag_drop::{ColorDragDropStore, take_delivered_color_drop};
use super::super::super::super::{
    ColorEditDragDropOptions, ColorEditPaletteEntry, ColorEditPaletteSlotDrop,
    OnColorEditPaletteSlotDrop,
};

pub(super) struct PresetSwatchDropDeliveryArgs {
    pub(super) index: usize,
    pub(super) entry: ColorEditPaletteEntry,
    pub(super) enabled: bool,
    pub(super) drag_drop_options: ColorEditDragDropOptions,
    pub(super) drag_drop_store: Model<ColorDragDropStore>,
    pub(super) swatch_id: GlobalElementId,
    pub(super) on_palette_slot_drop: Option<OnColorEditPaletteSlotDrop>,
}

pub(super) fn deliver_preset_swatch_drop(
    cx: &mut ElementContext<'_>,
    args: PresetSwatchDropDeliveryArgs,
) {
    if !args.enabled || !args.drag_drop_options.enabled {
        return;
    }

    let Some(on_palette_slot_drop) = args.on_palette_slot_drop else {
        return;
    };

    let Some(payload) = take_delivered_color_drop(cx, &args.drag_drop_store, args.swatch_id) else {
        return;
    };

    let event = ColorEditPaletteSlotDrop::new(args.index, args.entry, payload);
    let mut ui = UiTree::new();
    ui.set_window(cx.window);
    ui.invoke_action(cx.app, cx.window, args.swatch_id, |action_cx| {
        on_palette_slot_drop(action_cx, event);
        action_cx.request_redraw();
    });
}
