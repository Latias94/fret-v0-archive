const ADVANCED_RS: &str = include_str!("../../src/advanced.rs");
const APP_PRELUDE_RS: &str = include_str!("../../src/app/prelude.rs");
const ADVANCED_PRELUDE_RS: &str = include_str!("../../src/advanced/prelude.rs");
const ADVANCED_RAW_RS: &str = include_str!("../../src/advanced/raw.rs");
fn app_prelude_slice() -> &'static str {
    APP_PRELUDE_RS
}

fn advanced_raw_slice() -> &'static str {
    ADVANCED_RAW_RS
}

fn advanced_prelude_slice() -> &'static str {
    ADVANCED_PRELUDE_RS
}

#[test]
fn raw_state_hook_is_exposed_on_the_advanced_surface() {
    let advanced_slice = ADVANCED_RS;
    let advanced_raw = advanced_raw_slice();
    let advanced_prelude = advanced_prelude_slice();
    let advanced_prelude_without_raw = advanced_prelude;
    assert!(!advanced_slice.contains("AppUiRawStateExt"));
    assert!(!advanced_raw.contains("AppUiRawStateExt"));
    for raw_symbol in [
        "AppUiRawModelExt",
        "AppUiRawActionNotifyExt",
        "LocalStateRawModelExt",
        "LocalStateModelStoreExt",
        "LocalStateElementContextExt",
        "TrackedModelExt",
    ] {
        assert!(
            advanced_raw.contains(raw_symbol),
            "`{raw_symbol}` should live on the explicit advanced raw surface"
        );
        assert!(
            !advanced_prelude_without_raw.contains(raw_symbol),
            "`{raw_symbol}` should stay out of the advanced wildcard prelude"
        );
    }
    assert!(advanced_raw.contains("pub use fret_runtime::{Model, ModelStore, ModelUpdateError};"));
    assert!(advanced_raw.contains("pub use fret_ui::UiTree;"));
    assert!(advanced_raw.contains("pub fn local_state_in<T>("));
    assert!(!advanced_prelude_without_raw.contains("UiTree"));
    assert!(!advanced_prelude_without_raw.contains("ModelStore"));
    assert!(!advanced_prelude_without_raw.contains("TrackedModelExt"));
    assert!(!app_prelude_slice().contains("AppUiRawModelExt"));
    assert!(!app_prelude_slice().contains("AppUiRawActionNotifyExt"));
    assert!(!app_prelude_slice().contains("LocalStateRawModelExt"));
    assert!(!app_prelude_slice().contains("LocalStateModelStoreExt"));
    assert!(!app_prelude_slice().contains("LocalStateElementContextExt"));
    assert!(!app_prelude_slice().contains("TrackedModelExt"));
}
