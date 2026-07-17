pub(super) fn assert_models_owner_split(models_source: &str) {
    for needle in [
        "pub(super) fn authoring_parity_collection_selection_model(",
        "pub(super) fn authoring_parity_collection_assets_model(",
        "pub(super) fn authoring_parity_collection_scroll_handle(",
    ] {
        assert!(
            models_source.contains(needle),
            "the demo-local collection models owner should keep state slot registration explicit; missing `{needle}`"
        );
    }
}
