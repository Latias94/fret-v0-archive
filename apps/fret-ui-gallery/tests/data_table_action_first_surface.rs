#[test]
fn data_table_selection_snippets_keep_action_first_surface() {
    for source in [
        include_str!("../src/ui/snippets/data_table/basic_demo.rs"),
        include_str!("../src/ui/snippets/data_table/guide_demo.rs"),
    ] {
        assert!(
            source.contains("cx.actions().handle::<act::ToggleAllPageRows>"),
            "data_table snippets should register header select-all through the capability-scoped action surface"
        );
        assert!(
            source.contains("cx.actions().handle_payload::<act::ToggleRowSelected>"),
            "data_table snippets should register row selection through the capability-scoped payload action surface"
        );
        assert!(
            source.contains("action_cx.read_model(&state"),
            "data_table snippets should read the captured table handle through the action context"
        );
        assert!(
            source.contains(".update_model(&state"),
            "data_table snippets should update the captured table handle through the action context"
        );
        assert!(
            source.contains(".action(act::ToggleAllPageRows)"),
            "data_table snippets should bind the header checkbox through `.action(...)`"
        );
        assert!(
            source.contains(".action(act::ToggleRowSelected)"),
            "data_table snippets should bind row checkboxes through `.action(...)`"
        );
        assert!(
            source.contains(".action_payload("),
            "data_table row checkboxes should keep row identity on `.action_payload(...)`"
        );
        assert!(
            !source.contains("command_on_command_for("),
            "data_table selection snippets should not teach a root command handler for selection"
        );
        assert!(
            !source.contains(".on_click(CommandId::new("),
            "data_table selection snippets should not fall back to command-id click handlers for selection"
        );
        for forbidden in [
            "cx.actions().models::<",
            "cx.actions().payload_models::<",
            "ModelStore",
            "with_models_mut",
            "fret::advanced",
        ] {
            assert!(
                !source.contains(forbidden),
                "data_table selection snippets reintroduced an action compatibility bridge: `{forbidden}`"
            );
        }
    }
}

#[test]
fn data_table_row_action_menus_keep_action_first_surface() {
    let basic = include_str!("../src/ui/snippets/data_table/basic_demo.rs");
    assert!(
        basic.contains(".action(act::CopyPaymentId)"),
        "basic data_table row actions should bind copy through `.action(...)`"
    );
    assert!(
        basic.contains(".action(act::ViewCustomer)"),
        "basic data_table row actions should bind customer view through `.action(...)`"
    );
    assert!(
        basic.contains(".action(act::ViewPaymentDetails)"),
        "basic data_table row actions should bind payment details through `.action(...)`"
    );
    assert!(
        !basic.contains(".on_select(CommandId::new("),
        "basic data_table row actions should not fall back to command-id menu handlers"
    );

    let guide = include_str!("../src/ui/snippets/data_table/guide_demo.rs");
    assert!(
        guide.contains(".action(act::EditRow)"),
        "guide data_table row actions should bind edit through `.action(...)`"
    );
    assert!(
        guide.contains(".action(act::CopyRow)"),
        "guide data_table row actions should bind copy through `.action(...)`"
    );
    assert!(
        guide.contains(".action(act::DeleteRow)"),
        "guide data_table row actions should bind delete through `.action(...)`"
    );
    assert!(
        !guide.contains(".on_select(CommandId::new("),
        "guide data_table row actions should not fall back to command-id menu handlers"
    );

    let rtl = include_str!("../src/ui/snippets/data_table/rtl_demo.rs");
    assert!(
        rtl.contains(".action(act::CopyPaymentId)"),
        "rtl data_table row actions should bind copy through `.action(...)`"
    );
    assert!(
        rtl.contains(".action(act::ViewCustomer)"),
        "rtl data_table row actions should bind customer view through `.action(...)`"
    );
    assert!(
        rtl.contains(".action(act::ViewPaymentDetails)"),
        "rtl data_table row actions should bind payment details through `.action(...)`"
    );
    assert!(
        !rtl.contains(".on_select(CommandId::new("),
        "rtl data_table row actions should not fall back to command-id menu handlers"
    );
}
