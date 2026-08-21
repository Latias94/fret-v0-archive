#[test]
fn contract_crate_does_not_name_concrete_renderer_or_host_dependencies() {
    let manifest = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"));
    assert!(!manifest.contains("fret-render-wgpu"));
    assert!(!manifest.contains("wgpu"));
    assert!(!manifest.contains("winit"));
    assert!(!manifest.contains("web-sys"));
}
