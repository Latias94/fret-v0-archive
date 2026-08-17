use std::{cell::Cell, rc::Rc, sync::Arc};

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::lifecycle::{
    ApplicationLifecycleBootstrap, ApplicationLifecyclePort, LifecycleFinalExitOutcome,
    LifecycleInitialWindowBatchOpenOutcome, LifecycleInitialWindowRequest, LifecyclePortError,
    LifecycleWindowId, LifecycleWindowPublication, LifecycleWindowRequest,
    LifecycleWindowRetirement, LifecycleWindowRetirementToken,
};
use fret_runtime::resource::ScopeKey;
use fret_runtime::window_publication::WindowUiAuthority;
use fret_ui::authoring::{Element, ElementLoweringCx, ElementOutput};
use fret_ui::element::{ElementKind, TextProps, VirtualListOptions};
use fret_ui::publication::{
    InitialWindowUiBatchMember, LifecycleWindowUiStore, PreparedLifecycleWindowUiRetirement,
};
use fret_ui::{
    ComponentCx, Fragment, IntoElement, ParentElement, RenderOnce, View, ViewCx,
    VirtualListScrollHandle,
};

struct DirectElement {
    label: &'static str,
    lowers: Rc<Cell<u32>>,
}

impl IntoElement for DirectElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for DirectElement {
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        self.lowers.set(self.lowers.get() + 1);
        output.emit(cx.element(ElementKind::Text(TextProps::new(self.label)), Vec::new()));
    }
}

struct Badge {
    label: &'static str,
    renders: Rc<Cell<u32>>,
}

impl Badge {
    fn new(label: &'static str, renders: &Rc<Cell<u32>>) -> Self {
        Self {
            label,
            renders: Rc::clone(renders),
        }
    }
}

impl RenderOnce for Badge {
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        self.renders.set(self.renders.get() + 1);
        TextProps::new(self.label)
    }
}

struct FixtureRoot {
    direct_renders: Rc<Cell<u32>>,
    first_renders: Rc<Cell<u32>>,
    second_renders: Rc<Cell<u32>>,
    advanced_lowers: Rc<Cell<u32>>,
    virtual_row_renders: Rc<Cell<u32>>,
    virtual_scroll: VirtualListScrollHandle,
}

impl View for FixtureRoot {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let virtual_row_renders = Rc::clone(&self.virtual_row_renders);
        Fragment::new()
            .child(TextProps::new("primitive"))
            .child(DirectElement {
                label: "advanced",
                lowers: Rc::clone(&self.advanced_lowers),
            })
            .child(Badge::new("direct", &self.direct_renders))
            .children([
                Badge::new("first", &self.first_renders),
                Badge::new("second", &self.second_renders),
            ])
            .child(cx.virtual_list(
                Arc::<[u64]>::from([10, 20, 30, 40]),
                VirtualListOptions::fixed(Px(20.0), 1),
                &self.virtual_scroll,
                move |index, key| {
                    virtual_row_renders.set(virtual_row_renders.get() + 1);
                    TextProps::new(format!("virtual row {index}:{key}"))
                },
            ))
    }
}

struct FixtureTarget {
    platform_window: AppWindowId,
}

struct FixturePort {
    ui: LifecycleWindowUiStore,
    retirement: Option<FixtureRetirement>,
}

struct FixtureRetirement {
    token: u64,
    window: LifecycleWindowId,
    publication: LifecycleWindowPublication,
    prepared: PreparedLifecycleWindowUiRetirement,
}

impl FixturePort {
    fn new() -> Self {
        Self {
            ui: LifecycleWindowUiStore::new(),
            retirement: None,
        }
    }
}

impl ApplicationLifecyclePort for FixturePort {
    type WindowTarget = FixtureTarget;

    fn prepare_window_target(
        &mut self,
        platform_window: AppWindowId,
    ) -> Result<Self::WindowTarget, LifecyclePortError> {
        Ok(FixtureTarget { platform_window })
    }

    fn release_window_target(
        &mut self,
        _target: &mut Self::WindowTarget,
    ) -> Result<(), LifecyclePortError> {
        Ok(())
    }

    fn begin_window_retirement(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> Result<(), LifecyclePortError> {
        if target.platform_window != window.platform_window() || self.retirement.is_some() {
            return Err(LifecyclePortError::new(0x8501));
        }
        let LifecycleWindowPublication::Known(publication_id) = publication else {
            return Err(LifecyclePortError::new(0x8502));
        };
        let prepared = self
            .ui
            .prepare_window_retirement(
                app,
                authority,
                window.platform_window(),
                window.scope(),
                publication_id,
            )
            .map_err(|_| LifecyclePortError::new(0x8503))?;
        self.retirement = Some(FixtureRetirement {
            token: retirement.raw(),
            window,
            publication,
            prepared,
        });
        Ok(())
    }

    fn poll_window_retirement(
        &mut self,
        app: &mut Application,
        authority: &WindowUiAuthority,
        target: &mut Self::WindowTarget,
        retirement: &LifecycleWindowRetirementToken,
        window: LifecycleWindowId,
        publication: LifecycleWindowPublication,
    ) -> LifecycleWindowRetirement<LifecyclePortError> {
        if target.platform_window != window.platform_window() {
            return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(0x8504));
        }
        let Some(mut active) = self.retirement.take() else {
            return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(0x8505));
        };
        if active.token != retirement.raw()
            || active.window != window
            || active.publication != publication
        {
            return LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(0x8506));
        }
        match self
            .ui
            .poll_window_retirement(app, authority, &mut active.prepared)
        {
            Ok(None) => {
                self.retirement = Some(active);
                LifecycleWindowRetirement::Pending
            }
            Ok(Some(status)) => LifecycleWindowRetirement::Retired {
                recovery_required: status.recovery_required(),
            },
            Err(_) => LifecycleWindowRetirement::RecoveryRequired(LifecyclePortError::new(0x8507)),
        }
    }
}

impl Drop for FixturePort {
    fn drop(&mut self) {
        assert!(
            self.ui.is_empty(),
            "the fixture must retire every lifecycle-owned UI product before exit"
        );
        assert!(
            self.retirement.is_none(),
            "the fixture must finish the exact Window retirement before exit"
        );
    }
}

fn main() {
    let direct_renders = Rc::new(Cell::new(0));
    let first_renders = Rc::new(Cell::new(0));
    let second_renders = Rc::new(Cell::new(0));
    let advanced_lowers = Rc::new(Cell::new(0));
    let virtual_row_renders = Rc::new(Cell::new(0));
    let root = FixtureRoot {
        direct_renders: Rc::clone(&direct_renders),
        first_renders: Rc::clone(&first_renders),
        second_renders: Rc::clone(&second_renders),
        advanced_lowers: Rc::clone(&advanced_lowers),
        virtual_row_renders: Rc::clone(&virtual_row_renders),
        virtual_scroll: VirtualListScrollHandle::new(),
    };

    let window = AppWindowId::default();
    let bounds = Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    );
    let request = LifecycleInitialWindowRequest::new(
        LifecycleWindowRequest::new(window, ScopeKey::from_u128(0x8501), "fixture window", None),
        root,
    );
    let mut lifecycle = ApplicationLifecycleBootstrap::new(FixturePort::new())
        .attach_ui()
        .unwrap_or_else(|failure| {
            panic!(
                "the fixture lifecycle must acquire the sole UI authority: {}",
                failure.error()
            )
        });
    let opened = lifecycle.open_initial_window_batch(vec![request], |cx| {
        let lifecycle_window = cx
            .window(0)
            .expect("the initial fixture Window must have a lifecycle identity");
        let root = cx
            .take_root(0)
            .expect("the initial fixture Window must transfer its root exactly once");
        let member = InitialWindowUiBatchMember::new(
            lifecycle_window.platform_window(),
            bounds,
            "fixture-root",
            root,
        );
        let (port, authorization) = cx
            .take_port_and_ui_authorization()
            .expect("the initial fixture batch must issue one UI authorization");
        port.ui
            .publish_initial_window_batch(authorization, vec![member])
            .into_lifecycle_outcome(|_| LifecyclePortError::new(0x8508))
    });
    match opened {
        LifecycleInitialWindowBatchOpenOutcome::Committed { windows } => {
            assert_eq!(windows.len(), 1);
        }
        LifecycleInitialWindowBatchOpenOutcome::Rejected { error, .. } => {
            panic!(
                "the initial fixture Window was rejected: {:?}",
                error.cause()
            )
        }
        LifecycleInitialWindowBatchOpenOutcome::RecoveryRequired { error, .. } => {
            panic!(
                "the initial fixture Window required recovery: {:?}",
                error.cause()
            )
        }
    }

    assert_eq!(advanced_lowers.get(), 1);
    for renders in [&direct_renders, &first_renders, &second_renders] {
        assert_eq!(renders.get(), 1);
    }
    assert_eq!(virtual_row_renders.get(), 3);

    let mut exit = lifecycle.begin_final_exit();
    for _ in 0..16 {
        match exit.poll() {
            LifecycleFinalExitOutcome::Pending { .. } => {}
            LifecycleFinalExitOutcome::Exited => return,
            LifecycleFinalExitOutcome::ExitedWithFailure { first_failure, .. }
            | LifecycleFinalExitOutcome::RetainedAtProcessBoundary { first_failure, .. } => {
                panic!("the fixture lifecycle failed to exit: {first_failure:?}")
            }
        }
    }
    panic!("the fixture lifecycle did not reach Exited within the bounded poll budget");
}
