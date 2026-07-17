use fret_core::{AppWindowId, Event, Size, WindowMetricsService};

use crate::Application;

pub fn apply_window_metrics_event(app: &mut Application, window: AppWindowId, event: &Event) {
    match event {
        Event::WindowResized { width, height } => {
            let next = Size::new(*width, *height);
            if app
                .global::<WindowMetricsService>()
                .and_then(|svc| svc.inner_size(window))
                == Some(next)
            {
                return;
            }

            app.with_global_mut(WindowMetricsService::default, |svc, _app| {
                svc.set_inner_size(window, next);
            });
        }
        Event::WindowMoved(next) => {
            if app
                .global::<WindowMetricsService>()
                .and_then(|svc| svc.logical_position(window))
                == Some(*next)
            {
                return;
            }

            app.with_global_mut(WindowMetricsService::default, |svc, _app| {
                svc.set_logical_position(window, *next);
            });
        }
        Event::WindowFocusChanged(next) => {
            if app
                .global::<WindowMetricsService>()
                .and_then(|svc| svc.focused(window))
                == Some(*next)
            {
                return;
            }

            app.with_global_mut(WindowMetricsService::default, |svc, _app| {
                svc.set_focused(window, *next);
            });
        }
        Event::WindowScaleFactorChanged(next) => {
            if app
                .global::<WindowMetricsService>()
                .and_then(|svc| svc.scale_factor(window))
                == Some(*next)
            {
                return;
            }

            app.with_global_mut(WindowMetricsService::default, |svc, _app| {
                svc.set_scale_factor(window, *next);
            });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::any::TypeId;

    #[test]
    fn window_metrics_does_not_touch_globals_for_irrelevant_events() {
        let mut app = Application::new();
        let window = AppWindowId::default();

        apply_window_metrics_event(&mut app, window, &Event::WindowCloseRequested);

        assert!(app.global::<WindowMetricsService>().is_none());
    }

    #[test]
    fn window_metrics_skips_write_when_value_is_unchanged() {
        let mut app = Application::new();
        let window = AppWindowId::default();

        let resize_a = Event::WindowResized {
            width: fret_core::Px(10.0),
            height: fret_core::Px(20.0),
        };

        apply_window_metrics_event(&mut app, window, &resize_a);
        let first_revision = app
            .global_revision(TypeId::of::<WindowMetricsService>())
            .expect("window metrics revision");

        apply_window_metrics_event(&mut app, window, &resize_a);
        assert_eq!(
            app.global_revision(TypeId::of::<WindowMetricsService>()),
            Some(first_revision)
        );

        let resize_b = Event::WindowResized {
            width: fret_core::Px(11.0),
            height: fret_core::Px(20.0),
        };
        apply_window_metrics_event(&mut app, window, &resize_b);
        assert_eq!(
            app.global_revision(TypeId::of::<WindowMetricsService>()),
            Some(first_revision.saturating_add(1))
        );
    }
}
