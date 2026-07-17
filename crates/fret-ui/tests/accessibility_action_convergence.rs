use fret_core::{
    AppWindowId, SemanticsAction, SemanticsActionOutcome, SemanticsActionRequest,
    SemanticsRevision, SemanticsTreeId,
};
use fret_runtime::Application;
use fret_ui::UiTree;

#[test]
fn accessibility_has_one_concrete_fail_closed_entry_point() {
    let _: fn(&mut UiTree, &mut Application, SemanticsActionRequest) -> SemanticsActionOutcome =
        UiTree::dispatch_accessibility_action;

    let mut app = Application::new();
    let mut tree = UiTree::new();
    let request = SemanticsActionRequest {
        window: AppWindowId::default(),
        tree: SemanticsTreeId::from_raw(1).expect("non-zero tree ID"),
        revision: SemanticsRevision::from_raw(1).expect("non-zero revision"),
        target: fret_core::NodeId::default(),
        action: SemanticsAction::Focus,
    };

    assert!(matches!(
        tree.dispatch_accessibility_action(&mut app, request),
        SemanticsActionOutcome::Rejected(_)
    ));
}
