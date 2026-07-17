use std::sync::Arc;

use fret_core::{MouseButton, Point, PointerType, Rect};
use fret_dnd::SensorEvent;
use fret_runtime::{DragKindId, FrameId, Model};
use fret_ui::action::{
    OnPointerCancel, OnPointerDown, OnPointerMove, OnPointerUp, PointerActionCx, PointerCancelCx,
    PointerDownCx, PointerMoveCx, PointerUpCx,
};

use super::controller::handle_sensor_event_in_scope_action;
use super::{
    ActivationConstraint, AutoScrollConfig, CollisionStrategy, DndScopeId, DndServiceModel,
    DndUpdate,
};

pub type DndPreventActivation =
    Arc<dyn for<'a> Fn(&PointerActionCx<'a>, PointerDownCx) -> bool + 'static>;
pub type DndOnUpdate = Arc<dyn for<'a> Fn(&mut PointerActionCx<'a>, &DndUpdate) + 'static>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DndPointerActivationConstraints {
    pub mouse: ActivationConstraint,
    pub touch: ActivationConstraint,
    pub pen: ActivationConstraint,
    pub unknown: ActivationConstraint,
}

impl DndPointerActivationConstraints {
    pub fn uniform(constraint: ActivationConstraint) -> Self {
        Self {
            mouse: constraint,
            touch: constraint,
            pen: constraint,
            unknown: constraint,
        }
    }

    pub fn resolve(&self, pointer_type: PointerType) -> ActivationConstraint {
        match pointer_type {
            PointerType::Mouse => self.mouse,
            PointerType::Touch => self.touch,
            PointerType::Pen => self.pen,
            PointerType::Unknown => self.unknown,
        }
    }

    pub fn mouse(mut self, constraint: ActivationConstraint) -> Self {
        self.mouse = constraint;
        self
    }

    pub fn touch(mut self, constraint: ActivationConstraint) -> Self {
        self.touch = constraint;
        self
    }

    pub fn pen(mut self, constraint: ActivationConstraint) -> Self {
        self.pen = constraint;
        self
    }

    pub fn unknown(mut self, constraint: ActivationConstraint) -> Self {
        self.unknown = constraint;
        self
    }
}

impl Default for DndPointerActivationConstraints {
    fn default() -> Self {
        Self::uniform(ActivationConstraint::Distance { px: 2.0 })
    }
}

#[derive(Clone)]
pub struct DndPointerForwardersConfig {
    pub kind: DragKindId,
    pub scope: DndScopeId,
    pub activation_constraint: ActivationConstraint,
    pub pointer_activation_constraints: Option<DndPointerActivationConstraints>,
    pub collision_strategy: CollisionStrategy,
    pub autoscroll: Option<(Rect, AutoScrollConfig)>,
    pub prevent_activation_on_text_input: bool,
    pub prevent_activation_on_pressable_descendant: bool,
    pub prevent_activation: Option<DndPreventActivation>,
    pub capture_pointer_on_down: bool,
    pub consume_events: bool,
    pub update_model: Option<Model<DndUpdate>>,
    pub on_update: Option<DndOnUpdate>,
}

impl DndPointerForwardersConfig {
    pub fn for_kind(kind: DragKindId) -> Self {
        Self {
            kind,
            scope: super::DND_SCOPE_DEFAULT,
            activation_constraint: ActivationConstraint::Distance { px: 2.0 },
            pointer_activation_constraints: None,
            collision_strategy: CollisionStrategy::ClosestCenter,
            autoscroll: None,
            prevent_activation_on_text_input: false,
            prevent_activation_on_pressable_descendant: false,
            prevent_activation: None,
            capture_pointer_on_down: true,
            consume_events: true,
            update_model: None,
            on_update: None,
        }
    }

    pub fn scope(mut self, scope: DndScopeId) -> Self {
        self.scope = scope;
        self
    }

    pub fn activation_constraint(mut self, constraint: ActivationConstraint) -> Self {
        self.activation_constraint = constraint;
        self.pointer_activation_constraints = None;
        self
    }

    pub fn pointer_activation_constraints(
        mut self,
        constraints: DndPointerActivationConstraints,
    ) -> Self {
        self.pointer_activation_constraints = Some(constraints);
        self
    }

    pub fn mouse_activation_constraint(mut self, constraint: ActivationConstraint) -> Self {
        self.pointer_activation_constraints_mut().mouse = constraint;
        self
    }

    pub fn touch_activation_constraint(mut self, constraint: ActivationConstraint) -> Self {
        self.pointer_activation_constraints_mut().touch = constraint;
        self
    }

    pub fn pen_activation_constraint(mut self, constraint: ActivationConstraint) -> Self {
        self.pointer_activation_constraints_mut().pen = constraint;
        self
    }

    pub fn unknown_activation_constraint(mut self, constraint: ActivationConstraint) -> Self {
        self.pointer_activation_constraints_mut().unknown = constraint;
        self
    }

    pub fn collision_strategy(mut self, strategy: CollisionStrategy) -> Self {
        self.collision_strategy = strategy;
        self
    }

    pub fn autoscroll(mut self, autoscroll: Option<(Rect, AutoScrollConfig)>) -> Self {
        self.autoscroll = autoscroll;
        self
    }

    pub fn prevent_activation_on_text_input(mut self, prevent: bool) -> Self {
        self.prevent_activation_on_text_input = prevent;
        self
    }

    pub fn prevent_activation_on_pressable_descendant(mut self, prevent: bool) -> Self {
        self.prevent_activation_on_pressable_descendant = prevent;
        self
    }

    pub fn prevent_activation(mut self, f: DndPreventActivation) -> Self {
        self.prevent_activation = Some(f);
        self
    }

    pub fn capture_pointer_on_down(mut self, capture: bool) -> Self {
        self.capture_pointer_on_down = capture;
        self
    }

    pub fn consume_events(mut self, consume: bool) -> Self {
        self.consume_events = consume;
        self
    }

    pub fn update_model(mut self, model: Model<DndUpdate>) -> Self {
        self.update_model = Some(model);
        self
    }

    pub fn on_update(mut self, f: DndOnUpdate) -> Self {
        self.on_update = Some(f);
        self
    }

    fn pointer_activation_constraints_mut(&mut self) -> &mut DndPointerActivationConstraints {
        self.pointer_activation_constraints.get_or_insert_with(|| {
            DndPointerActivationConstraints::uniform(self.activation_constraint)
        })
    }

    fn resolved_activation_constraint(&self, pointer_type: PointerType) -> ActivationConstraint {
        self.pointer_activation_constraints
            .as_ref()
            .map(|constraints| constraints.resolve(pointer_type))
            .unwrap_or(self.activation_constraint)
    }

    fn should_prevent_activation(
        &self,
        action_cx: &PointerActionCx<'_>,
        down: PointerDownCx,
    ) -> bool {
        if self.prevent_activation_on_text_input && down.hit_is_text_input {
            return true;
        }

        if self.prevent_activation_on_pressable_descendant
            && down.hit_pressable_target_in_descendant_subtree
        {
            return true;
        }

        self.prevent_activation
            .as_ref()
            .is_some_and(|prevent| prevent(action_cx, down))
    }

    fn publish_update(&self, action_cx: &mut PointerActionCx<'_>, update: &DndUpdate) {
        if let Some(model) = self.update_model.as_ref() {
            let update = update.clone();
            let _ = action_cx.update_model(model, |value| *value = update);
        }

        if let Some(on_update) = self.on_update.as_ref() {
            on_update(action_cx, update);
        }
    }
}

#[derive(Clone)]
pub struct DndPointerForwarders {
    svc: DndServiceModel,
    frame_id: FrameId,
    cfg: DndPointerForwardersConfig,
}

impl DndPointerForwarders {
    pub fn new(svc: DndServiceModel, frame_id: FrameId, cfg: DndPointerForwardersConfig) -> Self {
        Self { svc, frame_id, cfg }
    }

    pub fn on_pointer_down(&self) -> OnPointerDown {
        let svc = self.svc.clone();
        let frame_id = self.frame_id;
        let cfg = self.cfg.clone();
        Arc::new(
            move |action_cx: &mut PointerActionCx<'_>, down: PointerDownCx| {
                if down.button != MouseButton::Left {
                    return false;
                }

                if cfg.should_prevent_activation(action_cx, down) {
                    return false;
                }

                if cfg.capture_pointer_on_down {
                    action_cx.capture_pointer();
                }

                let update = handle_sensor_event_in_scope_action(
                    action_cx.as_action(),
                    &svc,
                    frame_id,
                    cfg.kind,
                    cfg.scope,
                    SensorEvent::Down {
                        pointer_id: down.pointer_id,
                        position: down.position,
                        tick: down.tick_id.0,
                    },
                    cfg.resolved_activation_constraint(down.pointer_type),
                    cfg.collision_strategy,
                    cfg.autoscroll,
                );

                cfg.publish_update(action_cx, &update);

                cfg.consume_events
            },
        )
    }

    pub fn on_pointer_move(&self) -> OnPointerMove {
        let svc = self.svc.clone();
        let frame_id = self.frame_id;
        let cfg = self.cfg.clone();
        Arc::new(
            move |action_cx: &mut PointerActionCx<'_>, mv: PointerMoveCx| {
                let update = handle_sensor_event_in_scope_action(
                    action_cx.as_action(),
                    &svc,
                    frame_id,
                    cfg.kind,
                    cfg.scope,
                    SensorEvent::Move {
                        pointer_id: mv.pointer_id,
                        position: mv.position,
                        tick: mv.tick_id.0,
                    },
                    cfg.resolved_activation_constraint(mv.pointer_type),
                    cfg.collision_strategy,
                    cfg.autoscroll,
                );

                cfg.publish_update(action_cx, &update);

                cfg.consume_events
            },
        )
    }

    pub fn on_pointer_up(&self) -> OnPointerUp {
        let svc = self.svc.clone();
        let frame_id = self.frame_id;
        let cfg = self.cfg.clone();
        Arc::new(
            move |action_cx: &mut PointerActionCx<'_>, up: PointerUpCx| {
                let update = handle_sensor_event_in_scope_action(
                    action_cx.as_action(),
                    &svc,
                    frame_id,
                    cfg.kind,
                    cfg.scope,
                    SensorEvent::Up {
                        pointer_id: up.pointer_id,
                        position: up.position,
                        tick: up.tick_id.0,
                    },
                    cfg.resolved_activation_constraint(up.pointer_type),
                    cfg.collision_strategy,
                    cfg.autoscroll,
                );

                if cfg.capture_pointer_on_down {
                    action_cx.release_pointer_capture();
                }

                cfg.publish_update(action_cx, &update);

                cfg.consume_events
            },
        )
    }

    pub fn on_pointer_cancel(&self) -> OnPointerCancel {
        let svc = self.svc.clone();
        let frame_id = self.frame_id;
        let cfg = self.cfg.clone();
        Arc::new(
            move |action_cx: &mut PointerActionCx<'_>, cancel: PointerCancelCx| {
                let position: Point = cancel.position.unwrap_or_else(|| action_cx.bounds().origin);
                let update = handle_sensor_event_in_scope_action(
                    action_cx.as_action(),
                    &svc,
                    frame_id,
                    cfg.kind,
                    cfg.scope,
                    SensorEvent::Cancel {
                        pointer_id: cancel.pointer_id,
                        position,
                        tick: cancel.tick_id.0,
                    },
                    cfg.resolved_activation_constraint(cancel.pointer_type),
                    cfg.collision_strategy,
                    cfg.autoscroll,
                );

                if cfg.capture_pointer_on_down {
                    action_cx.release_pointer_capture();
                }

                cfg.publish_update(action_cx, &update);

                cfg.consume_events
            },
        )
    }
}
