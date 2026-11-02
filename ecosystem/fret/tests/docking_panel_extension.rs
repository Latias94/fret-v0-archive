use std::cell::Cell;
use std::rc::Rc;

use fret::application::{self, WindowKey};
use fret::authoring::{ParentElement, column, text};
use fret::extension::point::ContributionMode;
use fret::extension::{
    Change, ExtensionId, InstallOutcome, LocalContributionKey, Operation, OperationKind,
    PollOutcome, ReplaceOutcome, ReplacementPolicy, UninstallOutcome, Version,
};
use fret::testing::{
    TestApp, TestExitOutcome, TestFrameOutcome, TestWindow, TestWindowCloseOutcome,
};
use fret::{Extension, IntoElement, View, ViewCx};
use fret_docking::extension::{PANELS, PanelDescriptor};

const HOST: ExtensionId = ExtensionId::from_u128(0x15a0);
const FIRST_PROVIDER: ExtensionId = ExtensionId::from_u128(0x15a1);
const SECOND_PROVIDER: ExtensionId = ExtensionId::from_u128(0x15a2);
const POINT_KEY: LocalContributionKey = LocalContributionKey::from_u128(1);
const PANEL_KEY: LocalContributionKey = LocalContributionKey::from_u128(7);
const PANELS_WINDOW: WindowKey = WindowKey::new("docking-panels");
const UNRELATED_WINDOW: WindowKey = WindowKey::new("unrelated");

struct PanelMenu {
    renders: Rc<Cell<usize>>,
}

impl View for PanelMenu {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        cx.observe_extension_point(PANELS, |entries| {
            let children = entries
                .iter()
                .map(|entry| {
                    let provider = entry.provider();
                    let key = entry.local_key();
                    (
                        (provider.as_u128(), key.as_u128()),
                        text(entry.value().title.clone()).test_id(format!(
                            "docking.panel.{provider}.{key}.{}",
                            entry.value().title
                        )),
                    )
                })
                .collect::<Vec<_>>();
            column()
                .test_id(format!("docking.panels.count.{}", entries.len()))
                .keyed_children(children)
        })
    }
}

struct UnrelatedView {
    renders: Rc<Cell<usize>>,
}

impl View for UnrelatedView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        text("Unrelated view").test_id("docking.unrelated")
    }
}

fn host_extension() -> Extension {
    let mut builder = Extension::builder(HOST, "docking-panel-host", Version::new(1, 0, 0))
        .expect("the host Extension identity is valid");
    builder
        .extension_point(POINT_KEY, PANELS)
        .expect("the host declares the official docking panel contract");
    builder
        .finish()
        .expect("the host has no activation recipes")
}

fn panel_provider(id: ExtensionId, version: Version, title: &str) -> Extension {
    let mut builder = Extension::builder(id, "docking-panel-provider", version)
        .expect("the provider Extension identity is valid");
    builder
        .required_dependency(HOST)
        .expect("the provider requires the panel declaration host");
    builder
        .replacement_policy(ReplacementPolicy::Reset)
        .expect("the metadata provider permits replacement");
    builder
        .contribute_app(
            PANEL_KEY,
            PANELS,
            0,
            ContributionMode::Multiple,
            &PanelDescriptor {
                title: title.to_owned(),
            },
        )
        .expect("the provider contributes official App-scoped panel metadata");
    builder
        .finish()
        .expect("the metadata provider has no activation recipes")
}

fn assert_panels(app: &TestApp, window: TestWindow, expected: &[(ExtensionId, &str)]) {
    let mut actual: Vec<_> = app
        .published_test_ids(window)
        .into_iter()
        .map(|id| id.to_string())
        .collect();
    let mut expected_ids: Vec<_> = expected
        .iter()
        .map(|(provider, title)| format!("docking.panel.{provider}.{PANEL_KEY}.{title}"))
        .collect();
    expected_ids.push(format!("docking.panels.count.{}", expected.len()));
    actual.sort();
    expected_ids.sort();
    assert_eq!(actual, expected_ids);
}

fn finish_pending(app: &mut TestApp, mut operation: Operation) -> Change {
    let kind = operation.kind();
    let extension = operation.extension();
    for _ in 0..32 {
        assert_eq!(operation.kind(), kind);
        assert_eq!(operation.extension(), extension);
        match app.extensions().poll(operation) {
            PollOutcome::Pending(pending) => operation = pending,
            PollOutcome::Committed(change) => return change,
            outcome => panic!("unexpected metadata operation outcome: {outcome:?}"),
        }
    }
    panic!("metadata operation did not complete within 32 polls");
}

fn assert_clean_shutdown(mut app: TestApp) {
    for window in app.windows().to_vec() {
        let mut close = app.close_window(window);
        for _ in 0..32 {
            match close {
                TestWindowCloseOutcome::Pending => close = app.poll_window_close(window),
                TestWindowCloseOutcome::Closed => break,
                outcome => panic!("unexpected window close outcome: {outcome:?}"),
            }
        }
        assert_eq!(close, TestWindowCloseOutcome::Closed);
        assert!(app.window(window.key()).is_none());
        assert!(app.published_test_ids(window).is_empty());
    }
    let mut exit = app.begin_final_exit();
    for _ in 0..32 {
        match exit.poll() {
            TestExitOutcome::Pending { .. } => {}
            TestExitOutcome::Exited => return,
            outcome => panic!("unexpected final-exit outcome: {outcome:?}"),
        }
    }
    panic!("final exit did not complete within 32 polls");
}

#[test]
fn empty_panel_point_publishes_independent_providers_with_the_same_key_and_title() {
    let renders = Rc::new(Cell::new(0));
    let spec = application::new({
        let renders = Rc::clone(&renders);
        move |cx| cx.window(PANELS_WINDOW, PanelMenu { renders })
    })
    .extension(host_extension());
    let mut app = TestApp::start(spec)
        .unwrap_or_else(|failure| panic!("panel observation startup failed: {failure:?}"));
    let window = app.window(PANELS_WINDOW).unwrap();
    assert_panels(&app, window, &[]);
    assert_eq!(renders.get(), 1);
    assert_eq!(app.frame(), TestFrameOutcome::Idle);

    let mut expected = Vec::new();
    for (index, provider) in [FIRST_PROVIDER, SECOND_PROVIDER].into_iter().enumerate() {
        match app
            .extensions()
            .install(panel_provider(provider, Version::new(1, 0, 0), "Explorer"))
        {
            InstallOutcome::Installed(change) => {
                assert_eq!(change.operation(), OperationKind::Install);
                assert_eq!(change.extension(), provider);
            }
            outcome => panic!("panel provider install failed: {outcome:?}"),
        }
        assert_panels(&app, window, &expected);
        assert_eq!(renders.get(), index + 1);
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        expected.push((provider, "Explorer"));
        assert_panels(&app, window, &expected);
        assert_eq!(renders.get(), index + 2);
        assert_eq!(app.frame(), TestFrameOutcome::Idle);
    }

    assert_clean_shutdown(app);
}

#[test]
fn metadata_replacement_and_uninstall_republish_only_the_panel_observing_window() {
    let panel_renders = Rc::new(Cell::new(0));
    let unrelated_renders = Rc::new(Cell::new(0));
    let spec = application::new({
        let panel_renders = Rc::clone(&panel_renders);
        let unrelated_renders = Rc::clone(&unrelated_renders);
        move |cx| {
            (
                cx.window(
                    PANELS_WINDOW,
                    PanelMenu {
                        renders: panel_renders,
                    },
                ),
                cx.window(
                    UNRELATED_WINDOW,
                    UnrelatedView {
                        renders: unrelated_renders,
                    },
                ),
            )
        }
    })
    .extensions([
        host_extension(),
        panel_provider(FIRST_PROVIDER, Version::new(1, 0, 0), "Explorer"),
        panel_provider(SECOND_PROVIDER, Version::new(1, 0, 0), "Explorer"),
    ]);
    let mut app = TestApp::start(spec)
        .unwrap_or_else(|failure| panic!("panel observation startup failed: {failure:?}"));
    let window = app.window(PANELS_WINDOW).unwrap();
    let unrelated = app.window(UNRELATED_WINDOW).unwrap();
    let unrelated_ids = app.published_test_ids(unrelated);
    assert_eq!(unrelated_ids.len(), 1);
    assert_eq!(unrelated_ids[0].as_ref(), "docking.unrelated");
    assert_panels(
        &app,
        window,
        &[(FIRST_PROVIDER, "Explorer"), (SECOND_PROVIDER, "Explorer")],
    );
    assert_eq!((panel_renders.get(), unrelated_renders.get()), (1, 1));
    assert_eq!(app.frame(), TestFrameOutcome::Idle);

    // Synchronous lowering retains text and dependency stamps, not provider code or leases.
    let replaced = match app.extensions().replace(panel_provider(
        FIRST_PROVIDER,
        Version::new(1, 1, 0),
        "Search",
    )) {
        ReplaceOutcome::Committed(change) => change,
        ReplaceOutcome::Pending(operation) => finish_pending(&mut app, operation),
        outcome => panic!("metadata-only replacement did not commit: {outcome:?}"),
    };
    assert_eq!(replaced.operation(), OperationKind::Replace);
    assert_eq!(replaced.extension(), FIRST_PROVIDER);
    assert_panels(
        &app,
        window,
        &[(FIRST_PROVIDER, "Explorer"), (SECOND_PROVIDER, "Explorer")],
    );
    assert_eq!((panel_renders.get(), unrelated_renders.get()), (1, 1));
    assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
    assert_panels(
        &app,
        window,
        &[(FIRST_PROVIDER, "Search"), (SECOND_PROVIDER, "Explorer")],
    );
    assert_eq!((panel_renders.get(), unrelated_renders.get()), (2, 1));
    assert_eq!(app.published_test_ids(unrelated), unrelated_ids);
    assert_eq!(app.frame(), TestFrameOutcome::Idle);

    let mut expected = vec![(FIRST_PROVIDER, "Search"), (SECOND_PROVIDER, "Explorer")];
    for (index, provider) in [SECOND_PROVIDER, FIRST_PROVIDER].into_iter().enumerate() {
        let removed = match app.extensions().uninstall(provider) {
            UninstallOutcome::Committed(change) => change,
            UninstallOutcome::Pending(operation) => finish_pending(&mut app, operation),
            outcome => panic!("metadata-only uninstall did not commit: {outcome:?}"),
        };
        assert_eq!(removed.operation(), OperationKind::Uninstall);
        assert_eq!(removed.extension(), provider);
        assert_panels(&app, window, &expected);
        assert_eq!(
            (panel_renders.get(), unrelated_renders.get()),
            (index + 2, 1)
        );
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        expected.retain(|(remaining, _)| *remaining != provider);
        assert_panels(&app, window, &expected);
        assert_eq!(
            (panel_renders.get(), unrelated_renders.get()),
            (index + 3, 1)
        );
        assert_eq!(app.published_test_ids(unrelated), unrelated_ids);
        assert_eq!(app.frame(), TestFrameOutcome::Idle);
    }

    assert_clean_shutdown(app);
}
