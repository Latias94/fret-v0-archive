use fret_authoring::UiWriter;

use crate::controls::{
    AssetRefField, AxisDragValue, Checkbox, ColorEdit, DragValue, EditorThemePresetPicker,
    EnumSelect, FieldStatusBadge, IconButton, MiniSearchBox, NumericInput, Slider, TextAssistField,
    TextField, TransformEdit, Vec2Edit, Vec3Edit, Vec4Edit,
};
use crate::primitives::DragValueScalar;

use super::add_editor_element;

/// Adds a `TextField` control to an immediate-style authoring surface.
#[track_caller]
pub fn text_field(ui: &mut impl UiWriter<fret_runtime::Application>, control: TextField) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `Checkbox` control to an immediate-style authoring surface.
#[track_caller]
pub fn checkbox(ui: &mut impl UiWriter<fret_runtime::Application>, control: Checkbox) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `ColorEdit` control to an immediate-style authoring surface.
#[track_caller]
pub fn color_edit(ui: &mut impl UiWriter<fret_runtime::Application>, control: ColorEdit) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `DragValue` control to an immediate-style authoring surface.
#[track_caller]
pub fn drag_value<T>(ui: &mut impl UiWriter<fret_runtime::Application>, control: DragValue<T>)
where
    T: DragValueScalar + Default,
{
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds an `AxisDragValue` control to an immediate-style authoring surface.
#[track_caller]
pub fn axis_drag_value<T>(
    ui: &mut impl UiWriter<fret_runtime::Application>,
    control: AxisDragValue<T>,
) where
    T: DragValueScalar + Default,
{
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `NumericInput` control to an immediate-style authoring surface.
#[track_caller]
pub fn numeric_input<T>(ui: &mut impl UiWriter<fret_runtime::Application>, control: NumericInput<T>)
where
    T: Copy + Default + 'static,
{
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `Slider` control to an immediate-style authoring surface.
#[track_caller]
pub fn slider<T>(ui: &mut impl UiWriter<fret_runtime::Application>, control: Slider<T>)
where
    T: DragValueScalar + Default,
{
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds an `EnumSelect` control to an immediate-style authoring surface.
#[track_caller]
pub fn enum_select(ui: &mut impl UiWriter<fret_runtime::Application>, control: EnumSelect) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds an `AssetRefField` control to an immediate-style authoring surface.
#[track_caller]
pub fn asset_ref_field(ui: &mut impl UiWriter<fret_runtime::Application>, control: AssetRefField) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds an `EditorThemePresetPicker` control to an immediate-style authoring surface.
#[track_caller]
pub fn editor_theme_preset_picker(
    ui: &mut impl UiWriter<fret_runtime::Application>,
    control: EditorThemePresetPicker,
) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `MiniSearchBox` control to an immediate-style authoring surface.
#[track_caller]
pub fn mini_search_box(ui: &mut impl UiWriter<fret_runtime::Application>, control: MiniSearchBox) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `TextAssistField` control to an immediate-style authoring surface.
#[track_caller]
pub fn text_assist_field(
    ui: &mut impl UiWriter<fret_runtime::Application>,
    control: TextAssistField,
) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds an `IconButton` control to an immediate-style authoring surface.
#[track_caller]
pub fn icon_button(ui: &mut impl UiWriter<fret_runtime::Application>, control: IconButton) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `FieldStatusBadge` control to an immediate-style authoring surface.
#[track_caller]
pub fn field_status_badge(
    ui: &mut impl UiWriter<fret_runtime::Application>,
    control: FieldStatusBadge,
) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `Vec2Edit` control to an immediate-style authoring surface.
#[track_caller]
pub fn vec2_edit<T>(ui: &mut impl UiWriter<fret_runtime::Application>, control: Vec2Edit<T>)
where
    T: DragValueScalar + Default,
{
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `Vec3Edit` control to an immediate-style authoring surface.
#[track_caller]
pub fn vec3_edit<T>(ui: &mut impl UiWriter<fret_runtime::Application>, control: Vec3Edit<T>)
where
    T: DragValueScalar + Default,
{
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `Vec4Edit` control to an immediate-style authoring surface.
#[track_caller]
pub fn vec4_edit<T>(ui: &mut impl UiWriter<fret_runtime::Application>, control: Vec4Edit<T>)
where
    T: DragValueScalar + Default,
{
    add_editor_element(ui, move |cx| control.into_element(cx));
}

/// Adds a `TransformEdit` control to an immediate-style authoring surface.
#[track_caller]
pub fn transform_edit(ui: &mut impl UiWriter<fret_runtime::Application>, control: TransformEdit) {
    add_editor_element(ui, move |cx| control.into_element(cx));
}
