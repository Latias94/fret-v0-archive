use super::*;
use fret_render::{Renderer, WgpuContext};
use fret_runtime::Application;
use winit::event_loop::{EventLoop, EventLoopBuilder};
#[cfg(target_os = "android")]
use winit::platform::android::EventLoopExtAndroid as _;

use crate::RunnerError;

mod hooked_driver;

use hooked_driver::HookedDriver;

type OnMainWindowCreatedHook = dyn FnOnce(&mut Application, fret_core::AppWindowId) + 'static;
type OnGpuReadyHook = dyn FnOnce(&mut Application, &WgpuContext, &mut Renderer) + 'static;
type EventLoopBuilderHook = dyn FnOnce(&mut EventLoopBuilder) + 'static;

pub fn run_app<D: super::WinitAppDriver + 'static>(
    config: super::WinitRunnerConfig,
    app: Application,
    driver: D,
) -> Result<(), RunnerError> {
    app.register_legacy_host_epoch_blocker("legacy desktop Winit host stack");
    run_app_with_event_loop(EventLoop::new()?, config, app, driver)
}

pub fn run_app_with_event_loop<D: super::WinitAppDriver + 'static>(
    event_loop: EventLoop,
    config: super::WinitRunnerConfig,
    app: Application,
    driver: D,
) -> Result<(), RunnerError> {
    app.register_legacy_host_epoch_blocker("legacy desktop Winit host stack");
    run_app_with_event_loop_and_asset_reload(event_loop, config, app, driver, None)
}

fn run_app_with_event_loop_and_asset_reload<D: super::WinitAppDriver + 'static>(
    event_loop: EventLoop,
    config: super::WinitRunnerConfig,
    mut app: Application,
    driver: D,
    asset_reload: Option<super::asset_reload::AssetReloadController>,
) -> Result<(), RunnerError> {
    app.register_legacy_host_epoch_blocker("legacy desktop Winit host stack");
    crate::stacksafe_config::configure_stacksafe_from_env();
    crate::assets::ensure_default_url_passthrough_resolver(&mut app)?;
    crate::runner::font_catalog::prepare_bundled_font_assets(&mut app)?;
    let mut runner = super::WinitRunner::new_app(config, app, driver);
    if let Some(asset_reload) = asset_reload {
        runner.set_asset_reload_controller(asset_reload)?;
    }
    #[cfg(target_os = "android")]
    runner.set_android_app(event_loop.android_app().clone());
    runner.set_event_loop_proxy(event_loop.create_proxy())?;
    event_loop.run_app(runner)?;
    Ok(())
}

impl<D: WinitAppDriver> WinitRunner<D> {
    pub fn new(config: WinitRunnerConfig, app: Application, driver: D) -> Self {
        let mut app = app;
        app.register_legacy_host_epoch_blocker("legacy desktop Winit host stack");
        let now = Instant::now();
        let startup_incoming_open_paths = read_startup_incoming_open_paths_from_args();
        let requested = match app.global::<PlatformCapabilities>().cloned() {
            Some(caps) => caps,
            None => {
                let caps = PlatformCapabilities::default();
                app.set_global(caps.clone());
                caps
            }
        };
        let caps = Self::effective_platform_capabilities(&config, &requested);
        if caps != requested {
            app.set_global(caps.clone());
        }
        tracing::info!(caps = ?caps, "platform capabilities");

        let dispatcher = DesktopDispatcher::new(caps.exec);
        app.set_global::<fret_runtime::DispatcherHandle>(dispatcher.handle());
        let mut runner = Self {
            config,
            app,
            driver,
            asset_reload: None,
            dispatcher,
            async_work_turn: crate::runner::common::async_work::AsyncWorkTurn::default(),
            event_loop_proxy: None,
            proxy_events: Arc::new(Mutex::new(Vec::new())),
            is_suspended: false,
            driver_initialized: false,
            wgpu_init_blocked: false,
            #[cfg(target_os = "android")]
            android_app: None,
            renderdoc: None,
            context: None,
            renderer: None,
            renderer_caps: None,
            system_font_rescan_result: Arc::new(Mutex::new(None)),
            system_font_rescan_in_flight: false,
            system_font_rescan_pending: false,
            last_window_surface_sizes: HashMap::new(),
            last_window_surface_size_changed_at: None,
            no_services: NoUiServices,
            diag_bundle_screenshots: DiagBundleScreenshotCapture::from_env(),
            webviews: RunnerWebViewState::default(),
            windows: SlotMap::with_key(),
            window_registry: fret_runner_winit::window_registry::WinitWindowRegistry::default(),
            main_window: None,
            menu_bar: None,
            windows_pending_front: HashMap::new(),
            windows_z_order: Vec::new(),
            saw_left_mouse_release_this_turn: false,
            left_mouse_down: false,
            dock_tearoff_follow: None,
            dock_floating_windows: HashSet::new(),
            dock_drag_pointer_capture: None,
            tick_id: TickId::default(),
            frame_id: FrameId::default(),
            next_environment_poll_at: now,
            #[cfg(target_os = "linux")]
            linux_portal_settings_listener_started: false,
            raf_windows: crate::runner::common::frame_requests::AnimationFrameRequests::default(),
            next_raf_deadline: None,
            timers: HashMap::new(),
            clipboard: NativeClipboard::default(),
            diag_clipboard_force_unavailable_windows: HashSet::new(),
            open_url: NativeOpenUrl,
            file_dialog: NativeFileDialog::default(),
            diag_incoming_open_next_token: 1,
            diag_incoming_open_payloads: HashMap::new(),
            startup_incoming_open_paths,
            startup_incoming_open_delivered: false,
            incoming_open_path_payloads: HashMap::new(),
            #[cfg(target_os = "ios")]
            ios_keyboard: None,
            diag_window_insets_overrides: HashMap::new(),
            diag_window_preference_overrides: HashMap::new(),
            diag_cursor_screen_pos_override:
                super::diag_cursor_override::DiagCursorScreenPosOverride::from_env(),
            diag_last_cursor_override_tick: None,
            diag_mouse_buttons_override:
                super::diag_mouse_buttons_override::DiagMouseButtonsOverride::from_env(),
            diag_last_mouse_buttons_override_tick: None,
            diag_mouse_buttons_override_active: false,
            diag_wheel_burst_inject: super::diag_wheel_burst_inject::DiagWheelBurstInject::from_env(
            ),
            diag_isolate_pointer_input: std::env::var_os("FRET_DIAG_ISOLATE_POINTER_INPUT")
                .is_some_and(|v| {
                    let raw = v.to_string_lossy();
                    let raw = raw.trim();
                    !raw.is_empty() && raw != "0" && !raw.eq_ignore_ascii_case("false")
                }),
            cursor_screen_pos: None,
            #[cfg(target_os = "macos")]
            macos_cursor_transform: MacCursorTransformTable::default(),
            internal_drag_hover_window: None,
            internal_drag_hover_pos: None,
            internal_drag_pointer_id: None,
            external_drop: NativeExternalDrop::default(),
            uploaded_images: HashMap::new(),
            streaming_uploads: StreamingUploadQueue::default(),
            nv12_gpu: None,
            #[cfg(feature = "dev-state")]
            dev_state: super::dev_state::DevStateController::from_env(now),
            #[cfg(feature = "hotpatch-subsecond")]
            hotpatch: hotpatch_trigger_from_env(now),
            #[cfg(feature = "hotpatch-subsecond")]
            hot_reload_generation: 0,
            watch_restart_trigger: super::restart_trigger::RestartTrigger::from_env(now),
            watch_restart_requested: false,
            committed_frame_probe:
                super::committed_frame_probe::PendingCommittedFrameProbe::from_env(),

            #[cfg(feature = "diag-screenshots")]
            diag_screenshots: diag_screenshots::DiagScreenshotCapture::from_env(),
        };
        #[cfg(feature = "dev-state")]
        runner.dev_state.install_into_app(&mut runner.app);
        #[cfg(feature = "dev-state")]
        crate::dev_state::DevStateHooks::import_all(&mut runner.app);
        runner.publish_system_font_rescan_state();
        runner
    }

    pub(super) fn set_asset_reload_controller(
        &mut self,
        mut asset_reload: super::asset_reload::AssetReloadController,
    ) -> Result<(), fret_runtime::resource::ResourceError> {
        asset_reload.publish_support(&mut self.app)?;
        asset_reload.arm_for_startup(&mut self.app, Instant::now(), &mut self.timers);
        self.asset_reload = Some(asset_reload);
        Ok(())
    }
}

pub struct WinitAppBuilder<D> {
    config: super::WinitRunnerConfig,
    app: Application,
    driver: D,
    windows_ime_msg_hook_enabled: bool,
    on_main_window_created: Option<Box<OnMainWindowCreatedHook>>,
    on_gpu_ready: Option<Box<OnGpuReadyHook>>,
    event_loop_builder_hook: Option<Box<EventLoopBuilderHook>>,
    event_loop: Option<EventLoop>,
    asset_reload_policy: Option<crate::assets::AssetReloadPolicy>,
    asset_mounts: Vec<crate::assets::PreparedAssetMount>,
    asset_reload_targets: Vec<crate::assets::AssetReloadTarget>,
}

impl<D: super::WinitAppDriver + 'static> WinitAppBuilder<D> {
    pub fn new(app: Application, driver: D) -> Self {
        app.register_legacy_host_epoch_blocker("legacy desktop Winit host stack");
        Self {
            config: super::WinitRunnerConfig::default(),
            app,
            driver,
            windows_ime_msg_hook_enabled: cfg!(windows),
            on_main_window_created: None,
            on_gpu_ready: None,
            event_loop_builder_hook: None,
            event_loop: None,
            asset_reload_policy: None,
            asset_mounts: Vec::new(),
            asset_reload_targets: Vec::new(),
        }
    }

    pub fn configure(mut self, f: impl FnOnce(&mut super::WinitRunnerConfig)) -> Self {
        f(&mut self.config);
        self
    }

    pub fn init_app(mut self, f: impl FnOnce(&mut Application)) -> Self {
        f(&mut self.app);
        self
    }

    pub fn on_main_window_created(
        mut self,
        f: impl FnOnce(&mut Application, fret_core::AppWindowId) + 'static,
    ) -> Self {
        self.on_main_window_created = Some(Box::new(f));
        self
    }

    pub fn on_gpu_ready(
        mut self,
        f: impl FnOnce(&mut Application, &WgpuContext, &mut Renderer) + 'static,
    ) -> Self {
        self.on_gpu_ready = Some(Box::new(f));
        self
    }

    pub fn with_config(mut self, config: super::WinitRunnerConfig) -> Self {
        self.config = config;
        self
    }

    pub fn with_event_loop(mut self, event_loop: EventLoop) -> Self {
        self.event_loop = Some(event_loop);
        self
    }

    pub fn with_event_loop_builder_hook(
        mut self,
        hook: impl FnOnce(&mut EventLoopBuilder) + 'static,
    ) -> Self {
        self.event_loop_builder_hook = Some(Box::new(hook));
        self
    }

    /// Enable development asset reload polling for file-backed builder mounts.
    ///
    /// This only applies to native file-backed assets selected by the development lane of
    /// `with_asset_startup(...)`.
    pub fn with_asset_reload_policy(mut self, policy: crate::assets::AssetReloadPolicy) -> Self {
        self.asset_reload_policy = Some(policy);
        self
    }

    /// Register static bundle-scoped entries on the builder path.
    pub fn with_bundle_asset_entries(
        mut self,
        bundle: impl Into<fret_assets::AssetBundleId>,
        entries: impl IntoIterator<Item = fret_assets::StaticAssetEntry>,
    ) -> Self {
        self.asset_mounts
            .push(crate::assets::PreparedAssetMount::BundleEntries {
                bundle: bundle.into(),
                entries: entries.into_iter().collect(),
            });
        self
    }

    /// Register static embedded entries on the builder path.
    pub fn with_embedded_asset_entries(
        mut self,
        owner: impl Into<fret_assets::AssetBundleId>,
        entries: impl IntoIterator<Item = fret_assets::StaticAssetEntry>,
    ) -> Self {
        self.asset_mounts
            .push(crate::assets::PreparedAssetMount::EmbeddedEntries {
                owner: owner.into(),
                entries: entries.into_iter().collect(),
            });
        self
    }

    /// Apply one explicit development-vs-packaged startup plan on the builder path.
    pub fn with_asset_startup(
        mut self,
        app_bundle: impl Into<fret_assets::AssetBundleId>,
        mode: crate::assets::AssetStartupMode,
        plan: crate::assets::AssetStartupPlan,
    ) -> Result<Self, RunnerError> {
        let prepared_mounts = plan
            .into_mounts(app_bundle.into(), mode)?
            .into_iter()
            .map(crate::assets::AssetMount::prepare)
            .collect::<Result<Vec<_>, _>>()?;
        self.asset_mounts.extend(prepared_mounts);
        Ok(self)
    }

    pub fn enable_windows_ime_msg_hook(self) -> Self {
        #[cfg(windows)]
        {
            Self {
                windows_ime_msg_hook_enabled: true,
                ..self
            }
        }
        #[cfg(not(windows))]
        self
    }

    pub fn disable_windows_ime_msg_hook(self) -> Self {
        #[cfg(windows)]
        {
            Self {
                windows_ime_msg_hook_enabled: false,
                ..self
            }
        }
        #[cfg(not(windows))]
        self
    }

    fn install_asset_resources(&mut self) -> Result<(), RunnerError> {
        for mount in std::mem::take(&mut self.asset_mounts) {
            install_asset_mount(&mut self.app, mount, &mut self.asset_reload_targets)?;
        }
        crate::assets::ensure_default_url_passthrough_resolver(&mut self.app)?;
        Ok(())
    }

    pub fn run(mut self) -> Result<(), RunnerError> {
        self.install_asset_resources()?;
        let WinitAppBuilder {
            config,
            app,
            driver,
            windows_ime_msg_hook_enabled: _windows_ime_msg_hook_enabled,
            on_main_window_created,
            on_gpu_ready,
            event_loop_builder_hook,
            event_loop,
            asset_reload_policy,
            asset_mounts: _,
            asset_reload_targets,
        } = self;

        let asset_reload = super::asset_reload::AssetReloadController::new(
            asset_reload_policy,
            asset_reload_targets,
        );

        let driver = HookedDriver::new(driver, on_main_window_created, on_gpu_ready);

        match event_loop {
            Some(event_loop) => run_app_with_event_loop_and_asset_reload(
                event_loop,
                config,
                app,
                driver,
                asset_reload,
            ),
            None => {
                let mut builder = EventLoop::builder();
                if let Some(hook) = event_loop_builder_hook {
                    hook(&mut builder);
                }

                #[cfg(windows)]
                {
                    use winit::platform::windows::EventLoopBuilderExtWindows as _;
                    super::event_loop::set_windows_ime_msg_hook_enabled(
                        _windows_ime_msg_hook_enabled,
                    );
                    builder.with_msg_hook(super::windows_msg_hook);
                }

                let event_loop = builder.build()?;
                run_app_with_event_loop_and_asset_reload(
                    event_loop,
                    config,
                    app,
                    driver,
                    asset_reload,
                )
            }
        }
    }
}

fn install_asset_mount(
    app: &mut Application,
    mount: crate::assets::PreparedAssetMount,
    reload_targets: &mut Vec<crate::assets::AssetReloadTarget>,
) -> Result<(), RunnerError> {
    match mount {
        crate::assets::PreparedAssetMount::FileResolver {
            resolver,
            reload_target,
        } => {
            crate::assets::register_resolver(app, resolver)?;
            reload_targets.push(reload_target);
            Ok(())
        }
        crate::assets::PreparedAssetMount::BundleEntries { bundle, entries } => {
            crate::assets::register_bundle_entries(app, bundle, entries)?;
            Ok(())
        }
        crate::assets::PreparedAssetMount::EmbeddedEntries { owner, entries } => {
            crate::assets::register_embedded_entries(app, owner, entries)?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use fret_assets::{
        AssetBundleId, AssetCapabilities, AssetExternalReference, AssetLocator, AssetRequest,
        AssetRevision, StaticAssetEntry,
    };
    use fret_core::AppWindowId;
    use fret_runtime::Application;
    use fret_runtime::SystemFontRescanState;
    use fret_runtime::census::{CodeCarrierKind, EpochCensusError};

    use super::super::{WinitRunner, WinitRunnerConfig};
    use super::WinitAppBuilder;
    use crate::{RunnerError, WinitAppDriver};

    struct TestDriver;
    struct WindowState;

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    impl WinitAppDriver for TestDriver {
        type WindowState = WindowState;

        fn create_window_state(
            &mut self,
            _app: &mut Application,
            _window: AppWindowId,
        ) -> Self::WindowState {
            WindowState
        }

        fn handle_event(
            &mut self,
            _context: crate::WinitEventContext<'_, Self::WindowState>,
            _event: &fret_core::Event,
        ) {
        }

        fn render(&mut self, _context: crate::WinitRenderContext<'_, Self::WindowState>) {}
    }

    #[test]
    fn legacy_runner_keeps_process_code_blocked_after_runner_and_driver_escape() {
        let mut runner =
            WinitRunner::new(WinitRunnerConfig::default(), Application::new(), TestDriver);
        let old_app = std::mem::replace(&mut runner.app, Application::new());
        let _escaped_driver = std::mem::replace(&mut runner.driver, TestDriver);
        let origin = old_app.origin();

        assert_eq!(
            old_app
                .census()
                .count(origin, CodeCarrierKind::ExternalRegistration),
            1
        );
        let error = old_app.check_epoch_empty(origin.epoch()).unwrap_err();
        assert!(error.blockers().iter().any(|blocker| {
            blocker.kind() == CodeCarrierKind::ExternalRegistration
                && blocker.label() == "legacy desktop Winit host stack"
        }));

        drop(runner);
        assert_eq!(
            old_app
                .census()
                .count(origin, CodeCarrierKind::ExternalRegistration),
            1,
            "runner destruction cannot authenticate process-global legacy cleanup"
        );

        let later_app = Application::new();
        assert!(matches!(
            later_app.check_epoch_empty(later_app.code_epoch()),
            Err(EpochCensusError::LegacyProcessHostCodeLive { .. })
        ));
    }

    #[test]
    fn legacy_builder_blocks_epoch_before_init_or_run() {
        let builder = WinitAppBuilder::new(Application::new(), TestDriver).init_app(|app| {
            let origin = app.origin();
            assert_eq!(
                app.census()
                    .count(origin, CodeCarrierKind::ExternalRegistration),
                1
            );
            let error = app.check_epoch_empty(origin.epoch()).unwrap_err();
            assert!(error.blockers().iter().any(|blocker| {
                blocker.kind() == CodeCarrierKind::ExternalRegistration
                    && blocker.label() == "legacy desktop Winit host stack"
            }));
        });

        let origin = builder.app.origin();
        assert_eq!(
            builder
                .app
                .census()
                .count(origin, CodeCarrierKind::ExternalRegistration),
            1
        );
        drop(builder);

        let later_app = Application::new();
        assert!(matches!(
            later_app.check_epoch_empty(later_app.code_epoch()),
            Err(EpochCensusError::LegacyProcessHostCodeLive { .. })
        ));
    }

    #[test]
    fn legacy_builder_to_runner_handoff_registers_one_local_blocker() {
        let WinitAppBuilder {
            config,
            app,
            driver,
            ..
        } = WinitAppBuilder::new(Application::new(), TestDriver);
        let origin = app.origin();
        assert_eq!(
            app.census()
                .count(origin, CodeCarrierKind::ExternalRegistration),
            1
        );

        let runner = WinitRunner::new(config, app, driver);
        assert_eq!(
            runner
                .app
                .census()
                .count(origin, CodeCarrierKind::ExternalRegistration),
            1,
            "builder-to-runner handoff must not duplicate the sticky runtime blocker"
        );
    }

    fn make_temp_dir(tag: &str) -> PathBuf {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("fret-launch-{tag}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn winit_app_builder_with_asset_startup_installs_selected_packaged_lane() {
        let bundle = AssetBundleId::app("launch-asset-startup-packaged");
        let mut builder = WinitAppBuilder::new(Application::new(), TestDriver)
            .with_asset_startup(
                bundle.clone(),
                crate::assets::AssetStartupMode::Packaged,
                crate::assets::AssetStartupPlan::new()
                    .development_manifest("assets.manifest.json")
                    .packaged_entries([StaticAssetEntry::new(
                        "images/logo.png",
                        AssetRevision(1),
                        b"builder-bytes",
                    )]),
            )
            .expect("packaged asset startup plan should prepare at the launch boundary");
        builder
            .install_asset_resources()
            .expect("packaged asset startup plan should load at the launch boundary");

        let resolved = crate::assets::resolve_bytes(
            &builder.app,
            &AssetRequest::new(AssetLocator::bundle(bundle, "images/logo.png")),
        )
        .expect("selected packaged lane should register bundle asset entries");
        assert_eq!(resolved.bytes.as_ref(), b"builder-bytes");
    }

    #[test]
    fn winit_app_builder_with_asset_startup_preserves_mount_call_order() {
        let bundle = AssetBundleId::app("launch-asset-startup-order");
        let mut builder = WinitAppBuilder::new(Application::new(), TestDriver)
            .with_bundle_asset_entries(
                bundle.clone(),
                [StaticAssetEntry::new(
                    "images/logo.png",
                    AssetRevision(1),
                    b"earlier-builder-bytes",
                )],
            )
            .with_asset_startup(
                bundle.clone(),
                crate::assets::AssetStartupMode::Packaged,
                crate::assets::AssetStartupPlan::new().packaged_entries([StaticAssetEntry::new(
                    "images/logo.png",
                    AssetRevision(2),
                    b"later-startup-bytes",
                )]),
            )
            .expect("packaged asset startup plan should prepare at the launch boundary");
        builder
            .install_asset_resources()
            .expect("queued asset mounts should install at the launch boundary");

        let resolved = crate::assets::resolve_bytes(
            &builder.app,
            &AssetRequest::new(AssetLocator::bundle(bundle, "images/logo.png")),
        )
        .expect("later startup mounts should retain resolver precedence");
        assert_eq!(resolved.bytes.as_ref(), b"later-startup-bytes");
    }

    #[test]
    fn winit_app_builder_install_boundary_installs_default_url_passthrough_resolver() {
        let mut builder = WinitAppBuilder::new(Application::new(), TestDriver);
        builder
            .install_asset_resources()
            .expect("asset install boundary should install the default URL resolver");

        assert_eq!(
            crate::assets::capabilities(&builder.app),
            Ok(Some(AssetCapabilities {
                url: true,
                ..AssetCapabilities::default()
            }))
        );

        let resolved = crate::assets::resolve_reference(
            &builder.app,
            &AssetRequest::new(AssetLocator::url("https://example.com/logo.png")),
        )
        .expect("desktop launch runner should install the default URL passthrough resolver");

        assert_eq!(
            resolved.reference,
            AssetExternalReference::url("https://example.com/logo.png")
        );
    }

    #[test]
    fn system_font_rescan_result_finish_publishes_idle_state() {
        let mut runner =
            WinitRunner::new(WinitRunnerConfig::default(), Application::new(), TestDriver);
        runner.system_font_rescan_in_flight = true;
        runner.system_font_rescan_pending = false;
        runner.publish_system_font_rescan_state();

        assert_eq!(
            runner.app.global::<SystemFontRescanState>().copied(),
            Some(SystemFontRescanState {
                in_flight: true,
                pending: false,
            })
        );

        let should_restart = runner.finish_system_font_rescan_result_state();

        assert!(!should_restart);
        assert_eq!(
            runner.app.global::<SystemFontRescanState>().copied(),
            Some(SystemFontRescanState {
                in_flight: false,
                pending: false,
            })
        );
    }

    #[test]
    fn system_font_rescan_result_finish_clears_pending_and_reports_restart() {
        let mut runner =
            WinitRunner::new(WinitRunnerConfig::default(), Application::new(), TestDriver);
        runner.system_font_rescan_in_flight = true;
        runner.system_font_rescan_pending = true;
        runner.publish_system_font_rescan_state();

        let should_restart = runner.finish_system_font_rescan_result_state();

        assert!(should_restart);
        assert_eq!(
            runner.app.global::<SystemFontRescanState>().copied(),
            Some(SystemFontRescanState {
                in_flight: false,
                pending: false,
            })
        );
    }

    #[test]
    fn winit_app_builder_asset_startup_fails_early_for_missing_manifest_files() {
        let missing =
            std::env::temp_dir().join("definitely-missing-fret-launch-assets.manifest.json");
        let err = match WinitAppBuilder::new(Application::new(), TestDriver).with_asset_startup(
            AssetBundleId::app("launch-missing-asset-startup-manifest"),
            crate::assets::AssetStartupMode::Development,
            crate::assets::AssetStartupPlan::new().development_manifest(&missing),
        ) {
            Ok(_) => panic!("missing manifest should fail on launch startup path"),
            Err(err) => err,
        };
        assert!(matches!(err, RunnerError::AssetManifest(_)));
    }

    #[test]
    fn winit_app_builder_asset_startup_fails_early_for_missing_directories() {
        let missing = std::env::temp_dir().join("definitely-missing-fret-launch-assets-dir");
        let err = match WinitAppBuilder::new(Application::new(), TestDriver).with_asset_startup(
            AssetBundleId::app("launch-missing-asset-startup-dir"),
            crate::assets::AssetStartupMode::Development,
            crate::assets::AssetStartupPlan::new().development_dir(&missing),
        ) {
            Ok(_) => panic!("missing asset dir should fail on launch startup path"),
            Err(err) => err,
        };
        assert!(matches!(err, RunnerError::AssetManifest(_)));
    }

    #[test]
    fn winit_app_builder_asset_startup_fails_when_selected_lane_is_missing() {
        let err = match WinitAppBuilder::new(Application::new(), TestDriver).with_asset_startup(
            AssetBundleId::app("launch-missing-asset-startup-packaged"),
            crate::assets::AssetStartupMode::Packaged,
            crate::assets::AssetStartupPlan::new().development_dir("assets"),
        ) {
            Ok(_) => panic!("missing packaged lane should fail on launch builder path"),
            Err(err) => err,
        };
        assert!(matches!(
            err,
            RunnerError::AssetStartup(crate::assets::AssetStartupPlanError::MissingPackagedLane)
        ));
    }

    #[test]
    fn winit_app_builder_asset_startup_development_bundle_dir_registers_bundle_assets() {
        let asset_dir = make_temp_dir("winit-app-builder-asset-dir").join("assets");
        std::fs::create_dir_all(asset_dir.join("images")).expect("create images dir");
        std::fs::write(asset_dir.join("images/logo.png"), b"launch-asset-dir")
            .expect("write asset");

        let bundle = AssetBundleId::app("launch-asset-dir-bundle");
        let mut builder = WinitAppBuilder::new(Application::new(), TestDriver)
            .with_asset_startup(
                bundle.clone(),
                crate::assets::AssetStartupMode::Development,
                crate::assets::AssetStartupPlan::new()
                    .development_bundle_dir_if_native(bundle.clone(), &asset_dir),
            )
            .expect("existing asset directory should prepare on launch startup path");
        builder
            .install_asset_resources()
            .expect("existing asset directory should load at the launch boundary");

        let resolved = crate::assets::resolve_bytes(
            &builder.app,
            &AssetRequest::new(AssetLocator::bundle(bundle, "images/logo.png")),
        )
        .expect("asset directory should register a bundle resolver");
        assert_eq!(resolved.bytes.as_ref(), b"launch-asset-dir");
    }
}
