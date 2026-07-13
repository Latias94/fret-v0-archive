use fret_runtime::application::Application;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::code_epoch::CodeEpoch;
use fret_runtime::effect::Effect;
use fret_runtime::entity::WeakEntity;
use fret_runtime::handler::{HandlerCategory, HandlerCx, HandlerRoute, HandlerTarget};
use fret_runtime::owner::{OwnerError, OwnerKind, OwnerState};
use fret_runtime::{CommandId, Entity, UpdateCx};
use static_assertions::assert_not_impl_any;
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

assert_not_impl_any!(Application: Send, Sync);
assert_not_impl_any!(Entity<u32>: Send, Sync);
assert_not_impl_any!(WeakEntity<u32>: Send, Sync);
assert_not_impl_any!(UpdateCx<'static, u32>: Send, Sync);
assert_not_impl_any!(HandlerCx<'static>: Send, Sync);

#[test]
fn application_owns_originated_commands_and_effects() {
    let mut app = Application::new();
    let origin = app.origin();
    let command = CommandId::from("app.test");

    app.enqueue_command(origin, None, command.clone()).unwrap();
    app.emit_effect(origin, Effect::QuitApp).unwrap();

    assert_eq!(app.census().count(origin, CodeCarrierKind::OriginQueue), 2);

    let commands = app.take_commands();
    assert!(commands.rejected().is_empty());
    assert_eq!(commands.accepted().len(), 1);
    assert_eq!(app.census().count(origin, CodeCarrierKind::OriginQueue), 2);
    let (commands, rejected) = commands.into_parts();
    assert!(rejected.is_empty());
    commands
        .into_iter()
        .next()
        .unwrap()
        .dispatch(
            &mut app,
            |_, dispatched_origin, window, dispatched_command| {
                assert_eq!(dispatched_origin, origin);
                assert_eq!(window, None);
                assert_eq!(dispatched_command, command);
            },
        )
        .unwrap();
    assert_eq!(app.census().count(origin, CodeCarrierKind::OriginQueue), 1);

    let effects = app.take_effects();
    assert!(effects.rejected().is_empty());
    let (effects, rejected) = effects.into_parts();
    assert!(rejected.is_empty());
    effects
        .into_iter()
        .next()
        .unwrap()
        .dispatch(&mut app, |_, dispatched_origin, effect| {
            assert_eq!(dispatched_origin, origin);
            assert!(matches!(effect, Effect::QuitApp));
        })
        .unwrap();
    assert_eq!(app.census().count(origin, CodeCarrierKind::OriginQueue), 0);
}

#[test]
fn command_and_effect_drain_rejects_a_closed_origin() {
    let mut app = Application::new();
    let owner = app
        .create_owner(OwnerKind::Extension, Some(app.owner()))
        .unwrap();
    let origin = app.owner_origin(owner).unwrap();

    app.enqueue_command(origin, None, CommandId::from("extension.test"))
        .unwrap();
    app.emit_effect(origin, Effect::QuitApp).unwrap();
    app.begin_owner_close(owner).unwrap();

    assert!(matches!(
        app.finish_owner_close(owner),
        Err(OwnerError::ActiveCarriers { .. })
    ));

    let commands = app.take_commands();
    assert!(commands.accepted().is_empty());
    assert_eq!(commands.rejected().len(), 1);
    assert_eq!(commands.rejected()[0].origin(), origin);
    assert!(matches!(
        commands.rejected()[0].reason(),
        OwnerError::Closing { owner: rejected } if *rejected == owner
    ));

    let effects = app.take_effects();
    assert!(effects.accepted().is_empty());
    assert_eq!(effects.rejected().len(), 1);
    assert_eq!(effects.rejected()[0].origin(), origin);
    drop(commands);
    drop(effects);
    app.finish_owner_close(owner).unwrap();
}

#[test]
fn final_queue_dispatch_revalidates_origin_and_cannot_bypass_typed_rejection() {
    let mut app = Application::new();
    let owner = app
        .create_owner(OwnerKind::Extension, Some(app.owner()))
        .unwrap();
    let origin = app.owner_origin(owner).unwrap();
    app.enqueue_command(origin, None, CommandId::from("extension.test"))
        .unwrap();
    app.emit_effect(origin, Effect::QuitApp).unwrap();
    let (commands, command_rejections) = app.take_commands().into_parts();
    let (effects, effect_rejections) = app.take_effects().into_parts();
    assert!(command_rejections.is_empty());
    assert!(effect_rejections.is_empty());

    app.begin_owner_close(owner).unwrap();
    let command_called = Rc::new(Cell::new(false));
    let command_called_from_dispatch = command_called.clone();
    let command_rejection = commands
        .into_iter()
        .next()
        .unwrap()
        .dispatch(&mut app, move |_, _, _, _| {
            command_called_from_dispatch.set(true);
        })
        .unwrap_err();
    assert!(!command_called.get());
    assert!(matches!(
        command_rejection.reason(),
        OwnerError::Closing { owner: rejected } if *rejected == owner
    ));

    let command_rejection = command_rejection
        .into_item()
        .dispatch(&mut app, |_, _, _, _| panic!("rejected command dispatched"))
        .unwrap_err();
    let effect_rejection = effects
        .into_iter()
        .next()
        .unwrap()
        .dispatch(&mut app, |_, _, _| panic!("rejected effect dispatched"))
        .unwrap_err();
    drop(command_rejection);
    drop(effect_rejection);
    app.finish_owner_close(owner).unwrap();
}

#[test]
fn entity_subtree_reaps_only_after_descendant_carriers_release() {
    let mut app = Application::new();
    let entity = app.new_entity(1_u32);
    let entity_owner = app.entity_origin(entity.id()).unwrap().owner();
    let child = app
        .create_owner(OwnerKind::Extension, Some(entity_owner))
        .unwrap();
    let child_origin = app.owner_origin(child).unwrap();
    let active = app.begin_frame(child_origin, "entity-child-frame").unwrap();

    drop(entity);

    assert_eq!(app.owner_state(entity_owner).unwrap(), OwnerState::Closing);
    assert_eq!(app.owner_state(child).unwrap(), OwnerState::Closing);
    drop(active);
    assert!(matches!(
        app.owner_state(entity_owner),
        Err(OwnerError::Stale { .. })
    ));
    assert!(matches!(
        app.owner_state(child),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn closing_a_parent_atomically_fences_and_finishes_its_subtree() {
    struct DropLabel {
        label: &'static str,
        order: Rc<RefCell<Vec<&'static str>>>,
    }

    impl Drop for DropLabel {
        fn drop(&mut self) {
            self.order.borrow_mut().push(self.label);
        }
    }

    let mut app = Application::new();
    let parent = app
        .create_owner(OwnerKind::Extension, Some(app.owner()))
        .unwrap();
    let child = app
        .create_owner(OwnerKind::Extension, Some(parent))
        .unwrap();
    let grandchild = app.create_owner(OwnerKind::Extension, Some(child)).unwrap();
    let child_origin = app.owner_origin(child).unwrap();
    let grandchild_origin = app.owner_origin(grandchild).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let order = Rc::new(RefCell::new(Vec::new()));
    let child_capture = DropLabel {
        label: "child",
        order: order.clone(),
    };
    let child_handler = app
        .register_handler(child_origin, route, move |_| {
            let _ = &child_capture;
        })
        .unwrap();
    let grandchild_capture = DropLabel {
        label: "grandchild",
        order: order.clone(),
    };
    let grandchild_handler = app
        .register_handler(grandchild_origin, route, move |_| {
            let _ = &grandchild_capture;
        })
        .unwrap();

    app.begin_owner_close(parent).unwrap();

    assert!(order.borrow().is_empty());
    assert_eq!(app.owner_state(parent).unwrap(), OwnerState::Closing);
    assert_eq!(app.owner_state(child).unwrap(), OwnerState::Closing);
    assert_eq!(app.owner_state(grandchild).unwrap(), OwnerState::Closing);
    assert!(matches!(
        app.begin_frame(child_origin, "late-child-frame"),
        Err(OwnerError::Closing { .. })
    ));
    assert!(matches!(
        app.create_owner(OwnerKind::Extension, Some(grandchild)),
        Err(OwnerError::Closing { .. })
    ));
    assert!(app.invoke_handler(child_handler, route).is_err());
    assert!(app.invoke_handler(grandchild_handler, route).is_err());

    app.finish_owner_close(parent).unwrap();
    assert_eq!(&*order.borrow(), &["grandchild", "child"]);
    for owner in [parent, child, grandchild] {
        assert!(matches!(
            app.owner_state(owner),
            Err(OwnerError::Stale { .. })
        ));
    }
}

#[test]
fn owner_close_and_generation_reuse_leave_old_identity_stale() {
    let mut app = Application::new();
    let first = app
        .create_owner(OwnerKind::Extension, Some(app.owner()))
        .unwrap();
    app.begin_owner_close(first).unwrap();
    app.finish_owner_close(first).unwrap();

    let replacement = app
        .create_owner(OwnerKind::Extension, Some(app.owner()))
        .unwrap();
    assert_ne!(first, replacement);
    assert!(matches!(
        app.owner_origin(first),
        Err(OwnerError::Stale { .. })
    ));
    assert!(app.owner_origin(replacement).is_ok());
}

#[test]
fn application_owns_the_root_owner_and_initial_epoch() {
    let app = Application::new();

    assert_eq!(app.code_epoch(), CodeEpoch::initial());
    assert_eq!(app.owner_state(app.owner()).unwrap(), OwnerState::Open);
    assert_eq!(app.owner_origin(app.owner()).unwrap(), app.origin());
}

#[test]
fn dropping_application_invalidates_all_entity_handles() {
    let weak;
    let strong;
    {
        let mut app = Application::new();
        strong = app.new_entity(1_u32);
        weak = strong.downgrade();
    }

    assert!(weak.upgrade().is_none());
    drop(strong);
}

#[test]
fn foreign_owner_origin_is_never_accepted_by_another_application() {
    let mut first = Application::new();
    let second = Application::new();

    assert_ne!(first.owner(), second.owner());
    assert!(matches!(
        first.emit_effect(second.origin(), Effect::QuitApp),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn application_drop_releases_handlers_before_entity_state() {
    struct DropOrder {
        label: &'static str,
        order: Rc<RefCell<Vec<&'static str>>>,
    }

    impl Drop for DropOrder {
        fn drop(&mut self) {
            self.order.borrow_mut().push(self.label);
        }
    }

    let order = Rc::new(RefCell::new(Vec::new()));
    let entity_handle;
    {
        let mut app = Application::new();
        entity_handle = app.new_entity(DropOrder {
            label: "entity",
            order: order.clone(),
        });
        let captured = DropOrder {
            label: "handler",
            order: order.clone(),
        };
        let route = fret_runtime::handler::HandlerRoute::new(
            fret_runtime::handler::HandlerCategory::Event,
            fret_runtime::handler::HandlerTarget::Application,
        );
        app.register_handler(app.origin(), route, move |_| {
            let _ = &captured;
        })
        .unwrap();
    }

    assert_eq!(&*order.borrow(), &["handler", "entity"]);
    drop(entity_handle);
}

#[test]
fn application_drop_continues_after_a_user_destructor_panics() {
    struct DropProbe {
        label: &'static str,
        order: Rc<RefCell<Vec<&'static str>>>,
        panic: bool,
    }

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.order.borrow_mut().push(self.label);
            if self.panic {
                panic!("intentional shutdown drop panic");
            }
        }
    }

    let order = Rc::new(RefCell::new(Vec::new()));
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let mut app = Application::new();
        let _entity = app.new_entity(DropProbe {
            label: "entity",
            order: order.clone(),
            panic: false,
        });
        let first = DropProbe {
            label: "first-handler",
            order: order.clone(),
            panic: true,
        };
        app.register_handler(app.origin(), route, move |_| {
            let _ = &first;
        })
        .unwrap();
        let second = DropProbe {
            label: "second-handler",
            order: order.clone(),
            panic: false,
        };
        app.register_handler(app.origin(), route, move |_| {
            let _ = &second;
        })
        .unwrap();
        drop(app);
    }));

    assert!(panic.is_err());
    assert_eq!(
        &*order.borrow(),
        &["first-handler", "second-handler", "entity"]
    );
}

#[test]
fn owner_close_continues_dropping_handlers_after_the_first_panic() {
    struct DropProbe {
        drops: Rc<Cell<u32>>,
        panic: bool,
    }

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            if self.panic {
                panic!("intentional owner close drop panic");
            }
        }
    }

    let mut app = Application::new();
    let owner = app
        .create_owner(OwnerKind::Extension, Some(app.owner()))
        .unwrap();
    let origin = app.owner_origin(owner).unwrap();
    let route = HandlerRoute::new(HandlerCategory::Event, HandlerTarget::Application);
    let drops = Rc::new(Cell::new(0));
    for panic in [true, false] {
        let probe = DropProbe {
            drops: drops.clone(),
            panic,
        };
        app.register_handler(origin, route, move |_| {
            let _ = &probe;
        })
        .unwrap();
    }

    app.begin_owner_close(owner).unwrap();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.finish_owner_close(owner);
    }));
    assert!(panic.is_err());
    assert_eq!(drops.get(), 2);
    assert_eq!(app.owner_state(owner).unwrap(), OwnerState::Poisoned);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
}
