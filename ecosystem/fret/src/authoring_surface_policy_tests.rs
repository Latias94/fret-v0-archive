const ROOT: &str = include_str!("lib.rs");
const APP_PRELUDE: &str = include_str!("app/prelude.rs");

fn module_body(source: &'static str, marker: &str) -> &'static str {
    let start = source
        .find(marker)
        .unwrap_or_else(|| panic!("missing module marker: {marker}"));
    let body_start = start + marker.len();
    let mut depth = 1usize;

    for (offset, byte) in source.as_bytes()[body_start..].iter().enumerate() {
        match *byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return &source[body_start..body_start + offset];
                }
            }
            _ => {}
        }
    }

    panic!("unterminated module marker: {marker}");
}

#[test]
fn root_exports_the_vnext_control_plane_from_its_owners() {
    assert!(ROOT.contains(
        "pub use fret_runtime::{Entity, Extension, ExtensionPoint, Resource, Subscription, Task, UpdateCx};"
    ));
    assert!(
        ROOT.contains("pub use fret_ui::{ComponentCx, IntoElement, RenderOnce, View, ViewCx};")
    );
    assert!(!ROOT.contains("pub use fret_runtime::*;"));
    assert!(!ROOT.contains("pub use fret_ui::*;"));
    assert!(!ROOT.contains("ui_integration"));
    assert!(!ROOT.contains("CodeLease"));
}

#[test]
fn component_context_is_not_an_alias_for_the_legacy_element_context() {
    assert!(!ROOT.contains("pub type ComponentCx<'a> = fret_ui::ElementContext<'a>;"));
    assert!(
        ROOT.contains("pub use fret_ui::{ComponentCx, IntoElement, RenderOnce, View, ViewCx};")
    );
}

#[test]
fn vnext_composition_helpers_stay_on_a_focused_module() {
    let authoring = module_body(ROOT, "pub mod authoring {");
    assert!(authoring.contains("pub use fret_ui::{AuthoringError, Fragment, ParentElement};"));
    assert!(!authoring.contains("WindowUiRuntime"));
    assert!(!authoring.contains("ElementContext"));
}

#[test]
fn external_sources_export_only_the_safe_submission_surface() {
    let sources = module_body(ROOT, "pub mod sources {");
    for required in [
        "ByteChannelSender",
        "ByteChannelSource",
        "SourceSubmitError",
        "SourceSubmitErrorKind",
        "byte_channel",
    ] {
        assert!(
            sources.contains(required),
            "missing safe source noun: {required}"
        );
    }
    for internal in [
        "SourceActivation",
        "SourceCodec",
        "SourceDescriptor",
        "SourceReceiver",
        "SubscriptionIngress",
        "SubscriptionTicket",
    ] {
        assert!(
            !sources.contains(internal),
            "leaked source noun: {internal}"
        );
    }
}

#[test]
fn crate_rustdoc_does_not_teach_the_frozen_authoring_generation() {
    let rustdoc = ROOT
        .lines()
        .take_while(|line| line.starts_with("//!") || line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(!rustdoc.contains("use fret::app::prelude::*"));
    assert!(!rustdoc.contains("AppUi<'_"));
    assert!(!rustdoc.contains("LocalState"));
    assert!(!rustdoc.contains("Getting started"));
}

#[test]
fn legacy_prelude_cannot_become_the_root_prelude_by_reexport() {
    assert!(APP_PRELUDE.contains("pub use"));
    assert!(!ROOT.contains("pub use app::prelude::*;"));
    assert!(!ROOT.contains("pub use crate::app::prelude::*;"));
}
