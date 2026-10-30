mod support;

use std::cell::RefCell;
use std::rc::Rc;

use fret_core::{AppWindowId, Point, Px, Rect, Size};
use fret_runtime::Application;
use fret_runtime::entity::Entity;
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes, ScopeId, ScopeKey};
use fret_runtime::window_publication::{
    InvalidatedViewPlacement, WindowPublicationError, WindowPublicationId,
};
use fret_ui::element::TextProps;
use fret_ui::publication::WindowUiRuntime;

fn attach_window_ui(
    app: &mut Application,
) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
    // SAFETY: this mechanism test owns the complete Application/Window UI lifecycle.
    unsafe { WindowUiRuntime::attach_unchecked(app) }
}
use fret_ui::{Fragment, IntoElement, ParentElement, View, ViewCx};
use slotmap::KeyData;

const COUNTER: Resource<u64> = Resource::transient(
    ResourceId::from_u128(0x3444_4001),
    "tests.view-tearout-counter",
    ResourceScopes::WINDOW,
);

struct ChildView {
    value: u64,
    resource_reads: Rc<RefCell<Vec<u64>>>,
}

impl View for ChildView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let counter = cx.read_resource(COUNTER, |value| *value)?;
        self.resource_reads.borrow_mut().push(counter);
        Ok(TextProps::new(format!("{}:{counter}", self.value)))
    }
}

struct ParentView {
    stationary: Entity<ChildView>,
    tearout: Entity<ChildView>,
    show_tearout: bool,
}

impl View for ParentView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let tearout = self.show_tearout.then(|| self.tearout.clone());
        Fragment::new()
            .keyed_child("stationary", self.stationary.clone())
            .optional_child(tearout)
    }
}

fn bounds() -> Rect {
    Rect::new(
        Point::new(Px(0.0), Px(0.0)),
        Size::new(Px(320.0), Px(180.0)),
    )
}

fn bind_window(app: &mut Application, index: u64) -> (AppWindowId, ScopeId) {
    let window = AppWindowId::from(KeyData::from_ffi(0x3444_4100 + index));
    let scope = app
        .create_window_scope(
            ScopeKey::from_u128(0x3444_4100 + u128::from(index)),
            "tear-out window",
            None,
        )
        .unwrap();
    app.bind_platform_window(window, scope).unwrap();
    (window, scope)
}

fn take_invalidations(app: &mut Application) -> Vec<InvalidatedViewPlacement> {
    app.take_invalidated_view_placements()
}

fn assert_single_invalidation(
    app: &mut Application,
    window: ScopeId,
    publication: WindowPublicationId,
) -> InvalidatedViewPlacement {
    let mut invalidated = take_invalidations(app);
    assert_eq!(invalidated.len(), 1);
    let invalidated = invalidated.pop().unwrap();
    assert_eq!(invalidated.window_scope(), window);
    assert_eq!(invalidated.publication_id(), publication);
    invalidated
}

#[test]
fn parent_two_child_tearout_preserves_identity_scope_and_last_owner_release() {
    let mut app = Application::new();
    let (source_window, source_scope) = bind_window(&mut app, 1);
    let (target_window, target_scope) = bind_window(&mut app, 2);
    app.provide_resource(source_scope, COUNTER, 10).unwrap();
    app.provide_resource(target_scope, COUNTER, 20).unwrap();

    let stationary_reads = Rc::new(RefCell::new(Vec::new()));
    let tearout_reads = Rc::new(RefCell::new(Vec::new()));
    let stationary = app
        .new_entity(ChildView {
            value: 0,
            resource_reads: stationary_reads.clone(),
        })
        .unwrap();
    let stationary_weak = stationary.downgrade();
    let tearout = app
        .new_entity(ChildView {
            value: 0,
            resource_reads: tearout_reads.clone(),
        })
        .unwrap();
    let tearout_weak = tearout.downgrade();
    let tearout_survivor = tearout.clone();
    let parent = app
        .new_entity(ParentView {
            stationary,
            tearout,
            show_tearout: true,
        })
        .unwrap();
    let parent_weak = parent.downgrade();
    let tearout_id = tearout_survivor.id();
    let mut windows = attach_window_ui(&mut app).unwrap();

    let source_publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            source_window,
            bounds(),
            "source-parent",
            parent.clone(),
        )
        .unwrap();
    assert_eq!(
        windows
            .current_snapshot(&app, source_window)
            .unwrap()
            .unwrap()
            .children()
            .len(),
        2
    );
    assert_eq!(&*stationary_reads.borrow(), &[10]);
    assert_eq!(&*tearout_reads.borrow(), &[10]);

    stationary_weak
        .upgrade()
        .unwrap()
        .update(&mut app, |child, _| child.value += 1)
        .unwrap();
    assert_eq!(
        stationary_weak
            .upgrade()
            .unwrap()
            .read(&app, |child| child.value)
            .unwrap(),
        1
    );
    let stationary_source =
        assert_single_invalidation(&mut app, source_scope, source_publication).placement_id();

    let target_publication = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            target_window,
            bounds(),
            "tearout-child",
            tearout_survivor.clone(),
        )
        .unwrap();
    assert_eq!(tearout_survivor.id(), tearout_id);
    assert_eq!(
        windows
            .current_snapshot(&app, target_window)
            .unwrap()
            .unwrap()
            .children()
            .len(),
        1
    );
    assert_eq!(&*tearout_reads.borrow(), &[10, 20]);

    tearout_survivor
        .update(&mut app, |child, _| child.value += 1)
        .unwrap();
    let simultaneous = take_invalidations(&mut app);
    assert_eq!(simultaneous.len(), 2);
    let source_tearout = simultaneous
        .iter()
        .find(|entry| entry.window_scope() == source_scope)
        .expect("the source occurrence must remain current before source republish");
    let target_tearout = simultaneous
        .iter()
        .find(|entry| entry.window_scope() == target_scope)
        .expect("the target occurrence must become current after target publish");
    assert_eq!(source_tearout.publication_id(), source_publication);
    assert_eq!(target_tearout.publication_id(), target_publication);
    let source_tearout = source_tearout.placement_id();
    let target_tearout = target_tearout.placement_id();
    assert_ne!(source_tearout, stationary_source);
    assert_ne!(source_tearout, target_tearout);

    parent
        .update(&mut app, |parent, _| parent.show_tearout = false)
        .unwrap();
    assert_single_invalidation(&mut app, source_scope, source_publication);
    let source_without_tearout = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            source_window,
            bounds(),
            "source-parent",
            parent.clone(),
        )
        .unwrap();
    assert_eq!(
        windows
            .current_snapshot(&app, source_window)
            .unwrap()
            .unwrap()
            .children()
            .len(),
        1
    );
    assert!(matches!(
        app.view_placement_rank(source_tearout),
        Err(WindowPublicationError::StalePlacement { .. })
    ));
    assert_eq!(&*tearout_reads.borrow(), &[10, 20]);

    tearout_survivor
        .update(&mut app, |child, _| child.value += 1)
        .unwrap();
    assert_eq!(tearout_survivor.read(&app, |child| child.value).unwrap(), 2);
    assert_single_invalidation(&mut app, target_scope, target_publication);

    app.update_resource(source_scope, COUNTER, |value, _| *value += 1)
        .unwrap();
    assert_single_invalidation(&mut app, source_scope, source_without_tearout);
    let source_after_resource = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            source_window,
            bounds(),
            "source-parent",
            parent.clone(),
        )
        .unwrap();
    assert_eq!(&*stationary_reads.borrow(), &[10, 10, 11]);

    app.update_resource(target_scope, COUNTER, |value, _| *value += 1)
        .unwrap();
    assert_single_invalidation(&mut app, target_scope, target_publication);
    let target_after_resource = windows
        .publish_window(
            &mut app,
            &mut support::FakeUiServices,
            target_window,
            bounds(),
            "tearout-child",
            tearout_survivor.clone(),
        )
        .unwrap();
    assert_eq!(&*tearout_reads.borrow(), &[10, 20, 21]);

    drop(parent);

    assert!(parent_weak.upgrade().is_none());
    assert!(stationary_weak.upgrade().is_none());
    assert!(tearout_weak.upgrade().is_some());
    let source_releases = take_invalidations(&mut app);
    assert_eq!(source_releases.len(), 2);
    assert!(source_releases.iter().all(|entry| {
        entry.window_scope() == source_scope && entry.publication_id() == source_after_resource
    }));
    assert_ne!(
        source_releases[0].placement_id(),
        source_releases[1].placement_id()
    );

    tearout_survivor
        .update(&mut app, |child, _| child.value += 1)
        .unwrap();
    assert_single_invalidation(&mut app, target_scope, target_after_resource);
    drop(tearout_survivor);

    assert!(tearout_weak.upgrade().is_none());
    assert_single_invalidation(&mut app, target_scope, target_after_resource);
    assert!(matches!(
        app.view_placement_rank(target_tearout),
        Err(WindowPublicationError::StalePlacement { .. })
    ));
    windows
        .shutdown(&mut app, &mut support::FakeUiServices)
        .unwrap();
}
