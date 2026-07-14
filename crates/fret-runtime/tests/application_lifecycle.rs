use fret_runtime::application::Application;
use fret_runtime::census::CodeCarrierKind;
use fret_runtime::code_epoch::CodeEpoch;
use fret_runtime::effect::Effect;
use fret_runtime::entity::WeakEntity;
use fret_runtime::handler::{HandlerCategory, HandlerCx, HandlerRoute, HandlerTarget};
use fret_runtime::owner::{OwnerError, OwnerState};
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
            |app, dispatched_origin, window, dispatched_command| {
                assert_eq!(dispatched_origin, origin);
                assert_eq!(window, None);
                assert_eq!(dispatched_command, command);
                assert_eq!(
                    app.census().count(origin, CodeCarrierKind::ActiveExecution),
                    1
                );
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
        .dispatch(&mut app, |app, dispatched_origin, effect| {
            assert_eq!(dispatched_origin, origin);
            assert!(matches!(effect, Effect::QuitApp));
            assert_eq!(
                app.census().count(origin, CodeCarrierKind::ActiveExecution),
                1
            );
        })
        .unwrap();
    assert_eq!(app.census().count(origin, CodeCarrierKind::OriginQueue), 0);
}

#[test]
fn command_and_effect_drain_rejects_a_closed_origin() {
    let mut app = Application::new();
    let owner_entity = app.new_entity(()).unwrap();
    let owner = app.entity_origin(owner_entity.id()).unwrap().owner();
    let origin = app.entity_origin(owner_entity.id()).unwrap();

    app.enqueue_command(origin, None, CommandId::from("extension.test"))
        .unwrap();
    app.emit_effect(origin, Effect::QuitApp).unwrap();
    drop(owner_entity);

    assert_eq!(app.owner_state(owner).unwrap(), OwnerState::Closing);

    let commands = app.take_commands();
    assert!(commands.accepted().is_empty());
    assert_eq!(commands.rejected().len(), 1);
    assert_eq!(commands.rejected()[0].origin(), origin);
    assert!(matches!(
        commands.rejected()[0].reason(),
        fret_runtime::UserDispatchError::Owner(OwnerError::Closing { owner: rejected })
            if *rejected == owner
    ));

    let effects = app.take_effects();
    assert!(effects.accepted().is_empty());
    assert_eq!(effects.rejected().len(), 1);
    assert_eq!(effects.rejected()[0].origin(), origin);
    drop(commands);
    drop(effects);
    assert!(matches!(
        app.owner_state(owner),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn final_queue_dispatch_revalidates_origin_and_cannot_bypass_typed_rejection() {
    let mut app = Application::new();
    let owner_entity = app.new_entity(()).unwrap();
    let owner = app.entity_origin(owner_entity.id()).unwrap().owner();
    let origin = app.entity_origin(owner_entity.id()).unwrap();
    app.enqueue_command(origin, None, CommandId::from("extension.test"))
        .unwrap();
    app.emit_effect(origin, Effect::QuitApp).unwrap();
    let (commands, command_rejections) = app.take_commands().into_parts();
    let (effects, effect_rejections) = app.take_effects().into_parts();
    assert!(command_rejections.is_empty());
    assert!(effect_rejections.is_empty());

    drop(owner_entity);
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
        fret_runtime::UserDispatchError::Owner(OwnerError::Closing { owner: rejected })
            if *rejected == owner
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
    assert!(matches!(
        app.owner_state(owner),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn entity_owner_reaps_only_after_active_carriers_release() {
    let mut app = Application::new();
    let entity = app.new_entity(1_u32).unwrap();
    let entity_owner = app.entity_origin(entity.id()).unwrap();
    let active = app.begin_frame(entity_owner, "entity-frame").unwrap();

    drop(entity);

    assert_eq!(
        app.owner_state(entity_owner.owner()).unwrap(),
        OwnerState::Closing
    );
    drop(active);
    assert!(matches!(
        app.owner_state(entity_owner.owner()),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn owner_close_and_generation_reuse_leave_old_identity_stale() {
    let mut app = Application::new();
    let first_entity = app.new_entity(()).unwrap();
    let first = app.entity_origin(first_entity.id()).unwrap().owner();
    drop(first_entity);
    let replacement_entity = app.new_entity(()).unwrap();
    let replacement = app.entity_origin(replacement_entity.id()).unwrap().owner();
    assert_ne!(first, replacement);
    assert!(matches!(
        app.owner_state(first),
        Err(OwnerError::Stale { .. })
    ));
    assert_eq!(app.owner_state(replacement), Ok(OwnerState::Open));
}

#[test]
fn application_owns_the_root_owner_and_initial_epoch() {
    let app = Application::new();

    assert_eq!(app.code_epoch(), CodeEpoch::initial());
    assert_eq!(app.owner_state(app.owner()).unwrap(), OwnerState::Open);
    assert_eq!(app.origin().owner(), app.owner());
}

#[test]
fn dropping_application_invalidates_all_entity_handles() {
    let weak;
    let strong;
    {
        let mut app = Application::new();
        strong = app.new_entity(1_u32).unwrap();
        weak = strong.downgrade();
    }

    assert!(weak.upgrade(&Application::new()).unwrap().is_none());
    drop(strong);
}

#[test]
fn foreign_owner_origin_is_never_accepted_by_another_application() {
    let mut first = Application::new();
    let second = Application::new();

    assert_ne!(first.owner(), second.owner());
    assert!(matches!(
        first.emit_effect(second.origin(), Effect::QuitApp),
        Err(fret_runtime::UserDispatchError::Owner(
            OwnerError::Stale { .. }
        ))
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
        entity_handle = app
            .new_entity(DropOrder {
                label: "entity",
                order: order.clone(),
            })
            .unwrap();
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
        let _entity = app
            .new_entity(DropProbe {
                label: "entity",
                order: order.clone(),
                panic: false,
            })
            .unwrap();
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
    let owner_entity = app.new_entity(()).unwrap();
    let owner = app.entity_origin(owner_entity.id()).unwrap().owner();
    let origin = app.entity_origin(owner_entity.id()).unwrap();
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

    let panic = catch_unwind(AssertUnwindSafe(|| drop(owner_entity)));
    assert!(panic.is_err());
    assert_eq!(drops.get(), 2);
    assert_eq!(app.owner_state(owner).unwrap(), OwnerState::Poisoned);
    assert_eq!(app.census().count(origin, CodeCarrierKind::CodeRegistry), 1);
}

#[test]
fn owner_reaper_preserves_later_closes_when_an_earlier_entity_drop_panics() {
    struct DropProbe {
        drops: Rc<Cell<u32>>,
        panic: bool,
    }

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
            if self.panic {
                panic!("intentional owner reaper drop panic");
            }
        }
    }

    let mut app = Application::new();
    let first_drops = Rc::new(Cell::new(0));
    let second_drops = Rc::new(Cell::new(0));
    let first = app
        .new_entity(DropProbe {
            drops: first_drops.clone(),
            panic: true,
        })
        .unwrap();
    let second = app
        .new_entity(DropProbe {
            drops: second_drops.clone(),
            panic: false,
        })
        .unwrap();
    let first_origin = app.entity_origin(first.id()).unwrap();
    let second_origin = app.entity_origin(second.id()).unwrap();
    let first_frame = app
        .begin_frame(first_origin, "first close blocker")
        .unwrap();
    let second_frame = app
        .begin_frame(second_origin, "second close blocker")
        .unwrap();

    drop(first);
    drop(second);
    let panic = catch_unwind(AssertUnwindSafe(|| drop(first_frame)));

    assert!(panic.is_err());
    assert_eq!(first_drops.get(), 1);
    let premature_second_drop = second_drops.get();
    if premature_second_drop != 0 {
        std::mem::forget(second_frame);
        std::mem::forget(app);
        panic!("unprocessed owner close was dropped before panic resumed: {premature_second_drop}");
    }

    assert_eq!(
        app.owner_state(second_origin.owner()).unwrap(),
        OwnerState::Closing
    );
    drop(second_frame);
    app.poll_async_work();
    assert_eq!(second_drops.get(), 1);
    assert!(matches!(
        app.owner_state(second_origin.owner()),
        Err(OwnerError::Stale { .. })
    ));
}

#[test]
fn owner_reaper_runs_to_a_fixed_point_after_entity_drop_reentry() {
    struct DropChild(Option<Entity<DropProbe>>);

    struct DropProbe(Rc<Cell<u32>>);

    impl Drop for DropProbe {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    impl Drop for DropChild {
        fn drop(&mut self) {
            drop(self.0.take());
        }
    }

    let mut app = Application::new();
    let child_drops = Rc::new(Cell::new(0));
    let child = app.new_entity(DropProbe(child_drops.clone())).unwrap();
    let child_owner = app.entity_origin(child.id()).unwrap().owner();
    let parent = app.new_entity(DropChild(Some(child))).unwrap();

    drop(parent);
    let drops_before_another_runtime_turn = child_drops.get();
    app.poll_async_work();

    assert_eq!(
        drops_before_another_runtime_turn, 1,
        "a reentrant close request must be processed by the outer reaper turn"
    );
    assert!(matches!(
        app.owner_state(child_owner),
        Err(OwnerError::Stale { .. })
    ));
}
