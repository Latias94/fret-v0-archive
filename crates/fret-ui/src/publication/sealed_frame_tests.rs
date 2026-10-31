use super::*;
use crate::declarative::frame::ElementInstance;
use crate::publication::{
    RetainedInventoryMode, WindowUiInventoryVisits, WindowUiProductInventoryGap,
};

#[test]
fn sealed_frame_normal_inventory_uses_exact_data_while_default_and_wrong_owner_keep_full_audits() {
    let (mut app, window, mut windows, bounds) = setup();
    let root = app.new_entity(ConditionalChild("sealed data")).unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "sealed data",
            root.clone(),
        )
        .unwrap();
    let product = current_product(&windows, &app, window);
    assert!(product.candidate.frame.data_proof().is_some());
    let mut full = WindowUiInventoryVisits::default();
    assert_eq!(
        product.retained_field_inventory(Some(&mut full)),
        WindowUiProductInventory::Complete
    );
    assert_eq!(full.frame_data_proof_uses, 0);
    assert_eq!(full.frame_data_full_audits, 1);
    assert!(full.frame_code_free_records > 0);
    assert_eq!(full.element_state_full_calls, 1);
    assert!(full.element_state_catalog_entries > 0);
    let mut fast = WindowUiInventoryVisits::default();
    assert_eq!(
        product.retained_field_inventory_for_normal_phase(Some(&mut fast)),
        WindowUiProductInventory::Complete
    );
    assert_eq!(
        fast,
        WindowUiInventoryVisits {
            tree_nodes: full.tree_nodes,
            frame_data_proof_uses: 1,
            element_state_normal_calls: 1,
            ..Default::default()
        }
    );

    let (mut other_app, other_window, mut other_windows, other_bounds) = setup();
    let other_root = other_app
        .new_entity(ConditionalChild("equal shape"))
        .unwrap();
    other_windows
        .publish_window(
            &mut other_app,
            &mut FakeUiServices,
            other_window,
            other_bounds,
            "sealed data",
            other_root.clone(),
        )
        .unwrap();
    let other = current_product(&other_windows, &other_app, other_window);
    assert!(other.candidate.frame.data_proof().is_some());
    let mut wrong = WindowUiInventoryVisits::default();
    assert_eq!(
        product.retained_field_inventory_with_frame_proof(
            Some(&mut wrong),
            other.candidate.frame.data_proof(),
            RetainedInventoryMode::Full,
        ),
        WindowUiProductInventory::Complete
    );
    assert_eq!(
        wrong, full,
        "a same-shaped foreign owner must execute the full audit"
    );

    let product = windows.current_product_mut(&app, window).unwrap().unwrap();
    let _ = product.candidate.frame.staging_mut();
    assert!(product.candidate.frame.data_proof().is_none());
    let mut revoked = WindowUiInventoryVisits::default();
    assert_eq!(
        product.retained_field_inventory_for_normal_phase(Some(&mut revoked)),
        WindowUiProductInventory::Complete
    );
    assert_eq!(
        revoked,
        WindowUiInventoryVisits {
            element_state_normal_calls: 1,
            element_state_full_calls: 0,
            element_state_catalog_entries: 0,
            ..full
        }
    );
    product
        .candidate
        .frame
        .seal_for_normal_phases(product.root, None);
    assert!(product.candidate.frame.data_proof().is_some());

    // Tree/state/catalog authority remains separate from immutable Frame data.
    let placements = std::mem::take(&mut product.placements);
    assert!(!placements.is_empty());
    assert!(product.candidate.frame.data_proof().is_some());
    assert_eq!(
        product.retained_field_inventory_for_normal_phase(None),
        product.retained_field_inventory(None)
    );
    assert_ne!(
        product.retained_field_inventory_for_normal_phase(None),
        WindowUiProductInventory::Complete
    );
    product.placements = placements;

    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
    other_windows
        .shutdown(&mut other_app, &mut FakeUiServices)
        .unwrap();
}

#[test]
fn revoked_frame_normal_inventory_keeps_static_pointer_rejection_and_primary_predicate_order() {
    let (mut app, window, mut windows, bounds) = setup();
    let root = app
        .new_entity(ConditionalChild("static rejection"))
        .unwrap();
    windows
        .publish_window(
            &mut app,
            &mut FakeUiServices,
            window,
            bounds,
            "static rejection",
            root.clone(),
        )
        .unwrap();
    let product = windows.current_product_mut(&app, window).unwrap().unwrap();
    assert!(product.candidate.frame.data_proof().is_some());
    let node = product.root;
    let saved = product
        .candidate
        .frame
        .instances
        .get(node)
        .unwrap()
        .instance
        .clone();
    *product
        .candidate
        .frame
        .staging_mut()
        .instances
        .instance_mut(node)
        .unwrap() = ElementInstance::SvgIcon(crate::element::SvgIconProps::new(
        crate::SvgSource::Static(b"<svg/>"),
    ));
    assert!(product.candidate.frame.data_proof().is_none());
    let mut visits = WindowUiInventoryVisits::default();
    assert_eq!(
        product.retained_field_inventory_for_normal_phase(Some(&mut visits)),
        WindowUiProductInventory::Incomplete(WindowUiProductInventoryGap::StaticPointer)
    );
    assert_eq!(visits.frame_data_proof_uses, 0);
    assert_eq!(visits.frame_data_full_audits, 1);
    assert_eq!(visits.frame_static_pointer_records, 1);
    assert_eq!(visits.frame_code_free_records, 0);
    assert_eq!(
        product.retained_field_inventory_for_normal_phase(None),
        product.retained_field_inventory(None)
    );
    *product
        .candidate
        .frame
        .staging_mut()
        .instances
        .instance_mut(node)
        .unwrap() = saved;
    windows.shutdown(&mut app, &mut FakeUiServices).unwrap();
}
