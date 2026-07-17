use fret_runtime::{ActionId, CommandId, Model, WeakModel};
use fret_ui::ElementContext;

use crate::command::ElementCommandGatingExt as _;
use crate::primitives::roving_focus_group;

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// Component-layer helpers for registering runtime action hooks (ADR 0074).
///
/// These helpers keep common interaction policies out of `crates/fret-ui` while remaining easy to
/// use in declarative authoring code.
///
/// Note: command-dispatch helpers are intentionally gated (`*_if_enabled`) so "disabled" UI stays
/// consistent across surfaces (menus, command palette, shortcuts, OS menus).
pub trait ActionHooksExt {
    fn pressable_dispatch_command_if_enabled(&mut self, command: CommandId);

    fn pressable_dispatch_command_if_enabled_opt(&mut self, command: Option<CommandId>);

    fn pressable_dispatch_command_with_payload_if_enabled<T>(
        &mut self,
        command: CommandId,
        payload: T,
    ) where
        T: Any + Send + Sync + Clone + 'static;

    fn pressable_dispatch_command_with_payload_if_enabled_opt<T>(
        &mut self,
        command: Option<CommandId>,
        payload: T,
    ) where
        T: Any + Send + Sync + Clone + 'static;

    fn pressable_dispatch_command_with_payload_factory_if_enabled(
        &mut self,
        command: CommandId,
        payload: Arc<dyn Fn() -> Box<dyn Any + Send + Sync> + 'static>,
    );

    fn pressable_dispatch_command_with_payload_factory_if_enabled_opt(
        &mut self,
        command: Option<CommandId>,
        payload: Arc<dyn Fn() -> Box<dyn Any + Send + Sync> + 'static>,
    );

    fn pressable_dispatch_action_if_enabled(&mut self, action: ActionId);

    fn pressable_dispatch_action_if_enabled_opt(&mut self, action: Option<ActionId>);

    fn pressable_dispatch_action_with_payload_if_enabled<T>(
        &mut self,
        action: ActionId,
        payload: T,
    ) where
        T: Any + Send + Sync + Clone + 'static;

    fn pressable_dispatch_action_with_payload_if_enabled_opt<T>(
        &mut self,
        action: Option<ActionId>,
        payload: T,
    ) where
        T: Any + Send + Sync + Clone + 'static;

    fn pressable_update_model<T, F>(&mut self, model: &Model<T>, update: F)
    where
        T: 'static,
        F: Fn(&mut T) + 'static;

    fn pressable_update_weak_model<T, F>(&mut self, model: &WeakModel<T>, update: F)
    where
        T: 'static,
        F: Fn(&mut T) + 'static;

    fn pressable_set_model<T>(&mut self, model: &Model<T>, value: T)
    where
        T: Clone + 'static;

    fn pressable_set_weak_model<T>(&mut self, model: &WeakModel<T>, value: T)
    where
        T: Clone + 'static;

    fn pressable_toggle_bool(&mut self, model: &Model<bool>);

    fn pressable_toggle_bool_weak(&mut self, model: &WeakModel<bool>);

    fn pressable_set_bool(&mut self, model: &Model<bool>, value: bool);

    fn pressable_set_bool_weak(&mut self, model: &WeakModel<bool>, value: bool);

    fn pressable_set_arc_str(&mut self, model: &Model<Arc<str>>, value: Arc<str>);

    fn pressable_set_arc_str_weak(&mut self, model: &WeakModel<Arc<str>>, value: Arc<str>);

    fn pressable_set_option_arc_str(&mut self, model: &Model<Option<Arc<str>>>, value: Arc<str>);

    fn pressable_set_option_arc_str_weak(
        &mut self,
        model: &WeakModel<Option<Arc<str>>>,
        value: Arc<str>,
    );

    fn pressable_toggle_vec_arc_str(&mut self, model: &Model<Vec<Arc<str>>>, value: Arc<str>);

    fn pressable_toggle_vec_arc_str_weak(
        &mut self,
        model: &WeakModel<Vec<Arc<str>>>,
        value: Arc<str>,
    );

    fn dismissible_close_bool(&mut self, open: &Model<bool>);

    fn dismissible_close_bool_weak(&mut self, open: &WeakModel<bool>);

    #[track_caller]
    fn roving_select_option_arc_str(
        &mut self,
        model: &Model<Option<Arc<str>>>,
        values: Arc<[Arc<str>]>,
    );

    #[track_caller]
    fn roving_select_option_arc_str_weak(
        &mut self,
        model: &WeakModel<Option<Arc<str>>>,
        values: Arc<[Arc<str>]>,
    );

    #[track_caller]
    fn roving_typeahead_first_char_arc_str(&mut self, labels: Arc<[Arc<str>]>);

    #[track_caller]
    fn roving_typeahead_prefix_arc_str(&mut self, labels: Arc<[Arc<str>]>, timeout_ticks: u64);

    /// Install an APG-aligned default keyboard navigation policy for `RovingFlex`.
    ///
    /// This keeps navigation policy out of `crates/fret-ui` while keeping declarative call sites
    /// small and consistent.
    fn roving_nav_apg(&mut self);
}

impl ActionHooksExt for ElementContext<'_> {
    fn pressable_dispatch_command_if_enabled(&mut self, command: CommandId) {
        if !self.command_is_enabled(&command) {
            return;
        }
        self.pressable_add_on_activate(Arc::new(move |host, reason| {
            host.dispatch_command(command.clone(), reason);
        }));
    }

    fn pressable_dispatch_command_if_enabled_opt(&mut self, command: Option<CommandId>) {
        let Some(command) = command else {
            return;
        };
        self.pressable_dispatch_command_if_enabled(command);
    }

    fn pressable_dispatch_command_with_payload_if_enabled<T>(
        &mut self,
        command: CommandId,
        payload: T,
    ) where
        T: Any + Send + Sync + Clone + 'static,
    {
        if !self.command_is_enabled(&command) {
            return;
        }
        self.pressable_add_on_activate(Arc::new(move |host, reason| {
            host.record_pending_action_payload(&command, Box::new(payload.clone()));
            host.dispatch_command(command.clone(), reason);
        }));
    }

    fn pressable_dispatch_command_with_payload_if_enabled_opt<T>(
        &mut self,
        command: Option<CommandId>,
        payload: T,
    ) where
        T: Any + Send + Sync + Clone + 'static,
    {
        let Some(command) = command else {
            return;
        };
        self.pressable_dispatch_command_with_payload_if_enabled(command, payload);
    }

    fn pressable_dispatch_command_with_payload_factory_if_enabled(
        &mut self,
        command: CommandId,
        payload: Arc<dyn Fn() -> Box<dyn Any + Send + Sync> + 'static>,
    ) {
        if !self.command_is_enabled(&command) {
            return;
        }
        self.pressable_add_on_activate(Arc::new(move |host, reason| {
            host.record_pending_action_payload(&command, payload());
            host.dispatch_command(command.clone(), reason);
        }));
    }

    fn pressable_dispatch_command_with_payload_factory_if_enabled_opt(
        &mut self,
        command: Option<CommandId>,
        payload: Arc<dyn Fn() -> Box<dyn Any + Send + Sync> + 'static>,
    ) {
        let Some(command) = command else {
            return;
        };
        self.pressable_dispatch_command_with_payload_factory_if_enabled(command, payload);
    }

    fn pressable_dispatch_action_if_enabled(&mut self, action: ActionId) {
        self.pressable_dispatch_command_if_enabled(action);
    }

    fn pressable_dispatch_action_if_enabled_opt(&mut self, action: Option<ActionId>) {
        self.pressable_dispatch_command_if_enabled_opt(action);
    }

    fn pressable_dispatch_action_with_payload_if_enabled<T>(&mut self, action: ActionId, payload: T)
    where
        T: Any + Send + Sync + Clone + 'static,
    {
        self.pressable_dispatch_command_with_payload_if_enabled(action, payload);
    }

    fn pressable_dispatch_action_with_payload_if_enabled_opt<T>(
        &mut self,
        action: Option<ActionId>,
        payload: T,
    ) where
        T: Any + Send + Sync + Clone + 'static,
    {
        self.pressable_dispatch_command_with_payload_if_enabled_opt(action, payload);
    }

    fn pressable_update_model<T, F>(&mut self, model: &Model<T>, update: F)
    where
        T: 'static,
        F: Fn(&mut T) + 'static,
    {
        let model = model.clone();
        self.pressable_add_on_activate(Arc::new(move |host, _reason| {
            let _ = host.update_model(&model, |v| update(v));
            host.request_redraw();
            host.request_animation_frame();
        }));
    }

    fn pressable_update_weak_model<T, F>(&mut self, model: &WeakModel<T>, update: F)
    where
        T: 'static,
        F: Fn(&mut T) + 'static,
    {
        let model = model.clone();
        self.pressable_add_on_activate(Arc::new(move |host, _reason| {
            let _ = host.update_weak_model(&model, |v| update(v));
            host.request_redraw();
            host.request_animation_frame();
        }));
    }

    fn pressable_set_model<T>(&mut self, model: &Model<T>, value: T)
    where
        T: Clone + 'static,
    {
        self.pressable_update_model(model, move |v| *v = value.clone());
    }

    fn pressable_set_weak_model<T>(&mut self, model: &WeakModel<T>, value: T)
    where
        T: Clone + 'static,
    {
        self.pressable_update_weak_model(model, move |v| *v = value.clone());
    }

    fn pressable_toggle_bool(&mut self, model: &Model<bool>) {
        self.pressable_update_model(model, |v| *v = !*v);
    }

    fn pressable_toggle_bool_weak(&mut self, model: &WeakModel<bool>) {
        self.pressable_update_weak_model(model, |v| *v = !*v);
    }

    fn pressable_set_bool(&mut self, model: &Model<bool>, value: bool) {
        self.pressable_set_model(model, value);
    }

    fn pressable_set_bool_weak(&mut self, model: &WeakModel<bool>, value: bool) {
        self.pressable_set_weak_model(model, value);
    }

    fn pressable_set_arc_str(&mut self, model: &Model<Arc<str>>, value: Arc<str>) {
        self.pressable_set_model(model, value);
    }

    fn pressable_set_arc_str_weak(&mut self, model: &WeakModel<Arc<str>>, value: Arc<str>) {
        self.pressable_set_weak_model(model, value);
    }

    fn pressable_set_option_arc_str(&mut self, model: &Model<Option<Arc<str>>>, value: Arc<str>) {
        self.pressable_set_model(model, Some(value));
    }

    fn pressable_set_option_arc_str_weak(
        &mut self,
        model: &WeakModel<Option<Arc<str>>>,
        value: Arc<str>,
    ) {
        self.pressable_set_weak_model(model, Some(value));
    }

    fn pressable_toggle_vec_arc_str(&mut self, model: &Model<Vec<Arc<str>>>, value: Arc<str>) {
        let model = model.clone();
        self.pressable_add_on_activate(Arc::new(move |host, _reason| {
            let value = value.clone();
            let _ = host.update_model(&model, |v| {
                if let Some(pos) = v.iter().position(|it| it.as_ref() == value.as_ref()) {
                    v.remove(pos);
                } else {
                    v.push(value.clone());
                }
            });
        }));
    }

    fn pressable_toggle_vec_arc_str_weak(
        &mut self,
        model: &WeakModel<Vec<Arc<str>>>,
        value: Arc<str>,
    ) {
        let model = model.clone();
        self.pressable_add_on_activate(Arc::new(move |host, _reason| {
            let value = value.clone();
            let _ = host.update_weak_model(&model, |v| {
                if let Some(pos) = v.iter().position(|it| it.as_ref() == value.as_ref()) {
                    v.remove(pos);
                } else {
                    v.push(value.clone());
                }
            });
        }));
    }

    fn dismissible_close_bool(&mut self, open: &Model<bool>) {
        let open = open.clone();
        self.layer_interaction_add_on_request(Arc::new(move |host, _req| {
            let _ = host.update_model(&open, |v| *v = false);
        }));
    }

    fn dismissible_close_bool_weak(&mut self, open: &WeakModel<bool>) {
        let open = open.clone();
        self.layer_interaction_add_on_request(Arc::new(move |host, _req| {
            let _ = host.update_weak_model(&open, |v| *v = false);
        }));
    }

    #[track_caller]
    fn roving_select_option_arc_str(
        &mut self,
        model: &Model<Option<Arc<str>>>,
        values: Arc<[Arc<str>]>,
    ) {
        let model = model.clone();
        struct RovingSelectOptionArcStrState {
            values: Rc<RefCell<Arc<[Arc<str>]>>>,
            handler: fret_ui::action::OnRovingActiveChange,
        }

        let handler = self.slot_state(
            || {
                let values_cell: Rc<RefCell<Arc<[Arc<str>]>>> =
                    Rc::new(RefCell::new(values.clone()));
                let values_read = values_cell.clone();
                let handler: fret_ui::action::OnRovingActiveChange =
                    Arc::new(move |action_cx: &mut fret_ui::action::ActionCx<'_>, idx| {
                        let values = values_read.borrow();
                        let Some(value) = values.get(idx).cloned() else {
                            return;
                        };
                        let next = Some(value);
                        let _ = action_cx.update_model(&model, |v| *v = next);
                    });

                RovingSelectOptionArcStrState {
                    values: values_cell,
                    handler,
                }
            },
            |state| {
                *state.values.borrow_mut() = values.clone();
                state.handler.clone()
            },
        );

        self.roving_add_on_active_change(handler);
    }

    #[track_caller]
    fn roving_select_option_arc_str_weak(
        &mut self,
        model: &WeakModel<Option<Arc<str>>>,
        values: Arc<[Arc<str>]>,
    ) {
        let model = model.clone();
        struct RovingSelectOptionArcStrState {
            values: Rc<RefCell<Arc<[Arc<str>]>>>,
            handler: fret_ui::action::OnRovingActiveChange,
        }

        let handler = self.slot_state(
            || {
                let values_cell: Rc<RefCell<Arc<[Arc<str>]>>> =
                    Rc::new(RefCell::new(values.clone()));
                let values_read = values_cell.clone();
                let handler: fret_ui::action::OnRovingActiveChange =
                    Arc::new(move |action_cx: &mut fret_ui::action::ActionCx<'_>, idx| {
                        let values = values_read.borrow();
                        let Some(value) = values.get(idx).cloned() else {
                            return;
                        };
                        let next = Some(value);
                        let _ = action_cx.update_weak_model(&model, |v| *v = next);
                    });

                RovingSelectOptionArcStrState {
                    values: values_cell,
                    handler,
                }
            },
            |state| {
                *state.values.borrow_mut() = values.clone();
                state.handler.clone()
            },
        );

        self.roving_add_on_active_change(handler);
    }

    #[track_caller]
    fn roving_typeahead_first_char_arc_str(&mut self, labels: Arc<[Arc<str>]>) {
        roving_focus_group::typeahead_first_char_arc_str(self, labels);
    }

    #[track_caller]
    fn roving_typeahead_prefix_arc_str(&mut self, labels: Arc<[Arc<str>]>, timeout_ticks: u64) {
        roving_focus_group::typeahead_prefix_arc_str(self, labels, timeout_ticks);
    }

    fn roving_nav_apg(&mut self) {
        roving_focus_group::nav_apg(self);
    }
}
