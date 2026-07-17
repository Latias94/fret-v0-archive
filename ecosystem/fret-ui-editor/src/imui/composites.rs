use fret_authoring::UiWriter;
use fret_ui::ElementContext;
use fret_ui::element::AnyElement;

use crate::composites::{
    GradientEditor, InspectorPanel, InspectorPanelCx, PropertyGrid, PropertyGridRowCx,
    PropertyGridVirtualized, PropertyGridVirtualizedRowCx, PropertyGroup, PropertyRow,
};

use super::add_editor_element;

/// Adds a `PropertyGroup` composite to an immediate-style authoring surface.
#[track_caller]
pub fn property_group(
    ui: &mut impl UiWriter<fret_runtime::Application>,
    composite: PropertyGroup,
    header_actions: impl FnOnce(&mut ElementContext<'_>) -> Option<AnyElement>,
    contents: impl FnOnce(&mut ElementContext<'_>) -> Vec<AnyElement>,
) {
    add_editor_element(ui, move |cx| {
        composite.into_element(cx, header_actions, contents)
    });
}

/// Adds a `PropertyRow` composite to an immediate-style authoring surface.
#[track_caller]
pub fn property_row(
    ui: &mut impl UiWriter<fret_runtime::Application>,
    composite: PropertyRow,
    label: impl FnOnce(&mut ElementContext<'_>) -> AnyElement,
    value: impl FnOnce(&mut ElementContext<'_>) -> AnyElement,
    actions: impl FnOnce(&mut ElementContext<'_>) -> Option<AnyElement>,
) {
    add_editor_element(ui, move |cx| {
        composite.into_element(cx, label, value, actions)
    });
}

/// Adds a `PropertyGrid` composite to an immediate-style authoring surface.
#[track_caller]
pub fn property_grid(
    ui: &mut impl UiWriter<fret_runtime::Application>,
    composite: PropertyGrid,
    rows: impl FnOnce(&mut ElementContext<'_>, PropertyGridRowCx) -> Vec<AnyElement>,
) {
    add_editor_element(ui, move |cx| composite.into_element(cx, rows));
}

/// Adds a `GradientEditor` composite to an immediate-style authoring surface.
#[track_caller]
pub fn gradient_editor(
    ui: &mut impl UiWriter<fret_runtime::Application>,
    composite: GradientEditor,
) {
    add_editor_element(ui, move |cx| composite.into_element(cx));
}

/// Adds a `PropertyGridVirtualized` composite to an immediate-style authoring surface.
#[track_caller]
pub fn property_grid_virtualized(
    ui: &mut impl UiWriter<fret_runtime::Application>,
    composite: PropertyGridVirtualized,
    len: usize,
    key_at: impl FnMut(usize) -> fret_ui::ItemKey + 'static,
    row_at: impl FnMut(&mut ElementContext<'_>, usize, PropertyGridVirtualizedRowCx) -> AnyElement
    + 'static,
) {
    add_editor_element(ui, move |cx| {
        composite.into_element(cx, len, key_at, row_at)
    });
}

/// Adds an `InspectorPanel` composite to an immediate-style authoring surface.
#[track_caller]
pub fn inspector_panel(
    ui: &mut impl UiWriter<fret_runtime::Application>,
    composite: InspectorPanel,
    toolbar: impl FnOnce(&mut ElementContext<'_>, &InspectorPanelCx) -> Vec<AnyElement>,
    contents: impl FnOnce(&mut ElementContext<'_>, &InspectorPanelCx) -> Vec<AnyElement>,
) {
    add_editor_element(ui, move |cx| composite.into_element(cx, toolbar, contents));
}
