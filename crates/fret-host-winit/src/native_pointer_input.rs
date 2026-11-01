//! Per-target native mouse translation after exact live-target admission.

use std::time::{Duration, Instant};

use fret_core::{
    Event, Modifiers, MouseButton, MouseButtons, Point, PointerCancelEvent, PointerCancelReason,
    PointerEvent, PointerId, PointerType, Px,
};
use winit::dpi::PhysicalPosition;
use winit::event::{
    ButtonSource, ElementState, MouseButton as NativeMouseButton, MouseScrollDelta, PointerKind,
    PointerSource, WindowEvent,
};

const MOUSE_POINTER_ID: PointerId = PointerId(0);
const CLICK_SLOP_DIP: f64 = 6.0;
const MULTI_CLICK_MAX_DELAY: Duration = Duration::from_millis(500);
const WHEEL_LINE_DIP: f64 = 20.0;

#[derive(Debug, Default)]
#[cfg_attr(test, derive(Clone, PartialEq))]
pub(crate) struct NativePointerInputState {
    physical_position: Option<PhysicalPosition<f64>>,
    scale_factor: Option<f64>,
    presses: [Option<Press>; 3],
    completed_clicks: [Option<CompletedClick>; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    start_position: Point,
    click_count: u8,
    moved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CompletedClick {
    position: Point,
    time: Instant,
    count: u8,
}

impl NativePointerInputState {
    /// Translate an admitted native callback without retaining the emitter.
    ///
    /// Recognized pointer callbacks return `Ok(true)`, including unsupported sources and
    /// callbacks without output. Numeric rejection leaves state and the output queue untouched.
    /// Modifiers are the caller's normalized keyboard snapshot.
    pub(crate) fn translate(
        &mut self,
        event: &WindowEvent,
        scale_factor: f64,
        modifiers: Modifiers,
        now: Instant,
        mut emit: impl FnMut(Event),
    ) -> Result<bool, ()> {
        match event {
            WindowEvent::PointerEntered {
                position: physical,
                kind: PointerKind::Mouse,
                ..
            }
            | WindowEvent::PointerMoved {
                position: physical,
                source: PointerSource::Mouse,
                ..
            } => {
                let position = logical_position(*physical, scale_factor)?;
                self.admit_scale(scale_factor);
                self.observe_position(*physical, position);
                emit(Event::Pointer(PointerEvent::Move {
                    pointer_id: MOUSE_POINTER_ID,
                    position,
                    buttons: self.buttons(),
                    modifiers,
                    pointer_type: PointerType::Mouse,
                }));
            }
            WindowEvent::PointerButton {
                state,
                position: physical,
                button: ButtonSource::Mouse(native_button),
                ..
            } => {
                let (index, button) = match native_button {
                    NativeMouseButton::Left => (0, MouseButton::Left),
                    NativeMouseButton::Right => (1, MouseButton::Right),
                    NativeMouseButton::Middle => (2, MouseButton::Middle),
                    _ => return Ok(true),
                };
                let position = logical_position(*physical, scale_factor)?;
                self.admit_scale(scale_factor);
                // Button callbacks carry position even without an intervening Move. Suppressed
                // duplicate transitions must not erase travel or replace the original press.
                self.observe_position(*physical, position);
                let pointer = match state {
                    ElementState::Pressed => {
                        if self.presses[index].is_some() {
                            return Ok(true);
                        }
                        let click_count = self.completed_clicks[index]
                            .filter(|click| {
                                now.checked_duration_since(click.time)
                                    .is_some_and(|elapsed| elapsed <= MULTI_CLICK_MAX_DELAY)
                                    && within_click_slop(position, click.position)
                            })
                            .map_or(1, |click| click.count.saturating_add(1));
                        self.presses[index] = Some(Press {
                            start_position: position,
                            click_count,
                            moved: false,
                        });
                        PointerEvent::Down {
                            pointer_id: MOUSE_POINTER_ID,
                            position,
                            button,
                            modifiers,
                            click_count,
                            pointer_type: PointerType::Mouse,
                        }
                    }
                    ElementState::Released => {
                        let Some(press) = self.presses[index].take() else {
                            return Ok(true);
                        };
                        let is_click = !press.moved;
                        self.completed_clicks[index] = is_click.then_some(CompletedClick {
                            position,
                            time: now,
                            count: press.click_count,
                        });
                        PointerEvent::Up {
                            pointer_id: MOUSE_POINTER_ID,
                            position,
                            button,
                            modifiers,
                            is_click,
                            click_count: press.click_count,
                            pointer_type: PointerType::Mouse,
                        }
                    }
                };
                emit(Event::Pointer(pointer));
            }
            WindowEvent::PointerLeft {
                position,
                kind: PointerKind::Mouse,
                ..
            } => {
                validate_scale(scale_factor)?;
                let position = position
                    .or(self.physical_position)
                    .map(|physical| logical_position(physical, scale_factor))
                    .transpose()?;
                emit(Event::PointerCancel(PointerCancelEvent {
                    pointer_id: MOUSE_POINTER_ID,
                    position,
                    buttons: self.buttons(),
                    modifiers,
                    pointer_type: PointerType::Mouse,
                    reason: PointerCancelReason::LeftWindow,
                }));
                self.blur();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                validate_scale(scale_factor)?;
                let position = self
                    .physical_position
                    .map(|physical| logical_position(physical, scale_factor))
                    .transpose()?;
                let delta = match *delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        finite_point(f64::from(x) * WHEEL_LINE_DIP, f64::from(y) * WHEEL_LINE_DIP)?
                    }
                    MouseScrollDelta::PixelDelta(physical) => {
                        logical_position(physical, scale_factor)?
                    }
                };
                // Even dropped wheel callbacks must validate both position and delta before a
                // changed geometry basis can invalidate held presses or completed clicks.
                self.admit_scale(scale_factor);
                if let Some(position) = position
                    && (delta.x.0 != 0.0 || delta.y.0 != 0.0)
                {
                    emit(Event::Pointer(PointerEvent::Wheel {
                        pointer_id: MOUSE_POINTER_ID,
                        position,
                        delta,
                        modifiers,
                        pointer_type: PointerType::Mouse,
                    }));
                }
            }
            WindowEvent::PointerEntered { .. }
            | WindowEvent::PointerMoved { .. }
            | WindowEvent::PointerButton { .. }
            | WindowEvent::PointerLeft { .. } => {}
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Cancel UI mouse custody before the caller queues the single window-focus event.
    pub(crate) fn cancel_on_blur(&mut self, modifiers: Modifiers, mut emit: impl FnMut(Event)) {
        let position = self
            .physical_position
            .zip(self.scale_factor)
            .and_then(|(physical, scale)| logical_position(physical, scale).ok());
        emit(Event::PointerCancel(PointerCancelEvent {
            pointer_id: MOUSE_POINTER_ID,
            position,
            buttons: self.buttons(),
            modifiers,
            pointer_type: PointerType::Mouse,
            reason: PointerCancelReason::WindowBlurred,
        }));
        self.blur();
    }

    /// Forget host translation state after its cancellation has been delivered or queued.
    pub(crate) fn blur(&mut self) {
        *self = Self::default();
    }

    fn buttons(&self) -> MouseButtons {
        MouseButtons {
            left: self.presses[0].is_some(),
            right: self.presses[1].is_some(),
            middle: self.presses[2].is_some(),
        }
    }

    /// Observe a scale only after its pointer payload or native metrics have been accepted.
    pub(crate) fn admit_scale(&mut self, scale_factor: f64) {
        if self
            .scale_factor
            .is_some_and(|previous| previous != scale_factor)
        {
            for press in self.presses.iter_mut().flatten() {
                press.moved = true;
            }
            self.completed_clicks.fill(None);
        }
        self.scale_factor = Some(scale_factor);
    }

    fn observe_position(&mut self, physical: PhysicalPosition<f64>, position: Point) {
        self.physical_position = Some(physical);
        for press in self.presses.iter_mut().flatten() {
            press.moved |= !within_click_slop(position, press.start_position);
        }
    }
}

fn validate_scale(scale_factor: f64) -> Result<(), ()> {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        Ok(())
    } else {
        Err(())
    }
}

fn logical_position(physical: PhysicalPosition<f64>, scale_factor: f64) -> Result<Point, ()> {
    validate_scale(scale_factor)?;
    // Divide in f64 first: a physical coordinate or scale may exceed f32 while its DIP fits.
    finite_point(physical.x / scale_factor, physical.y / scale_factor)
}

fn finite_point(x: f64, y: f64) -> Result<Point, ()> {
    if !x.is_finite() || !y.is_finite() {
        return Err(());
    }
    let (x, y) = (x as f32, y as f32);
    if !x.is_finite() || !y.is_finite() {
        return Err(());
    }
    Ok(Point::new(Px(x), Px(y)))
}

fn within_click_slop(a: Point, b: Point) -> bool {
    let dx = f64::from(a.x.0) - f64::from(b.x.0);
    let dy = f64::from(a.y.0) - f64::from(b.y.0);
    dx.hypot(dy) <= CLICK_SLOP_DIP
}

#[cfg(test)]
mod tests;
