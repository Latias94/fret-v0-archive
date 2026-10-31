use fret_core::{AppWindowId, Event, Point, Px, Rect, Size};
use fret_runtime::resource::ScopeKey;
use fret_runtime::{
    Application, Entity, PlatformTextInputQuery, PlatformTextInputQueryResult, Utf16Range,
};
use fret_ui::authoring::{ActionFailure, TextEdit, text_input};
use fret_ui::element::{LayoutStyle, Length, SizeStyle, TextInputProps};
use fret_ui::publication::WindowUiRuntime;
use fret_ui::{IntoElement, View, ViewCx};

mod support;

struct Draft {
    value: String,
    calls: usize,
    reject: bool,
}

impl View for Draft {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let mut props = TextInputProps::controlled(self.value.clone());
        props.layout = LayoutStyle {
            size: SizeStyle {
                width: Length::Px(Px(300.0)),
                height: Length::Px(Px(40.0)),
                ..Default::default()
            },
            ..Default::default()
        };
        props.test_id = Some("controlled.draft".into());
        text_input(props).on_edit(cx.listener(|view, edit: TextEdit, _| {
            if view.value.as_str() != edit.previous.as_ref() {
                return Err(ActionFailure::new(
                    "draft.stale",
                    "The previous value changed",
                ));
            }
            view.calls += 1;
            view.value = edit.value;
            if view.reject {
                return Err(ActionFailure::new(
                    "draft.refused",
                    "Reject after an entered mutation",
                ));
            }
            Ok(())
        }))
    }
}

struct Harness {
    app: Application,
    window: AppWindowId,
    view: Entity<Draft>,
    ui: WindowUiRuntime,
    services: support::FakeUiServices,
    bounds: Rect,
}

impl Harness {
    fn new() -> Self {
        let mut app = Application::new();
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(ScopeKey::from_u128(0x26_7e17), "controlled draft", None)
            .unwrap();
        app.bind_platform_window(window, scope).unwrap();
        app.set_global(fret_runtime::PlatformCapabilities::default());
        let mut keymap = fret_runtime::Keymap::empty();
        for (key, command) in [
            (fret_core::KeyCode::F1, "text.clear"),
            (fret_core::KeyCode::F2, "edit.paste"),
            (fret_core::KeyCode::F3, "edit.cut"),
        ] {
            let command = fret_runtime::CommandId::from(command);
            // Window scope intentionally exercises the application fallback after node dispatch.
            app.commands_mut()
                .register(command.clone(), fret_runtime::CommandMeta::new("Text test"));
            keymap.push_binding(fret_runtime::keymap::Binding {
                platform: fret_runtime::PlatformFilter::All,
                sequence: vec![fret_runtime::KeyChord::new(key, Default::default())],
                when: None,
                command: Some(command),
            });
        }
        app.provide_resource(
            app.app_scope(),
            fret_runtime::ui_resources::KEYMAP,
            fret_runtime::KeymapService { keymap },
        )
        .unwrap();
        let view = app
            .new_entity(Draft {
                value: String::new(),
                calls: 0,
                reject: false,
            })
            .unwrap();
        // SAFETY: this owner integration fixture controls the whole Application/UI lifetime.
        let ui = unsafe { WindowUiRuntime::attach_unchecked(&mut app) }.unwrap();
        let mut harness = Self {
            app,
            window,
            view,
            ui,
            services: support::FakeUiServices,
            bounds: Rect::new(Point::default(), Size::new(Px(320.0), Px(180.0))),
        };
        harness.publish();
        support::click_window(
            &mut harness.ui,
            &mut harness.app,
            window,
            harness.bounds,
            &mut harness.services,
        );
        harness
    }

    fn publish(&mut self) {
        self.publish_only();
        self.ui
            .layout_window(
                &mut self.app,
                self.window,
                &mut self.services,
                self.bounds,
                1.0,
            )
            .unwrap();
    }

    fn publish_only(&mut self) {
        self.ui
            .publish_window(
                &mut self.app,
                &mut self.services,
                self.window,
                self.bounds,
                "controlled-root",
                self.view.clone(),
            )
            .unwrap();
    }

    fn dispatch(&mut self, event: Event) -> Result<(), fret_ui::AuthoringError> {
        self.ui
            .dispatch_window_event(&mut self.app, self.window, &mut self.services, &event)
            .map(|_| ())
    }

    fn text(&mut self) -> Option<PlatformTextInputQueryResult> {
        self.ui
            .query_window_platform_text_input(
                &mut self.app,
                self.window,
                &mut self.services,
                1.0,
                &PlatformTextInputQuery::TextForRange {
                    range: Utf16Range::new(0, u32::MAX),
                },
            )
            .unwrap()
    }

    fn accessibility(
        &mut self,
        action: fret_core::SemanticsAction,
    ) -> Result<Option<fret_core::SemanticsActionOutcome>, fret_ui::AuthoringError> {
        assert!(
            self.ui
                .request_window_semantics_snapshot(&self.app, self.window)
                .unwrap()
        );
        self.ui
            .layout_window(
                &mut self.app,
                self.window,
                &mut self.services,
                self.bounds,
                1.0,
            )
            .unwrap();
        let snapshot = self
            .ui
            .current_window_semantics_snapshot(&self.app, self.window)
            .unwrap()
            .expect("current semantics publication");
        let target = snapshot
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.test_id.as_deref() == Some("controlled.draft"))
            .expect("controlled field semantics");
        assert!(target.actions.set_value);
        assert!(
            !target.actions.replace_selected_text,
            "an unsupported ingress is not advertised"
        );
        let request = fret_core::SemanticsActionRequest {
            window: self.window,
            tree: snapshot.tree(),
            revision: snapshot.revision(),
            target: target.id,
            action,
        };
        self.ui
            .dispatch_window_accessibility_action(&mut self.app, self.window, request)
    }

    fn close(mut self) {
        self.ui
            .close_window(&mut self.app, &mut self.services, self.window)
            .unwrap();
        self.ui.shutdown(&mut self.app, &mut self.services).unwrap();
    }
}

#[test]
fn controlled_text_accepts_successive_edits_without_reading_stale_props() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a".into())).unwrap();
    h.dispatch(Event::TextInput("😀".into())).unwrap();
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("a😀".into(), 2)
    );
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some("a😀".into())))
    );
    h.close();
}

#[test]
fn refused_controlled_text_preserves_kernel_but_keeps_entered_entity_mutation() {
    let mut h = Harness::new();
    h.view.update(&mut h.app, |v, _| v.reject = true).unwrap();
    let before = h.view.revision(&h.app).unwrap();
    assert!(h.dispatch(Event::TextInput("x".into())).is_err());
    assert_eq!(h.view.revision(&h.app).unwrap(), before + 1);
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("x".into(), 1)
    );
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some(String::new())))
    );
    h.close();
}

#[test]
fn ordinary_controlled_republication_preserves_focused_selection() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a😀".into())).unwrap();
    h.dispatch(Event::SetTextSelection {
        anchor: 5,
        focus: 1,
    })
    .unwrap();
    h.publish();
    assert_eq!(
        h.app
            .global::<fret_runtime::WindowTextInputSnapshotService>()
            .and_then(|service| service.snapshot(h.window))
            .and_then(|snapshot| snapshot.selection_utf16),
        Some((3, 1)),
        "the directed anchor/focus survives the ordinary echo"
    );
    let range =
        h.ui.query_window_platform_text_input(
            &mut h.app,
            h.window,
            &mut h.services,
            1.0,
            &PlatformTextInputQuery::SelectedTextRange,
        )
        .unwrap();
    assert_eq!(
        range,
        Some(PlatformTextInputQueryResult::Range(Some(Utf16Range::new(
            1, 3
        ))))
    );
    h.dispatch(Event::KeyDown {
        key: fret_core::KeyCode::ArrowRight,
        modifiers: fret_core::Modifiers {
            shift: true,
            ..Default::default()
        },
        repeat: false,
    })
    .unwrap();
    let selected =
        h.ui.query_window_platform_text_input(
            &mut h.app,
            h.window,
            &mut h.services,
            1.0,
            &PlatformTextInputQuery::SelectedTextRange,
        )
        .unwrap();
    assert_eq!(
        selected,
        Some(PlatformTextInputQueryResult::Range(Some(Utf16Range::new(
            3, 3
        ))))
    );
    h.close();
}

#[test]
fn controlled_preedit_changes_only_kernel_until_one_deduplicated_commit() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a".into())).unwrap();
    h.app.set_tick_id(fret_runtime::TickId(10));
    h.dispatch(Event::Ime(fret_core::ImeEvent::Preedit {
        text: "文".into(),
        cursor: Some((0, 3)),
    }))
    .unwrap();
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("a".into(), 1)
    );
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some("a文".into())))
    );
    h.app.set_tick_id(fret_runtime::TickId(11));
    h.dispatch(Event::Ime(fret_core::ImeEvent::Commit("文".into())))
        .unwrap();
    h.dispatch(Event::TextInput("文".into())).unwrap();
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("a文".into(), 2)
    );
    h.close();
}

#[test]
fn ignored_text_input_during_preedit_cannot_suppress_the_actual_commit() {
    let mut h = Harness::new();
    h.app.set_tick_id(fret_runtime::TickId(10));
    h.dispatch(Event::Ime(fret_core::ImeEvent::Preedit {
        text: "你".into(),
        cursor: Some((0, 3)),
    }))
    .unwrap();
    h.dispatch(Event::TextInput("你".into())).unwrap();
    h.dispatch(Event::Ime(fret_core::ImeEvent::Commit("你".into())))
        .unwrap();
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("你".into(), 1)
    );
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some("你".into())))
    );
    h.close();
}

#[test]
fn controlled_preedit_survives_an_unrelated_ordinary_publication() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a".into())).unwrap();
    h.dispatch(Event::Ime(fret_core::ImeEvent::Preedit {
        text: "文".into(),
        cursor: Some((0, 3)),
    }))
    .unwrap();
    h.publish();
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some("a文".into())))
    );
    h.dispatch(Event::Ime(fret_core::ImeEvent::Commit("文".into())))
        .unwrap();
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("a文".into(), 2)
    );
    h.close();
}

#[test]
fn rejected_text_command_is_consumed_without_an_application_fallback() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("abc".into())).unwrap();
    h.view.update(&mut h.app, |v, _| v.reject = true).unwrap();
    drop(h.app.take_effects());
    let result = h.dispatch(Event::KeyDown {
        key: fret_core::KeyCode::F1,
        modifiers: Default::default(),
        repeat: false,
    });
    assert!(
        result.is_err(),
        "the text listener refuses the clear command"
    );
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some("abc".into())))
    );
    let effects = h.app.take_effects();
    assert!(
        !effects.accepted().iter().any(|effect| matches!(
            effect.payload(),
            fret_runtime::Effect::Command { .. } | fret_runtime::Effect::ClipboardWriteText { .. }
        )),
        "a rejected node command cannot fall through to the app"
    );
    h.close();
}

#[test]
fn pending_clipboard_completion_uses_the_new_publication_once_before_paint() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a".into())).unwrap();
    drop(h.app.take_effects());
    h.dispatch(Event::KeyDown {
        key: fret_core::KeyCode::F2,
        modifiers: Default::default(),
        repeat: false,
    })
    .unwrap();
    let effects = h.app.take_effects();
    let token = effects
        .accepted()
        .iter()
        .find_map(|effect| match effect.payload() {
            fret_runtime::Effect::ClipboardReadText { window, token } if *window == h.window => {
                Some(*token)
            }
            _ => None,
        })
        .expect("the real paste command requests one read");
    drop(effects);
    h.publish_only();
    h.dispatch(Event::ClipboardReadText {
        token,
        text: "文".into(),
    })
    .unwrap();
    h.dispatch(Event::ClipboardReadText {
        token,
        text: "duplicate".into(),
    })
    .unwrap();
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("a文".into(), 2)
    );
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some("a文".into())))
    );
    h.close();
}

#[test]
fn external_replacement_does_not_orphan_a_pending_clipboard_read() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a".into())).unwrap();
    drop(h.app.take_effects());
    h.dispatch(Event::KeyDown {
        key: fret_core::KeyCode::F2,
        modifiers: Default::default(),
        repeat: false,
    })
    .unwrap();
    let effects = h.app.take_effects();
    let token = effects
        .accepted()
        .iter()
        .find_map(|effect| match effect.payload() {
            fret_runtime::Effect::ClipboardReadText { token, .. } => Some(*token),
            _ => None,
        })
        .unwrap();
    drop(effects);
    let scope = h.app.window_scope_for_platform_window(h.window).unwrap();
    let head = h.app.window_publication_head(scope).unwrap();
    h.view
        .update(&mut h.app, |view, _| view.value = "reset".into())
        .unwrap();
    let result = h.ui.publish_window(
        &mut h.app,
        &mut h.services,
        h.window,
        h.bounds,
        "controlled-root",
        h.view.clone(),
    );
    assert!(matches!(
        result,
        Err(fret_ui::AuthoringError::ControlledTextContinuationRejected { .. })
    ));
    assert_eq!(h.app.window_publication_head(scope).unwrap(), head);
    h.view
        .update(&mut h.app, |view, _| view.value = "a".into())
        .unwrap();
    h.dispatch(Event::ClipboardReadText {
        token,
        text: "文".into(),
    })
    .unwrap();
    assert_eq!(
        h.view.read(&h.app, |view| view.value.clone()).unwrap(),
        "a文"
    );
    h.close();
}

#[test]
fn platform_replacement_refusal_preserves_live_text_and_emits_no_edit_effects() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a😀".into())).unwrap();
    h.view.update(&mut h.app, |v, _| v.reject = true).unwrap();
    drop(h.app.take_effects());
    assert!(
        h.ui.replace_window_platform_text_input(
            &mut h.app,
            h.window,
            &mut h.services,
            1.0,
            Utf16Range::new(3, 1),
            "文"
        )
        .is_err()
    );
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some("a😀".into())))
    );
    assert_eq!(h.view.read(&h.app, |v| v.value.clone()).unwrap(), "a文");
    assert!(h.app.take_effects().accepted().is_empty());
    h.close();
}

#[test]
fn platform_mark_echo_and_commit_share_the_typed_receiver_and_deduper() {
    let mut h = Harness::new();
    h.dispatch(Event::TextInput("a😀".into())).unwrap();
    h.app.set_tick_id(fret_runtime::TickId(30));
    assert_eq!(
        h.ui.replace_and_mark_window_platform_text_input(
            &mut h.app,
            h.window,
            &mut h.services,
            1.0,
            Utf16Range::new(1, 3),
            "文",
            Some(Utf16Range::new(1, 2)),
            Some(Utf16Range::new(1, 2)),
        )
        .unwrap(),
        Some(true)
    );
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("a😀".into(), 1)
    );
    h.publish_only();
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some("a文😀".into())))
    );
    assert_eq!(
        h.ui.replace_and_mark_window_platform_text_input(
            &mut h.app,
            h.window,
            &mut h.services,
            1.0,
            Utf16Range::new(1, 2),
            "文字",
            None,
            None,
        )
        .unwrap(),
        Some(true)
    );
    h.dispatch(Event::TextInput("文字".into())).unwrap();
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("a文字".into(), 2)
    );
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some("a文字".into())))
    );
    h.close();
}

#[test]
fn accessibility_set_value_uses_the_typed_receiver_and_preserves_refusal() {
    let mut h = Harness::new();
    let set_value = |text: &str| {
        fret_core::SemanticsAction::SetValue(fret_core::SemanticsActionValue::Text(text.into()))
    };
    assert_eq!(
        h.accessibility(set_value("a😀")).unwrap(),
        Some(fret_core::SemanticsActionOutcome::Handled)
    );
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("a😀".into(), 1)
    );
    h.publish();
    h.view
        .update(&mut h.app, |view, _| view.reject = true)
        .unwrap();
    assert!(h.accessibility(set_value("refused")).is_err());
    assert_eq!(
        h.text(),
        Some(PlatformTextInputQueryResult::Text(Some("a😀".into())))
    );
    assert_eq!(
        h.view.read(&h.app, |v| (v.value.clone(), v.calls)).unwrap(),
        ("refused".into(), 2)
    );
    h.close();
}

struct LegacySourceReviewView {
    model: fret_runtime::ModelId,
    read_only: bool,
    listener: bool,
}

impl View for LegacySourceReviewView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let mut props = TextInputProps::new(self.model);
        props.read_only = self.read_only;
        let input = text_input(props);
        if self.listener {
            input.on_edit(cx.listener(|_, _: TextEdit, _| {
                Err(ActionFailure::new("legacy.refused", "Refuse every edit"))
            }))
        } else {
            input
        }
    }
}

#[test]
fn ordinary_controlled_constructor_rejects_every_legacy_source_before_replacing_the_head() {
    for read_only in [false, true] {
        for listener in [false, true] {
            let mut h = Harness::new();
            let model = h.app.models_mut().insert("seed".to_string());
            let scope = h.app.window_scope_for_platform_window(h.window).unwrap();
            let head = h.app.window_publication_head(scope).unwrap();
            let view = h
                .app
                .new_entity(LegacySourceReviewView {
                    model: model.id(),
                    read_only,
                    listener,
                })
                .unwrap();
            let result = h.ui.publish_window(
                &mut h.app,
                &mut h.services,
                h.window,
                h.bounds,
                "controlled-root",
                view.clone(),
            );
            assert!(
                matches!(
                    result,
                    Err(fret_ui::AuthoringError::TextInputRequiresControlledSource { .. })
                ),
                "controlled constructor accepted legacy source: read_only={read_only}, listener={listener}"
            );
            assert_eq!(h.app.window_publication_head(scope).unwrap(), head);
            assert_eq!(h.app.models().get_cloned(&model).as_deref(), Some("seed"));
            h.close();
        }
    }
}

struct TransformedReviewView;

struct PointRecordingServices {
    inner: support::FakeUiServices,
    hit_x: Option<f32>,
}

impl fret_core::TextService for PointRecordingServices {
    fn prepare(
        &mut self,
        input: &fret_core::TextInput,
        constraints: fret_core::TextConstraints,
    ) -> (fret_core::TextBlobId, fret_core::TextMetrics) {
        fret_core::TextService::prepare(&mut self.inner, input, constraints)
    }
    fn release(&mut self, blob: fret_core::TextBlobId) {
        fret_core::TextService::release(&mut self.inner, blob);
    }
    fn hit_test_point(
        &mut self,
        _: fret_core::TextBlobId,
        point: Point,
    ) -> fret_core::HitTestResult {
        self.hit_x = Some(point.x.0);
        fret_core::HitTestResult {
            index: 1,
            affinity: fret_core::CaretAffinity::Downstream,
        }
    }
}
impl fret_core::PathService for PointRecordingServices {
    fn prepare(
        &mut self,
        commands: &[fret_core::PathCommand],
        style: fret_core::PathStyle,
        constraints: fret_core::PathConstraints,
    ) -> (fret_core::PathId, fret_core::PathMetrics) {
        fret_core::PathService::prepare(&mut self.inner, commands, style, constraints)
    }
    fn release(&mut self, path: fret_core::PathId) {
        fret_core::PathService::release(&mut self.inner, path);
    }
}
impl fret_core::SvgService for PointRecordingServices {
    fn register_svg(&mut self, bytes: &[u8]) -> fret_core::SvgId {
        fret_core::SvgService::register_svg(&mut self.inner, bytes)
    }
    fn unregister_svg(&mut self, id: fret_core::SvgId) -> bool {
        fret_core::SvgService::unregister_svg(&mut self.inner, id)
    }
}
impl fret_core::MaterialService for PointRecordingServices {
    fn register_material(
        &mut self,
        desc: fret_core::MaterialDescriptor,
    ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
        fret_core::MaterialService::register_material(&mut self.inner, desc)
    }
    fn unregister_material(&mut self, id: fret_core::MaterialId) -> bool {
        fret_core::MaterialService::unregister_material(&mut self.inner, id)
    }
}

impl View for TransformedReviewView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        use fret_ui::authoring::{ElementNode, ParentElement};
        use fret_ui::element::{ElementKind, RenderTransformProps};
        let mut props = TextInputProps::controlled("abc");
        props.read_only = true;
        props.layout.size.width = Length::Px(Px(300.0));
        props.layout.size.height = Length::Px(Px(40.0));
        ElementNode::new(ElementKind::RenderTransform(RenderTransformProps {
            transform: fret_core::Transform2D::translation(Point::new(Px(100.0), Px(50.0))),
            ..Default::default()
        }))
        .child(text_input(props))
    }
}

#[test]
fn controlled_platform_range_bounds_follow_the_visual_target_before_paint() {
    let mut h = Harness::new();
    let view = h.app.new_entity(TransformedReviewView).unwrap();
    h.bounds.size.width = Px(420.0);
    h.ui.publish_window(
        &mut h.app,
        &mut h.services,
        h.window,
        h.bounds,
        "transformed-root",
        view.clone(),
    )
    .unwrap();
    h.ui.layout_window(&mut h.app, h.window, &mut h.services, h.bounds, 1.0)
        .unwrap();
    for down in [true, false] {
        let position = Point::new(Px(124.0), Px(74.0));
        let event = if down {
            fret_core::PointerEvent::Down {
                position,
                button: fret_core::MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
                pointer_id: fret_core::PointerId(9),
                pointer_type: fret_core::PointerType::Mouse,
            }
        } else {
            fret_core::PointerEvent::Up {
                position,
                button: fret_core::MouseButton::Left,
                modifiers: Default::default(),
                is_click: true,
                click_count: 1,
                pointer_id: fret_core::PointerId(9),
                pointer_type: fret_core::PointerType::Mouse,
            }
        };
        h.dispatch(Event::Pointer(event)).unwrap();
    }
    let result =
        h.ui.query_window_platform_text_input(
            &mut h.app,
            h.window,
            &mut h.services,
            1.0,
            &PlatformTextInputQuery::BoundsForRange {
                range: Utf16Range::new(0, 0),
            },
        )
        .unwrap();
    let Some(PlatformTextInputQueryResult::Bounds(Some(rect))) = result else {
        panic!("the focused controlled input supplies range bounds");
    };
    assert!(
        rect.origin.x.0 >= 100.0 && rect.origin.y.0 >= 50.0,
        "range bounds ignored the current visual transform: {rect:?}"
    );
    let mut services = PointRecordingServices {
        inner: support::FakeUiServices,
        hit_x: None,
    };
    let hit =
        h.ui.query_window_platform_text_input(
            &mut h.app,
            h.window,
            &mut services,
            1.0,
            &PlatformTextInputQuery::CharacterIndexForPoint {
                point: Point::new(Px(124.0), Px(74.0)),
            },
        )
        .unwrap();
    assert_eq!(hit, Some(PlatformTextInputQueryResult::Index(Some(1))));
    assert_eq!(
        services.hit_x,
        Some(16.0),
        "window coordinates are inverse-mapped before text-local hit testing"
    );
    h.close();
}
