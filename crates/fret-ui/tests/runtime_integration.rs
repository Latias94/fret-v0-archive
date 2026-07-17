use fret_runtime::Application;
use fret_ui::{ElementContext, UiTree};

fn accepts_concrete_tree(_: &UiTree) {}

fn accepts_concrete_element_context(_: &mut ElementContext<'_>) {}

#[test]
fn ui_types_bind_to_the_portable_application_without_a_host_parameter() {
    let mut app = Application::new();
    let mut tree = UiTree::new();

    accepts_concrete_tree(&tree);
    tree.publish_window_runtime_snapshots(&mut app);

    let _ = accepts_concrete_element_context;
}
