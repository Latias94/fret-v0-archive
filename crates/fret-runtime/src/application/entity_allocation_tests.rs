use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use super::Application;
use crate::entity::{Entity, EntityError};
use crate::handler::{HandlerCategory, HandlerRoute, HandlerTarget};
use crate::owner::{CodeOrigin, OwnerError, OwnerId, OwnerKind};

struct DropProbe(Rc<Cell<usize>>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

struct RejectedValue(Rc<()>);

fn create_extension_domain(app: &mut Application, parent: OwnerId) -> OwnerId {
    app.create_owner_internal(OwnerKind::Extension, Some(parent))
        .unwrap()
}

fn create_entity_in_domain<T: 'static>(
    app: &mut Application,
    domain: OwnerId,
    value: T,
) -> Entity<T> {
    app.create_entity_in_lifetime_domain(domain, value).unwrap()
}

fn owner_count(app: &Application) -> usize {
    app.inner
        .owners
        .borrow()
        .subtree_postorder(app.owner())
        .unwrap()
        .len()
}

fn carrier_count(app: &Application) -> usize {
    let owners = app
        .inner
        .owners
        .borrow()
        .subtree_postorder(app.owner())
        .unwrap();
    owners
        .into_iter()
        .map(|owner| app.census().owner_total(owner))
        .sum()
}

fn entity_count(app: &Application) -> usize {
    app.inner.entities.borrow().len()
}

fn lifetime_domain(app: &Application, origin: CodeOrigin) -> OwnerId {
    app.inner
        .owners
        .borrow()
        .lifetime_domain(origin.owner())
        .unwrap()
}

#[test]
fn update_allocation_creates_a_domain_sibling_that_outlives_its_creator() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let creator = app.new_entity(()).unwrap();
    let creator_origin = app.entity_origin(creator.id()).unwrap();

    let child = creator
        .update(&mut app, |_, cx| {
            cx.try_new_entity(DropProbe(Rc::clone(&drops)))
        })
        .unwrap()
        .unwrap();
    let child_origin = app.entity_origin(child.id()).unwrap();
    let child_clone = child.clone();

    assert_ne!(creator_origin.owner(), child_origin.owner());
    assert_eq!(lifetime_domain(&app, creator_origin), app.owner());
    assert_eq!(lifetime_domain(&app, child_origin), app.owner());

    drop(creator);
    assert!(child.read(&app, |_| ()).is_ok());
    assert_eq!(drops.get(), 0);

    drop(child);
    assert_eq!(drops.get(), 0);
    drop(child_clone);
    assert_eq!(drops.get(), 1);
}

#[test]
fn nested_updates_preserve_the_most_restrictive_execution_domain() {
    let mut app = Application::new();
    let root = app.owner();
    let outer_extension = create_extension_domain(&mut app, root);
    let inner_extension = create_extension_domain(&mut app, outer_extension);
    let outer_target = create_entity_in_domain(&mut app, outer_extension, ());
    let app_target = app.new_entity(()).unwrap();
    let inner_origin = app.owner_origin(inner_extension).unwrap();

    let child = app
        .update_entity_by_id_from_origin(
            outer_target.id(),
            inner_origin,
            app.app_scope(),
            "nested dynamic Entity allocation",
            |_: &mut (), cx| {
                cx.update(&app_target, |_, nested| nested.try_new_entity(41_u32))
                    .unwrap()
            },
        )
        .unwrap()
        .unwrap();

    let child_origin = app.entity_origin(child.id()).unwrap();
    assert_eq!(lifetime_domain(&app, child_origin), inner_extension);
}

#[test]
fn unrelated_extension_domains_reject_the_original_value_without_residue() {
    let mut app = Application::new();
    let root = app.owner();
    let first_extension = create_extension_domain(&mut app, root);
    let second_extension = create_extension_domain(&mut app, root);
    let target = create_entity_in_domain(&mut app, first_extension, ());
    let second_origin = app.owner_origin(second_extension).unwrap();
    let token = Rc::new(());
    let baseline_owners = owner_count(&app);
    let baseline_entities = entity_count(&app);
    let baseline_carriers = carrier_count(&app);

    let rejected = app
        .update_entity_by_id_from_origin(
            target.id(),
            second_origin,
            app.app_scope(),
            "unrelated dynamic Entity allocation",
            |_: &mut (), cx| cx.try_new_entity(RejectedValue(Rc::clone(&token))),
        )
        .unwrap()
        .unwrap_err();
    let (reason, value) = rejected.into_parts();

    assert_eq!(reason, EntityError::IncomparableLifetimeDomains);
    assert!(Rc::ptr_eq(&value.0, &token));
    assert_eq!(owner_count(&app), baseline_owners);
    assert_eq!(entity_count(&app), baseline_entities);
    assert_eq!(carrier_count(&app), baseline_carriers);
}

#[test]
fn handler_updates_attribute_new_entities_to_the_handler_domain() {
    let mut app = Application::new();
    let root = app.owner();
    let extension = create_extension_domain(&mut app, root);
    let extension_origin = app.owner_origin(extension).unwrap();
    let target = app.new_entity(()).unwrap();
    let handler_target = target.clone();
    let created = Rc::new(RefCell::new(None));
    let handler_created = Rc::clone(&created);
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let handler = app
        .register_handler_from(extension_origin, route, move |cx| {
            let child = cx
                .update(&handler_target, |_, update| update.try_new_entity(7_u32))
                .unwrap()
                .unwrap();
            handler_created.borrow_mut().replace(child);
        })
        .unwrap();

    app.invoke_handler(handler, route).unwrap();
    let child = created.borrow_mut().take().unwrap();

    let child_origin = app.entity_origin(child.id()).unwrap();
    assert_eq!(lifetime_domain(&app, child_origin), extension);
}

#[test]
fn extension_domain_close_stales_surviving_handles_and_destroys_the_value_once() {
    let drops = Rc::new(Cell::new(0));
    let mut app = Application::new();
    let root = app.owner();
    let extension = create_extension_domain(&mut app, root);
    let creator = create_entity_in_domain(&mut app, extension, ());
    let child = creator
        .update(&mut app, |_, cx| {
            cx.try_new_entity(DropProbe(Rc::clone(&drops)))
        })
        .unwrap()
        .unwrap();
    let child_id = child.id();
    let weak = child.downgrade();

    drop(creator);
    assert!(child.read(&app, |_| ()).is_ok());

    app.preflight_immediate_owner_close_internal(extension)
        .unwrap();
    app.begin_owner_close_internal(extension).unwrap();
    assert!(weak.upgrade().is_none());
    assert_eq!(
        child.read(&app, |_| ()).unwrap_err(),
        EntityError::Stale { entity: child_id }
    );
    let update_invoked = Cell::new(false);
    assert_eq!(
        child
            .update(&mut app, |_, _| update_invoked.set(true))
            .unwrap_err(),
        EntityError::Stale { entity: child_id }
    );
    assert!(!update_invoked.get());
    assert_eq!(
        child.revision(&app).unwrap_err(),
        EntityError::Stale { entity: child_id }
    );
    assert_eq!(
        app.entity_origin(child_id).unwrap_err(),
        EntityError::Stale { entity: child_id }
    );
    assert_eq!(drops.get(), 0);
    app.preflight_owner_close(extension).unwrap();
    let proof = app.poll_owner_quiescence_internal(extension).unwrap();
    app.finish_owner_close_internal(extension, proof).unwrap();

    assert_eq!(
        child.read(&app, |_| ()).unwrap_err(),
        EntityError::Stale { entity: child_id }
    );
    assert_eq!(
        app.owner_state(extension),
        Err(OwnerError::Stale { owner: extension })
    );
    assert_eq!(drops.get(), 1);
    drop(child);
    assert_eq!(drops.get(), 1);
}

#[test]
fn a_later_update_panic_does_not_roll_back_an_accepted_entity_allocation() {
    let mut app = Application::new();
    let creator = app.new_entity(()).unwrap();
    let created = Rc::new(RefCell::new(None));
    let captured = Rc::clone(&created);

    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = creator.update(&mut app, |_, cx| {
            captured
                .borrow_mut()
                .replace(cx.try_new_entity(13_u32).unwrap());
            panic!("intentional author panic after allocation");
        });
    }));

    assert!(panic.is_err());
    let child = created.borrow_mut().take().unwrap();
    assert_eq!(child.read(&app, |value| *value).unwrap(), 13);
}
