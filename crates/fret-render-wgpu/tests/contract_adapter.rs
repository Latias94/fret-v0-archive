use fret_render::{RenderBackend, RenderBackendBootstrap, RenderCoordinator, RenderFrame};

struct MockHost<B: RenderBackend> {
    driver: RenderCoordinator<B>,
}

impl<B: RenderBackend> MockHost<B> {
    fn new(backend: B) -> Self {
        Self {
            driver: RenderCoordinator::new(backend),
        }
    }

    fn submit(&mut self, frame: RenderFrame<'_>) {
        let _ = self.driver.render(frame);
    }
}

#[test]
fn wgpu_backend_implements_the_backend_neutral_contract() {
    fn assert_backend<B: RenderBackend>() {}

    assert_backend::<fret_render_wgpu::WgpuBackend>();
    let _ = std::mem::size_of::<fret_render_wgpu::WgpuPreparedFrame>();
    let _ = std::mem::size_of::<fret_render_wgpu::WgpuSurface>();
}

#[test]
fn wgpu_bootstrap_implements_the_lease_dominated_contract() {
    fn assert_bootstrap<T: RenderBackendBootstrap>() {}

    assert_bootstrap::<fret_render_wgpu::WgpuBackendBootstrap>();
}

#[test]
fn wgpu_backend_manifest_does_not_depend_on_a_window_toolkit() {
    let manifest = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"));
    assert!(!manifest.contains("winit"));
    assert!(!manifest.contains("web-sys"));
}

#[test]
fn composition_selects_wgpu_without_adding_backend_policy_to_the_host() {
    fn compose(context: fret_render_wgpu::WgpuContext) -> MockHost<fret_render_wgpu::WgpuBackend> {
        MockHost::new(fret_render_wgpu::WgpuBackend::from_context(context))
    }

    let _ = compose as fn(fret_render_wgpu::WgpuContext) -> MockHost<fret_render_wgpu::WgpuBackend>;
    let _ = MockHost::<fret_render_wgpu::WgpuBackend>::submit;
    let host_source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/contract_adapter.rs"
    ));
    let forbidden_fallback_policy = ["Flat", "Compat"].concat();
    assert!(!host_source.contains(&forbidden_fallback_policy));
}
