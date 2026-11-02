use fret_docking::extension::{PANELS, PanelDescriptor};
use fret_runtime::{
    Application, ContributionMode, Extension, ExtensionError, ExtensionId,
    ExtensionPointCardinality, ExtensionPointError, ExtensionPointId, ExtensionPointOrdering,
    ExtensionVersion, LocalContributionKey, ResourceScopes,
};

#[test]
fn official_panel_point_has_one_stable_schema_and_scope() {
    assert_eq!(
        PANELS.id(),
        ExtensionPointId::from_u128(0x6672_6574_2e64_6f63_6b69_6e67_0000_0001)
    );
    assert_eq!(PANELS.diagnostic_name(), "fret.docking.panels");
    assert_eq!(PANELS.schema_version(), 1);
    assert_eq!(PANELS.scopes(), ResourceScopes::APP);
    assert_eq!(PANELS.cardinality(), ExtensionPointCardinality::Multiple);
    assert_eq!(
        PANELS.ordering(),
        ExtensionPointOrdering::DependencyThenPriorityThenExtensionId
    );
}

#[test]
fn schema_one_preserves_owned_titles_and_rejects_undeclared_content() {
    let descriptor = PanelDescriptor {
        title: "Inspector 🦀".into(),
    };
    let bytes = serde_json::to_vec(&descriptor).unwrap();
    assert_eq!(
        serde_json::from_slice::<PanelDescriptor>(&bytes).unwrap(),
        descriptor
    );
    assert!(
        serde_json::from_str::<PanelDescriptor>(r#"{"title":"Inspector","factory":"code"}"#)
            .is_err()
    );
}

#[test]
fn two_providers_can_share_a_local_key_and_title_without_sharing_identity() {
    let host = ExtensionId::from_u128(0x111);
    let providers = [ExtensionId::from_u128(0x222), ExtensionId::from_u128(0x333)];
    let local = LocalContributionKey::from_u128(1);
    let mut app = Application::new();
    let mut declaration =
        Extension::builder(host, "panel-host", ExtensionVersion::new(1, 0, 0)).unwrap();
    declaration.extension_point(local, PANELS).unwrap();
    let _ = app
        .install_extension(declaration.finish().unwrap())
        .unwrap();

    for provider in providers.into_iter().rev() {
        let mut extension =
            Extension::builder(provider, "panel-provider", ExtensionVersion::new(1, 0, 0)).unwrap();
        extension.required_dependency(host).unwrap();
        extension
            .contribute_app(
                local,
                PANELS,
                0,
                ContributionMode::Multiple,
                &PanelDescriptor {
                    title: "Inspector".into(),
                },
            )
            .unwrap();
        let _ = app.install_extension(extension.finish().unwrap()).unwrap();
    }
    let entries = app
        .extension_point_contributions(app.app_scope(), PANELS)
        .unwrap();
    assert_eq!(entries.len(), 2);
    for (entry, expected_provider) in entries.iter().zip(providers) {
        assert_eq!(entry.provider(), expected_provider);
        assert_eq!(entry.local_key(), local);
        assert_eq!(entry.point_id(), PANELS.id());
        assert_eq!(entry.decode(&app).unwrap().title, "Inspector");
    }
}

#[test]
fn incompatible_panel_schema_rejects_without_changing_the_live_declaration() {
    let mut app = Application::new();
    let key = LocalContributionKey::from_u128(1);
    let mut host = Extension::builder(
        ExtensionId::from_u128(0x444),
        "panel-host",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    host.extension_point(key, PANELS).unwrap();
    let _ = app.install_extension(host.finish().unwrap()).unwrap();
    let before = app.extension_graph_fingerprint();
    let revision = app.extension_graph_revision();
    let mut conflicting = Extension::builder(
        ExtensionId::from_u128(0x555),
        "incompatible-panel-host",
        ExtensionVersion::new(1, 0, 0),
    )
    .unwrap();
    conflicting
        .required_dependency(ExtensionId::from_u128(0x444))
        .unwrap();
    conflicting
        .contribute_app(
            key,
            fret_runtime::ExtensionPoint::<PanelDescriptor>::new(
                PANELS.id(),
                PANELS.diagnostic_name(),
                2,
                PANELS.scopes(),
                PANELS.cardinality(),
            ),
            0,
            ContributionMode::Multiple,
            &PanelDescriptor {
                title: "Incompatible".into(),
            },
        )
        .unwrap();
    let rejected = match app.install_extension(conflicting.finish().unwrap()) {
        Err(rejected) => rejected,
        Ok(_) => panic!("an incompatible panel contribution must be rejected"),
    };
    assert!(matches!(
        rejected.reason(),
        ExtensionError::Point(ExtensionPointError::DeclarationConflict { point })
            if *point == PANELS.id()
    ));
    assert_eq!(app.extension_graph_fingerprint(), before);
    assert_eq!(app.extension_graph_revision(), revision);
    assert!(
        app.extension_point_contributions(app.app_scope(), PANELS)
            .unwrap()
            .is_empty()
    );
}
