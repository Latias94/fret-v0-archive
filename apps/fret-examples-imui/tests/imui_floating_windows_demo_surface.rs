#[test]
fn imui_floating_windows_demo_uses_local_state_first_bindings() {
    let source = include_str!("../src/imui_floating_windows_demo.rs");
    let compact_source = source.split_whitespace().collect::<String>();

    for needle in [
        ".with_open(&open_a_state)",
        "action_cx.update_model(clicked_state.model(),",
        "a_overlap_clicked_state.paint(cx).value_or_default()",
        "combo_model_with_options(\"imui-float-demo.select.popup\",\"Mode\",&select_mode_state,",
    ] {
        assert!(
            compact_source.contains(&needle.split_whitespace().collect::<String>()),
            "imui_floating_windows_demo should stay on the LocalState-first IMUI surface; missing `{needle}`"
        );
    }

    for forbidden in [
        "UiActionHostLocalStateTxnExt",
        "LocalStateElementContextExt",
        "clone_model",
        "ModelStore",
        "models_mut(",
        ".paint_value_in(",
    ] {
        assert!(
            !source.contains(forbidden),
            "imui_floating_windows_demo should keep action writes capability-scoped: `{forbidden}`"
        );
    }
}
