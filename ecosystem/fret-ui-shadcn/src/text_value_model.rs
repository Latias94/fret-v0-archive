use fret_runtime::Model;

/// Converts an authoring-time value into a temporary text model handle.
///
/// Recipes immediately reduce the returned handle to `ModelId`; they never retain the strong
/// handle in declarative state.
pub trait IntoTextValueModel {
    fn into_text_value_model(self) -> Model<String>;
}

impl IntoTextValueModel for Model<String> {
    fn into_text_value_model(self) -> Model<String> {
        self
    }
}

impl IntoTextValueModel for &Model<String> {
    fn into_text_value_model(self) -> Model<String> {
        self.clone()
    }
}
