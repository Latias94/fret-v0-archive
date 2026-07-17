fn compact(source: &str) -> String {
    source.split_whitespace().collect()
}

#[test]
fn api_workbench_lite_demo_keeps_fixed_text_on_roles() {
    let source = include_str!("../src/api_workbench_lite_demo.rs");
    let source = compact(source);

    for needle in [
        "usefret_ui_kit::declarative::ElementContextThemeExtas_;",
        "fnapi_workbench_section_text<'a,Cx,T>(",
        "fnapi_workbench_readout_text<'a,Cx,T>(",
        "fnapi_workbench_code_label_text<'a,Cx,T>(",
        "fnapi_workbench_paragraph_text<'a,Cx,T>(",
        "text::section_chrome_label(cx,label)",
        "text::control_readout(cx,readout)",
        "text::code_label(cx,code)",
        "text::paragraph(cx,body)",
        "api_workbench_section_text(cx,\"APIWorkbenchLite\")",
        "api_workbench_paragraph_text(cx,\"First-contacttask:buildaPostman-liketoolonlyfromFret'spublicappsurface.\",)",
        "api_workbench_section_text(cx,\"FretAPIProbe\")",
        "api_workbench_readout_text(cx,\"Postman-likefirstcontact\")",
        "api_workbench_section_text(cx,\"ActivebaseURL\")",
        "api_workbench_code_label_text(cx,base_url)",
        "api_workbench_readout_text(cx,\"SQLite-backedrequesthistory\")",
        "api_workbench_readout_text(cx,\"Loadingsavedrequests...\").test_id(TEST_ID_HISTORY_LOADING)",
        "api_workbench_section_text(cx,\"Savedhistoryfailedtoload.\")",
        "api_workbench_readout_text(cx,err.to_string()).test_id(TEST_ID_HISTORY_ERROR)",
        "api_workbench_readout_text(cx,\"Nosavedrequestsyet.\").test_id(TEST_ID_HISTORY_EMPTY)",
    ] {
        assert!(
            source.contains(needle),
            "api workbench lite demo should keep fixed chrome/readout text on shared roles; missing `{needle}`"
        );
    }

    for needle in [
        "ui::text(\"APIWorkbenchLite\").font_semibold().text_base()",
        "ui::text(\"FretAPIProbe\").font_semibold()",
        "ui::text(\"Postman-likefirstcontact\").text_sm()",
        "ui::text(\"ActivebaseURL\").text_xs().font_semibold()",
        "ui::text(base_url).text_xs()",
        "ui::text(\"SQLite-backedrequesthistory\").text_xs()",
        "ui::text(\"Loadingsavedrequests...\").text_sm()",
        "ui::text(\"Savedhistoryfailedtoload.\").text_sm().font_semibold()",
        "ui::text(err.to_string()).text_sm()",
        "ui::text(\"Nosavedrequestsyet.\").text_sm()",
        "cx.elements()",
        "textasdecl_text",
        "theme:fret::style::ThemeSnapshot,",
    ] {
        assert!(
            !source.contains(needle),
            "api workbench lite demo should not render fixed chrome/readouts with local text policy; unexpected `{needle}`"
        );
    }
}

#[test]
fn api_workbench_lite_demo_uses_app_local_state_and_explicit_shadcn_imports() {
    let source = include_str!("../src/api_workbench_lite_demo.rs");
    let compact = compact(source);

    for needle in [
        "usefret::app::prelude::*;",
        "usefret::app::{LocalState,LocalStateTxn};",
        "MutationHandleActionExtas_",
        "usefret_ui_shadcn::facadeasshadcn;",
        "structWorkbenchLocals{method:LocalState<Option<Arc<str>>>,",
        "cx.actions().handle_managed::<act::SendRequest>",
        "cx.actions().handle_managed::<act::RetryLastRequest>",
        "LocalStateTxn::with_action(action_cx",
        "history_save_mutation.submit_action(action_cx,snapshot.clone())",
        "response_mutation.submit_action(action_cx,snapshot)",
        "history_save_mutation.retry_last_action(action_cx)",
        "response_mutation.retry_last_action(action_cx)",
        "action_cx.read_model(response_mutation.model(),|state|{state.input.is_some()&&!state.is_running()})",
        "cx.actions().handle_payload::<act::LoadCollection>",
        "cx.actions().handle_payload::<act::LoadHistory>",
        "cx.data().update_locals_after_mutation_completion(",
        "FretApp::new(\"api-workbench-lite\")",
    ] {
        assert!(
            compact.contains(needle),
            "api workbench lite demo should keep app local state and explicit shadcn imports; missing `{needle}`"
        );
    }

    for forbidden in [
        "advanced::prelude",
        "use fret::{FretApp",
        "use fret::{",
        "component::prelude",
        "KernelApp",
        "AppWindowId",
        "ViewElements",
        "LocalStateModelStoreExt",
        "LocalStateRawModelExt",
        "LocalStateElementContextExt",
        "host.models_mut()",
        "fret_runtime::ModelStore",
        "ApiWorkbenchModelStore",
        "ApiWorkbenchModelOwner",
        "LocalStateTxn::with_model_store",
        ".models::<act::",
        ".payload_models::<act::",
        "move |models, state|",
    ] {
        assert!(
            !source.contains(forbidden),
            "api workbench lite demo should not reintroduce broad, kernel-facing, or raw model access: `{forbidden}`"
        );
    }

    assert_eq!(
        source.matches("host.models_mut()").count(),
        0,
        "api workbench lite command availability should not reopen mutable host access"
    );
    assert_eq!(
        compact
            .matches("action_cx.read_model(response_mutation.model()")
            .count(),
        1,
        "api workbench lite command availability should use its read-only action capability"
    );
}
