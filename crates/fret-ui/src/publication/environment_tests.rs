use super::*;

use std::cell::Cell;
use std::rc::Rc;

use fret_core::{Point, Px, Scene, SceneOp, Size, TextInput, TextMetrics, TextStyle, TextWrap};
use fret_runtime::TextFontStackKey;
use fret_runtime::resource::{ScopeId, ScopeKey};
use slotmap::KeyData;

use crate::ViewCx;
use crate::declarative::frame::ElementInstance;
use crate::element::TextProps;
use crate::environment::{EnvironmentCacheKey, TEXT_FONT_STACK, THEME};
use crate::theme::{Theme, ThemeConfig};

const TEXT: &str = "scoped environment";

struct PlainView;

impl View for PlainView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let mut text = TextProps::new(TEXT);
        text.wrap = TextWrap::None;
        text
    }
}

fn bind_window(
    app: &mut Application,
    index: u64,
    workspace: Option<ScopeId>,
) -> (AppWindowId, ScopeId) {
    let scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x345f_1000 + u128::from(index)),
            "published environment",
            workspace,
        )
        .unwrap();
    let window = AppWindowId::from(KeyData::from_ffi(0x345f_2000 + index));
    app.bind_platform_window(window, scope).unwrap();
    (window, scope)
}

fn bounds() -> Rect {
    Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(640.0), Px(480.0)),
    )
}

fn configured_theme(name: &str, size: f32, foreground: &str) -> Theme {
    let mut theme = Theme::framework_default();
    theme.apply_config(&ThemeConfig {
        name: name.to_owned(),
        metrics: HashMap::from([
            ("font.size".to_owned(), size),
            ("font.line_height".to_owned(), size + 6.0),
        ]),
        colors: HashMap::from([("foreground".to_owned(), foreground.to_owned())]),
        ..ThemeConfig::default()
    });
    theme
}

fn current_product<'a>(
    windows: &'a WindowUiRuntime,
    app: &Application,
    window: AppWindowId,
) -> &'a WindowUiPublication {
    windows.current_product(app, window).unwrap().unwrap()
}

fn only_binding(product: &WindowUiPublication) -> ViewPlacementBinding {
    assert_eq!(product.placements.len(), 1);
    *product.placements.values().next().unwrap()
}

fn coordinate(product: &WindowUiPublication) -> (ScopeId, ViewPlacementId, WindowPublicationId) {
    (
        product.window_scope,
        only_binding(product).placement,
        product.id,
    )
}

fn assert_invalidations(
    app: &mut Application,
    expected: &[(ScopeId, ViewPlacementId, WindowPublicationId)],
) {
    let actual: Vec<_> = app
        .take_invalidated_view_placements()
        .into_iter()
        .map(|entry| {
            (
                entry.window_scope(),
                entry.placement_id(),
                entry.publication_id(),
            )
        })
        .collect();
    assert_eq!(
        actual.len(),
        expected.len(),
        "unexpected invalidations: {actual:?}"
    );
    assert_eq!(
        actual.into_iter().collect::<HashSet<_>>(),
        expected.iter().copied().collect::<HashSet<_>>()
    );
}

#[derive(Default)]
struct RecordingServices {
    prepared: Vec<(fret_core::TextBlobId, TextStyle, TextMetrics)>,
}

impl fret_core::TextService for RecordingServices {
    fn prepare(
        &mut self,
        input: &TextInput,
        _constraints: fret_core::TextConstraints,
    ) -> (fret_core::TextBlobId, TextMetrics) {
        assert_eq!(input.text(), TEXT);
        let TextInput::Plain { style, .. } = input else {
            panic!("the plain View must prepare plain text");
        };
        let metrics = TextMetrics {
            size: Size::new(Px(style.size.0 * 3.0), style.line_height.unwrap()),
            baseline: style.size,
        };
        let blob = fret_core::TextBlobId::from(KeyData::from_ffi(self.prepared.len() as u64 + 1));
        self.prepared.push((blob, style.clone(), metrics));
        (blob, metrics)
    }

    fn release(&mut self, _blob: fret_core::TextBlobId) {}
}

impl fret_core::PathService for RecordingServices {
    fn prepare(
        &mut self,
        _commands: &[fret_core::PathCommand],
        _style: fret_core::PathStyle,
        _constraints: fret_core::PathConstraints,
    ) -> (fret_core::PathId, fret_core::PathMetrics) {
        panic!("the text-only product must not prepare paths");
    }

    fn release(&mut self, _path: fret_core::PathId) {}
}

impl fret_core::SvgService for RecordingServices {
    fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
        panic!("the text-only product must not register SVGs");
    }

    fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
        false
    }
}

impl fret_core::MaterialService for RecordingServices {
    fn register_material(
        &mut self,
        _desc: fret_core::MaterialDescriptor,
    ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
        Err(fret_core::MaterialRegistrationError::Unsupported)
    }

    fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
        false
    }
}

fn assert_published_text(
    windows: &mut WindowUiRuntime,
    app: &mut Application,
    window: AppWindowId,
    expected_theme: &Theme,
    expected_font: u64,
) -> (EnvironmentCacheKey, u64) {
    let product = current_product(windows, app, window);
    let environment = product.candidate.frame.environment.as_ref().unwrap();
    assert_eq!(environment.scope(), product.window_scope);
    assert_eq!(environment.theme().name, expected_theme.name);
    assert_eq!(environment.theme().revision(), expected_theme.revision());
    assert_eq!(environment.font_stack_key(), expected_font);
    assert!(!environment.is_stale(app).unwrap());
    let key = environment.cache_key();
    assert!(matches!(key, EnvironmentCacheKey::Scoped { .. }));
    let text_key = environment.text_cache_key();
    let (node, props) = product
        .candidate
        .frame
        .instances
        .iter()
        .find_map(|(node, record)| match &record.instance {
            ElementInstance::Text(props) => Some((node, props.clone())),
            _ => None,
        })
        .unwrap();
    let style = crate::text_props::default_text_style(expected_theme.snapshot());
    let expected_metrics = TextMetrics {
        size: Size::new(Px(style.size.0 * 3.0), style.line_height.unwrap()),
        baseline: style.size,
    };
    let expected_fingerprint = crate::text_props::text_wrap_none_measure_fingerprint_plain(
        &props.text,
        &style,
        props.overflow,
        props.align,
        1.0,
        text_key,
    );
    let mut services = RecordingServices::default();
    let fingerprint = with_current_product_phase(
        &mut windows.publications,
        app,
        windows.authority.as_ref().unwrap(),
        window,
        UiWindowExecutionPhase::Layout,
        None,
        |tree, app, phase| {
            assert_eq!(phase.theme(app).name, expected_theme.name);
            assert_eq!(
                phase.theme(app).metric_by_key("font.size"),
                Some(style.size)
            );
            assert_eq!(phase.environment_cache_key(app), key);
            assert_eq!(phase.text_font_stack_key(app), text_key);
            let constraints = crate::layout_constraints::LayoutConstraints::new(
                crate::layout_constraints::LayoutSize::new(None, None),
                crate::layout_constraints::LayoutSize::new(
                    crate::layout_constraints::AvailableSpace::MaxContent,
                    crate::layout_constraints::AvailableSpace::MaxContent,
                ),
            );
            let measured = tree.measure_in_phase(app, &mut services, phase, node, constraints, 1.0);
            assert_eq!(measured, expected_metrics.size);
            let (fingerprint, cached_size) = tree.node_text_wrap_none_measure_cache(node).unwrap();
            assert_eq!(fingerprint, expected_fingerprint);
            assert_eq!(cached_size, expected_metrics.size);
            tree.layout_all_in_phase(app, &mut services, phase, bounds(), 1.0);
            assert_eq!(
                tree.legacy_global_observation_ids_for_test(),
                [HashSet::new(), HashSet::new()]
            );
            fingerprint
        },
    )
    .unwrap()
    .unwrap();
    assert!(!services.prepared.is_empty());
    assert!(
        services
            .prepared
            .iter()
            .all(|(_, actual, metrics)| actual == &style && metrics == &expected_metrics)
    );
    let mut scene = Scene::default();
    with_current_product_phase(
        &mut windows.publications,
        app,
        windows.authority.as_ref().unwrap(),
        window,
        UiWindowExecutionPhase::Paint,
        None,
        |tree, app, phase| {
            assert_eq!(phase.theme(app).name, expected_theme.name);
            assert_eq!(phase.environment_cache_key(app), key);
            assert_eq!(phase.text_font_stack_key(app), text_key);
            tree.paint_all_in_phase(app, &mut services, phase, bounds(), &mut scene, 1.0);
            assert_eq!(
                tree.legacy_global_observation_ids_for_test(),
                [HashSet::new(), HashSet::new()]
            );
        },
    )
    .unwrap()
    .unwrap();
    assert!(
        services
            .prepared
            .iter()
            .all(|(_, actual, metrics)| actual == &style && metrics == &expected_metrics)
    );
    let paints: Vec<_> = scene
        .ops()
        .iter()
        .filter_map(|op| match op {
            SceneOp::Text { text, paint, .. } => {
                // Paint may reuse the blob prepared during layout.
                assert!(services.prepared.iter().any(|(blob, actual, metrics)| {
                    blob == text && actual == &style && metrics == &expected_metrics
                }));
                Some(paint.paint)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        paints,
        vec![fret_core::scene::Paint::Solid(
            expected_theme.color_by_key("foreground").unwrap()
        )]
    );
    assert_eq!(
        current_product(windows, app, window).retained_field_inventory(None),
        WindowUiProductInventory::Complete
    );
    (key, fingerprint)
}

#[test]
fn plain_view_tracks_absent_environment_resources_through_provide_update_and_remove() {
    let mut app = Application::new();
    let (window, scope) = bind_window(&mut app, 1, None);
    let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
    let root = app.new_entity(PlainView).unwrap();
    windows
        .publish_window(
            &mut app,
            &mut RecordingServices::default(),
            window,
            bounds(),
            "environment",
            root.clone(),
        )
        .unwrap();
    let initial = current_product(&windows, &app, window);
    assert_eq!(only_binding(initial).entity, root.id());
    assert!(
        initial
            .candidate
            .frame
            .environment
            .as_ref()
            .unwrap()
            .dependencies()
            .iter()
            .all(|dependency| dependency.resolved_slot().is_none())
    );
    assert_invalidations(&mut app, &[]);

    // Commit each new resolution before exercising the next independent Resource change.
    for step in 0..6 {
        let before = current_product(&windows, &app, window);
        let expected = coordinate(before);
        let old_key = before
            .candidate
            .frame
            .environment
            .as_ref()
            .unwrap()
            .cache_key();
        match step {
            0 => {
                app.provide_resource(scope, THEME, configured_theme("provided", 17.0, "#123456"))
                    .unwrap();
            }
            1 => {
                app.update_resource(scope, THEME, |theme, _| {
                    *theme = configured_theme("updated", 23.0, "#abcdef");
                })
                .unwrap();
            }
            2 => app.remove_resource(scope, THEME).unwrap(),
            3 => {
                app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(41))
                    .unwrap();
            }
            4 => app
                .update_resource(scope, TEXT_FONT_STACK, |key, _| key.0 = 42)
                .unwrap(),
            5 => app.remove_resource(scope, TEXT_FONT_STACK).unwrap(),
            _ => unreachable!(),
        }
        assert_invalidations(&mut app, &[expected]);
        assert_eq!(
            app.window_publication_head(scope).unwrap(),
            Some(expected.2)
        );
        windows
            .publish_window(
                &mut app,
                &mut RecordingServices::default(),
                window,
                bounds(),
                "environment",
                root.clone(),
            )
            .unwrap();
        let product = current_product(&windows, &app, window);
        assert_eq!(only_binding(product).entity, root.id());
        let environment = product.candidate.frame.environment.as_ref().unwrap();
        assert!(!environment.is_stale(&app).unwrap());
        assert_ne!(environment.cache_key(), old_key);
        assert_eq!(
            environment.dependencies()[0].resolved_slot().is_some(),
            step < 2
        );
        assert_eq!(
            environment.dependencies()[1].resolved_slot().is_some(),
            step == 3 || step == 4
        );
        assert_invalidations(&mut app, &[]);
    }
    assert_published_text(
        &mut windows,
        &mut app,
        window,
        &Theme::framework_default(),
        0,
    );
    assert_eq!(app.restart_reason(), None);
    assert_eq!(
        windows
            .shutdown(&mut app, &mut RecordingServices::default())
            .unwrap()
            .closed_windows(),
        1
    );
}

#[test]
fn two_windows_keep_nearest_environment_providers_and_invalidation_isolated() {
    let mut app = Application::new();
    let workspace_a = app
        .create_workspace_scope(ScopeKey::from_u128(0x345f_3001), "a")
        .unwrap();
    let workspace_b = app
        .create_workspace_scope(ScopeKey::from_u128(0x345f_3002), "b")
        .unwrap();
    let (window_a, scope_a) = bind_window(&mut app, 2, Some(workspace_a));
    let (window_b, scope_b) = bind_window(&mut app, 3, Some(workspace_b));
    let app_scope = app.app_scope();
    let app_theme = configured_theme("app", 13.0, "#123456");
    let workspace_theme = configured_theme("workspace a", 17.0, "#234567");
    let window_theme = configured_theme("window a", 19.0, "#345678");
    let other_theme = configured_theme("workspace b", 21.0, "#456789");
    for (scope, theme) in [
        (app_scope, app_theme),
        (workspace_a, workspace_theme),
        (workspace_b, other_theme.clone()),
        (scope_a, window_theme.clone()),
    ] {
        app.provide_resource(scope, THEME, theme).unwrap();
        assert_invalidations(&mut app, &[]);
    }
    for (scope, key) in [(app_scope, 11), (workspace_a, 22), (scope_a, 33)] {
        app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(key))
            .unwrap();
        assert_invalidations(&mut app, &[]);
    }
    let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
    let root = app.new_entity(PlainView).unwrap();
    for window in [window_a, window_b] {
        windows
            .publish_window(
                &mut app,
                &mut RecordingServices::default(),
                window,
                bounds(),
                "environment",
                root.clone(),
            )
            .unwrap();
    }
    let a = coordinate(current_product(&windows, &app, window_a));
    let b = coordinate(current_product(&windows, &app, window_b));
    assert_ne!(a.0, b.0);
    assert_ne!(a.1, b.1);
    let (a_key, _) = assert_published_text(&mut windows, &mut app, window_a, &window_theme, 33);
    assert_published_text(&mut windows, &mut app, window_b, &other_theme, 11);
    assert_invalidations(&mut app, &[]);

    let hidden_theme = configured_theme("hidden workspace a", 25.0, "#56789a");
    app.update_resource(workspace_a, THEME, |theme, _| *theme = hidden_theme.clone())
        .unwrap();
    assert_invalidations(&mut app, &[]);
    app.update_resource(workspace_a, TEXT_FONT_STACK, |key, _| key.0 = 44)
        .unwrap();
    assert_invalidations(&mut app, &[]);
    for window in [window_a, window_b] {
        assert!(
            !current_product(&windows, &app, window)
                .candidate
                .frame
                .environment
                .as_ref()
                .unwrap()
                .is_stale(&app)
                .unwrap()
        );
    }

    let updated_other = configured_theme("updated workspace b", 27.0, "#6789ab");
    app.update_resource(workspace_b, THEME, |theme, _| {
        *theme = updated_other.clone()
    })
    .unwrap();
    assert_invalidations(&mut app, &[b]);
    windows
        .publish_window(
            &mut app,
            &mut RecordingServices::default(),
            window_b,
            bounds(),
            "environment",
            root.clone(),
        )
        .unwrap();
    assert_published_text(&mut windows, &mut app, window_b, &updated_other, 11);
    assert_eq!(coordinate(current_product(&windows, &app, window_a)), a);
    assert_eq!(
        current_product(&windows, &app, window_a)
            .candidate
            .frame
            .environment
            .as_ref()
            .unwrap()
            .cache_key(),
        a_key
    );

    let b = coordinate(current_product(&windows, &app, window_b));
    app.update_resource(app_scope, TEXT_FONT_STACK, |key, _| key.0 = 55)
        .unwrap();
    assert_invalidations(&mut app, &[b]);
    windows
        .publish_window(
            &mut app,
            &mut RecordingServices::default(),
            window_b,
            bounds(),
            "environment",
            root.clone(),
        )
        .unwrap();
    assert_published_text(&mut windows, &mut app, window_b, &updated_other, 55);

    app.remove_resource(scope_a, THEME).unwrap();
    assert_invalidations(&mut app, &[a]);
    windows
        .publish_window(
            &mut app,
            &mut RecordingServices::default(),
            window_a,
            bounds(),
            "environment",
            root.clone(),
        )
        .unwrap();
    let a = coordinate(current_product(&windows, &app, window_a));
    app.remove_resource(scope_a, TEXT_FONT_STACK).unwrap();
    assert_invalidations(&mut app, &[a]);
    windows
        .publish_window(
            &mut app,
            &mut RecordingServices::default(),
            window_a,
            bounds(),
            "environment",
            root.clone(),
        )
        .unwrap();
    assert_published_text(&mut windows, &mut app, window_a, &hidden_theme, 44);
    assert_invalidations(&mut app, &[]);
    assert_eq!(
        app.window_publication_head(scope_b).unwrap(),
        Some(current_product(&windows, &app, window_b).id)
    );
    assert_eq!(app.restart_reason(), None);
    assert_eq!(
        windows
            .shutdown(&mut app, &mut RecordingServices::default())
            .unwrap()
            .closed_windows(),
        2
    );
}

#[test]
fn stale_environment_rejects_before_callback_and_republish_uses_exact_current_identity() {
    let mut app = Application::new();
    let (window, scope) = bind_window(&mut app, 4, None);
    let before_theme = configured_theme("before", 17.0, "#123456");
    app.provide_resource(scope, THEME, before_theme.clone())
        .unwrap();
    assert_invalidations(&mut app, &[]);
    app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(41))
        .unwrap();
    assert_invalidations(&mut app, &[]);
    app.set_global(configured_theme("legacy decoy", 91.0, "#ff0000"));
    app.set_global(TextFontStackKey(999));
    let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
    let root = app.new_entity(PlainView).unwrap();
    let old_head = windows
        .publish_window(
            &mut app,
            &mut RecordingServices::default(),
            window,
            bounds(),
            "environment",
            root.clone(),
        )
        .unwrap();
    let (old_key, old_fingerprint) =
        assert_published_text(&mut windows, &mut app, window, &before_theme, 41);
    let old = current_product(&windows, &app, window);
    let old_coordinate = coordinate(old);
    let old_binding = only_binding(old);
    let old_root = old.root;
    let old_frame_storage = old.candidate.frame.storage_measurements();
    assert_invalidations(&mut app, &[]);
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    assert!(
        current_product(&windows, &app, window)
            .prepare_preserved_window_ui_shell(
                &app,
                draft.id(),
                old_binding,
                vec![old_binding.placement],
                None,
            )
            .unwrap()
            .is_some()
    );
    drop(draft);

    let current_theme = configured_theme("current", 23.0, "#abcdef");
    app.update_resource(scope, THEME, |theme, _| *theme = current_theme.clone())
        .unwrap();
    assert_invalidations(&mut app, &[old_coordinate]);
    app.update_resource(scope, TEXT_FONT_STACK, |key, _| key.0 = 77)
        .unwrap();
    assert_invalidations(&mut app, &[old_coordinate]);
    let draft = app
        .begin_window_publication(windows.authority.as_ref().unwrap(), scope)
        .unwrap();
    assert!(
        current_product(&windows, &app, window)
            .prepare_preserved_window_ui_shell(
                &app,
                draft.id(),
                old_binding,
                vec![old_binding.placement],
                None,
            )
            .unwrap()
            .is_none()
    );
    drop(draft);

    for execution_phase in [
        UiWindowExecutionPhase::Layout,
        UiWindowExecutionPhase::Paint,
    ] {
        let mut called = false;
        let result = with_current_product_phase(
            &mut windows.publications,
            &mut app,
            windows.authority.as_ref().unwrap(),
            window,
            execution_phase,
            None,
            |_tree, _app, _phase| called = true,
        );
        assert!(
            matches!(result, Err(AuthoringError::StaleWindowEnvironment { window: rejected }) if rejected == window)
        );
        assert!(
            !called,
            "a stale environment must reject before entering the phase callback"
        );
        assert_eq!(app.window_publication_head(scope).unwrap(), Some(old_head));
        assert_eq!(windows.publications.len(), 1);
        let old = current_product(&windows, &app, window);
        assert_eq!(old.root, old_root);
        assert_eq!(
            old.candidate.frame.storage_measurements(),
            old_frame_storage
        );
        assert_eq!(
            old.candidate
                .frame
                .environment
                .as_ref()
                .unwrap()
                .cache_key(),
            old_key
        );
        assert_eq!(
            old.candidate
                .frame
                .environment
                .as_ref()
                .unwrap()
                .theme()
                .name,
            "before"
        );
        assert_eq!(
            old.retained_field_inventory(None),
            WindowUiProductInventory::Complete
        );
        assert_eq!(app.restart_reason(), None);
    }
    let mut dispatch_called = false;
    let dispatch_result = with_current_product_phase(
        &mut windows.publications,
        &mut app,
        windows.authority.as_ref().unwrap(),
        window,
        UiWindowExecutionPhase::Dispatch,
        None,
        |_tree, _app, _phase| dispatch_called = true,
    );
    assert!(
        dispatch_result.is_ok(),
        "input may finish on its old snapshot"
    );
    assert!(dispatch_called);
    assert_invalidations(&mut app, &[]);

    let current_head = windows
        .publish_window(
            &mut app,
            &mut RecordingServices::default(),
            window,
            bounds(),
            "environment",
            root.clone(),
        )
        .unwrap();
    assert_ne!(current_head, old_head);
    assert!(!windows.publications.contains_key(&old_head));
    let (current_key, current_fingerprint) =
        assert_published_text(&mut windows, &mut app, window, &current_theme, 77);
    assert_ne!(current_key, old_key);
    assert_ne!(current_fingerprint, old_fingerprint);
    let current = current_product(&windows, &app, window);
    let current_coordinate = coordinate(current);
    let current_environment = current
        .candidate
        .frame
        .environment
        .as_ref()
        .unwrap()
        .clone();
    assert_invalidations(&mut app, &[]);

    // Equal values and Theme revisions must not hide a new Resource slot generation.
    app.remove_resource(scope, THEME).unwrap();
    assert_invalidations(&mut app, &[current_coordinate]);
    app.provide_resource(scope, THEME, current_theme.clone())
        .unwrap();
    assert_invalidations(&mut app, &[current_coordinate]);
    app.remove_resource(scope, TEXT_FONT_STACK).unwrap();
    assert_invalidations(&mut app, &[current_coordinate]);
    app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(77))
        .unwrap();
    assert_invalidations(&mut app, &[current_coordinate]);
    assert_eq!(
        app.window_publication_head(scope).unwrap(),
        Some(current_head)
    );
    let replacement_head = windows
        .publish_window(
            &mut app,
            &mut RecordingServices::default(),
            window,
            bounds(),
            "environment",
            root.clone(),
        )
        .unwrap();
    assert_ne!(replacement_head, current_head);
    let (replacement_key, replacement_fingerprint) =
        assert_published_text(&mut windows, &mut app, window, &current_theme, 77);
    let replacement = current_product(&windows, &app, window)
        .candidate
        .frame
        .environment
        .as_ref()
        .unwrap();
    assert_eq!(
        replacement.theme().revision(),
        current_environment.theme().revision()
    );
    assert_eq!(
        replacement.font_stack_key(),
        current_environment.font_stack_key()
    );
    for (before, after) in current_environment
        .dependencies()
        .into_iter()
        .zip(replacement.dependencies())
    {
        assert_ne!(before.resolved_slot(), after.resolved_slot());
    }
    assert_ne!(replacement_key, current_key);
    assert_ne!(replacement_fingerprint, current_fingerprint);
    assert_invalidations(&mut app, &[]);
    assert_eq!(app.restart_reason(), None);
    assert_eq!(
        windows
            .shutdown(&mut app, &mut RecordingServices::default())
            .unwrap()
            .closed_windows(),
        1
    );
}

struct MutatingView {
    scope: ScopeId,
    mutate: Rc<Cell<bool>>,
}

impl View for MutatingView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        MutateDuringLowering {
            scope: self.scope,
            mutate: Rc::clone(&self.mutate),
        }
    }
}

struct MutateDuringLowering {
    scope: ScopeId,
    mutate: Rc<Cell<bool>>,
}

impl IntoElement for MutateDuringLowering {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for MutateDuringLowering {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        if self.mutate.replace(false) {
            cx.application_mut_for_test()
                .update_resource(self.scope, TEXT_FONT_STACK, |key, _| key.0 += 1)
                .unwrap();
        }
        let mut text = TextProps::new(TEXT);
        text.wrap = TextWrap::None;
        cx.lower_forward(text, output);
    }
}

#[test]
fn environment_change_during_lowering_aborts_candidate_without_replacing_current_head() {
    let mut app = Application::new();
    let (window, scope) = bind_window(&mut app, 5, None);
    app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(5))
        .unwrap();
    assert_invalidations(&mut app, &[]);
    let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
    let mutate = Rc::new(Cell::new(false));
    let root = app
        .new_entity(MutatingView {
            scope,
            mutate: Rc::clone(&mutate),
        })
        .unwrap();
    let old_head = windows
        .publish_window(
            &mut app,
            &mut RecordingServices::default(),
            window,
            bounds(),
            "environment",
            root.clone(),
        )
        .unwrap();
    let old = current_product(&windows, &app, window);
    let old_coordinate = coordinate(old);
    let old_root = old.root;
    let old_key = old
        .candidate
        .frame
        .environment
        .as_ref()
        .unwrap()
        .cache_key();
    assert_invalidations(&mut app, &[]);

    mutate.set(true);
    let result = windows.publish_window(
        &mut app,
        &mut RecordingServices::default(),
        window,
        bounds(),
        "environment",
        root.clone(),
    );
    assert_invalidations(&mut app, &[old_coordinate]);
    assert!(
        matches!(result, Err(AuthoringError::StaleWindowEnvironment { window: rejected }) if rejected == window)
    );
    assert!(!mutate.get());
    assert_eq!(app.window_publication_head(scope).unwrap(), Some(old_head));
    assert_eq!(windows.publications.len(), 1);
    let old = current_product(&windows, &app, window);
    assert_eq!(old.root, old_root);
    assert_eq!(only_binding(old).entity, root.id());
    assert_eq!(
        old.candidate
            .frame
            .environment
            .as_ref()
            .unwrap()
            .cache_key(),
        old_key
    );
    assert!(
        old.candidate
            .frame
            .environment
            .as_ref()
            .unwrap()
            .is_stale(&app)
            .unwrap()
    );
    assert_eq!(app.restart_reason(), None);

    let replacement = windows
        .publish_window(
            &mut app,
            &mut RecordingServices::default(),
            window,
            bounds(),
            "environment",
            root.clone(),
        )
        .unwrap();
    assert_ne!(replacement, old_head);
    assert_published_text(
        &mut windows,
        &mut app,
        window,
        &Theme::framework_default(),
        6,
    );
    assert_invalidations(&mut app, &[]);
    assert_eq!(windows.publications.len(), 1);
    assert_eq!(app.restart_reason(), None);
    assert_eq!(
        windows
            .shutdown(&mut app, &mut RecordingServices::default())
            .unwrap()
            .closed_windows(),
        1
    );
}

struct PatchParent {
    child: Entity<MutatingView>,
}

impl View for PatchParent {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.child.clone()
    }
}

#[test]
fn complete_and_partial_patches_reject_environment_changes_after_authoring_capture() {
    for complete in [true, false] {
        let mut app = Application::new();
        let (window, scope) = bind_window(&mut app, 6, None);
        app.provide_resource(scope, TEXT_FONT_STACK, TextFontStackKey(5))
            .unwrap();
        let mut windows = WindowUiRuntime::attach(&mut app).unwrap();
        let mutate = Rc::new(Cell::new(false));
        let child = app
            .new_entity(MutatingView {
                scope,
                mutate: mutate.clone(),
            })
            .unwrap();
        let root = app
            .new_entity(PatchParent {
                child: child.clone(),
            })
            .unwrap();
        let source = windows
            .publish_window(
                &mut app,
                &mut RecordingServices::default(),
                window,
                bounds(),
                "environment",
                root.clone(),
            )
            .unwrap();
        assert_invalidations(&mut app, &[]);

        let expected = {
            let current = windows.publications.get(&source).unwrap();
            let expected: Vec<_> = current
                .placements
                .values()
                .map(|binding| (scope, binding.placement, source))
                .collect();
            let entity = if complete { root.id() } else { child.id() };
            let binding = *current
                .placements
                .values()
                .find(|binding| binding.entity == entity)
                .unwrap();
            let snapshot = current.capture_placement_authoring_snapshot().unwrap();
            let mut frame = app.begin_window_publication_frame_scope();
            let authority = windows.authority.as_ref().unwrap();
            let draft = app.begin_window_publication(authority, scope).unwrap();
            app.bind_window_publication_frame_scope(authority, &draft, &mut frame)
                .unwrap();
            let shell = if complete {
                None
            } else {
                Some(
                    current
                        .prepare_preserved_window_ui_shell(
                            &app,
                            draft.id(),
                            binding,
                            snapshot.source_placement_ids(binding.placement).unwrap(),
                            None,
                        )
                        .unwrap()
                        .expect("the nested patch has one valid source-environment hole"),
                )
            };
            let route = windows
                .placement_authoring_routes
                .get_mut(&binding.placement)
                .unwrap();
            let attempt = app.begin_view_render(&draft, binding.placement).unwrap();
            mutate.set(true);
            let patch = crate::authoring::prepare_window_placement_authoring_patch(
                route,
                attempt,
                &mut app,
                window,
                bounds(),
                &draft,
                &snapshot,
            )
            .unwrap();
            let rejected = match shell {
                Some(shell) => match shell.compose(&app, &mut frame, patch, None, None) {
                    Ok(_) => panic!("a partial patch must reject its stale authoring environment"),
                    Err(error) => error,
                },
                None => {
                    match current.compose_complete_placement_patch(&app, &mut frame, patch, None) {
                        Ok(_) => panic!(
                            "a complete patch must retain and reject its stale authoring capture"
                        ),
                        Err(error) => error,
                    }
                }
            };
            assert!(
                matches!(rejected, AuthoringError::StaleWindowEnvironment { window: rejected } if rejected == window)
            );
            assert_eq!(route.anchor_publication(), source);
            drop(draft);
            frame.finish().unwrap();
            expected
        };
        assert!(!mutate.get());
        assert_invalidations(&mut app, &expected);
        assert_eq!(app.window_publication_head(scope).unwrap(), Some(source));
        assert_eq!(windows.publications.len(), 1);
        assert_eq!(app.restart_reason(), None);

        windows
            .publish_window(
                &mut app,
                &mut RecordingServices::default(),
                window,
                bounds(),
                "environment",
                root.clone(),
            )
            .unwrap();
        assert_published_text(&mut windows, &mut app, window, &Theme::default(), 6);
        assert_eq!(app.restart_reason(), None);
        assert_eq!(
            windows
                .shutdown(&mut app, &mut RecordingServices::default())
                .unwrap()
                .closed_windows(),
            1
        );
    }
}
