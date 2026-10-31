use super::*;

fn assert_preview_label(rendered: &RenderedGalleryPage, preview: &str, label: &str) {
    let snapshot = rendered.state.ui.semantics_snapshot().expect("current semantics");
    let root = node_by_test_id(snapshot, preview).id;
    assert!(
        snapshot.nodes.iter().any(|node| {
            node.label.as_deref() == Some(label)
                && rendered.state.ui.is_descendant(root, node.id)
        }),
        "expected {label:?} inside {preview} after publication"
    );
}

#[test]
fn controlled_selection_and_both_open_controls_survive_republication() {
    let mut rendered = render_gallery_page_with_bootstrapped_app(PAGE_SIDEBAR);
    let preview = "ui-gallery-sidebar-controlled";
    for value in ["sales-marketing", "travel", "design-engineering"] {
        let target = format!("ui-gallery-sidebar-controlled-item-{value}");
        scroll_test_id_into_gallery_viewport(&mut rendered, &target);
        click_test_id_center(&mut rendered, &target);
        assert_preview_label(&rendered, preview, &format!("selected={value}"));
        render_gallery_frame(&mut rendered);
        assert_preview_label(&rendered, preview, &format!("selected={value}"));
    }

    let toggle = "ui-gallery-sidebar-controlled-toggle";
    scroll_test_id_into_gallery_viewport(&mut rendered, toggle);
    assert_preview_label(&rendered, preview, "open=true");
    click_test_id_center(&mut rendered, toggle);
    settle_gallery_frames(&mut rendered, 16);
    assert_preview_label(&rendered, preview, "open=false");
    assert!(
        visual_bounds_by_test_id(&rendered, "ui-gallery-sidebar-controlled-sidebar")
            .size.width.0 <= 8.0
    );

    let trigger = "ui-gallery-sidebar-controlled-trigger";
    scroll_test_id_into_gallery_viewport(&mut rendered, trigger);
    click_test_id_center(&mut rendered, trigger);
    settle_gallery_frames(&mut rendered, 16);
    assert_preview_label(&rendered, preview, "open=true");
    assert_preview_label(&rendered, preview, "selected=design-engineering");
    assert!(
        visual_bounds_by_test_id(&rendered, "ui-gallery-sidebar-controlled-sidebar")
            .size.width.0 >= 180.0
    );
}

#[test]
fn rtl_selection_republishes_without_mutating_the_controlled_sibling() {
    let mut rendered = render_gallery_page_with_bootstrapped_app(PAGE_SIDEBAR);
    for value in ["documentation", "settings", "playground"] {
        let target = format!("ui-gallery-sidebar-rtl-item-{value}");
        scroll_test_id_into_gallery_viewport(&mut rendered, &target);
        click_test_id_center(&mut rendered, &target);
        assert_preview_label(&rendered, "ui-gallery-sidebar-rtl", &format!("active={value}"));
        assert_preview_label(
            &rendered,
            "ui-gallery-sidebar-controlled",
            "selected=design-engineering",
        );
    }
}

#[test]
fn mobile_external_toggle_selection_and_escape_restore_the_current_trigger() {
    let mut rendered = render_gallery_page_with_bootstrapped_app(PAGE_SIDEBAR);
    let preview = "ui-gallery-sidebar-mobile-content";
    let item = "ui-gallery-sidebar-mobile-item-documentation";
    let external = "ui-gallery-sidebar-mobile-external-toggle";
    scroll_test_id_into_gallery_viewport(&mut rendered, external);
    assert_preview_label(&rendered, preview, "open_mobile=false");
    assert!(visual_bounds_by_test_id_if_present(&rendered, item).is_none());

    for (opener, previous_selection, selection) in [
        (external, "playground", "documentation"),
        ("ui-gallery-sidebar-mobile-trigger", "documentation", "playground"),
    ] {
        click_test_id_center(&mut rendered, opener);
        settle_gallery_frames(&mut rendered, 20);
        assert_preview_label(&rendered, preview, "open_mobile=true");
        assert_preview_label(&rendered, preview, &format!("selected={previous_selection}"));
        let target = format!("ui-gallery-sidebar-mobile-item-{selection}");
        click_test_id_center(&mut rendered, &target);
        assert_preview_label(&rendered, preview, &format!("selected={selection}"));
        rendered.state.ui.dispatch_event(
            &mut rendered.app,
            &mut rendered.services,
            &Event::KeyDown {
                key: fret_core::KeyCode::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            },
        );
        settle_gallery_frames(&mut rendered, 20);
        assert_preview_label(&rendered, preview, "open_mobile=false");
        assert_preview_label(&rendered, preview, &format!("selected={selection}"));
        assert!(visual_bounds_by_test_id_if_present(&rendered, item).is_none());
        assert!(visual_bounds_by_test_id_if_present(&rendered, &target).is_none());
        let snapshot = rendered.state.ui.semantics_snapshot().expect("closed semantics");
        assert_eq!(rendered.state.ui.focus(), Some(node_by_test_id(snapshot, opener).id));
    }
}
