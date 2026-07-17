use fret_runtime::Application;
use fret_ui::UiTree;

#[test]
fn portable_ui_boundary_constructs_without_a_platform_or_renderer() {
    let app = Application::new();
    let tree = UiTree::new();

    fn assert_boundary(_: &Application, _: &UiTree) {}
    assert_boundary(&app, &tree);
}
