use fret_runtime::Model;

/// Narrow interop bridge for multiline widgets that still own a `Model<String>` recipe field.
///
/// Single-line text recipes borrow their application- or View-owned model at public entry points.
/// `Textarea` remains on this bridge until `TextAreaProps` is converted to the same non-owning
/// retained binding contract.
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
