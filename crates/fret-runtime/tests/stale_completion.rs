use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use fret_core::{AppWindowId, ClipboardToken};
use fret_runtime::execution::{DispatchPriority, Dispatcher, Runnable};
use fret_runtime::owner::CodeOrigin;
use fret_runtime::platform_completion::{PlatformCompletion, PlatformCompletionPayload};
use fret_runtime::task::TaskError;
use fret_runtime::{Application, ExecCapabilities};

struct NoopDispatcher;

unsafe impl Dispatcher for NoopDispatcher {
    fn dispatch_on_main_thread(&self, _task: Runnable) {}

    fn dispatch_background(&self, _task: Runnable, _priority: DispatchPriority) {}

    fn dispatch_after(&self, _delay: Duration, _task: Runnable) {}

    fn wake(&self, _window: Option<AppWindowId>) {}

    fn exec_capabilities(&self) -> ExecCapabilities {
        ExecCapabilities::default()
    }
}

struct DropProbe(Arc<AtomicUsize>);

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

struct PendingClipboardRead {
    origin: CodeOrigin,
    window: AppWindowId,
    token: ClipboardToken,
}

impl PendingClipboardRead {
    fn finish(self, text: &str) -> PlatformCompletion {
        PlatformCompletion::for_window(
            self.origin,
            self.window,
            PlatformCompletionPayload::ClipboardReadText {
                token: self.token,
                text: text.to_owned(),
            },
        )
    }
}

#[test]
fn completion_racing_owner_close_drops_payload_without_dispatch() {
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let dropped = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let (task, ticket) = app
        .register_task::<DropProbe>(origin, "racing completion")
        .unwrap();
    let runnable = ticket.into_runnable(
        {
            let dropped = dropped.clone();
            move |_cancel| {
                started_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                DropProbe(dropped)
            }
        },
        Arc::new(NoopDispatcher),
        None,
    );
    let worker = thread::spawn(runnable);
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();

    drop(entity);
    release_tx.send(()).unwrap();
    worker.join().unwrap();
    let _ = app.poll_async_work();

    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert!(matches!(
        app.dispatch_task::<DropProbe>(&task, |_app, _payload| {
            panic!("stale payload dispatched")
        }),
        Err(TaskError::Stale { .. } | TaskError::Cancelled { .. })
    ));
    assert_eq!(app.census().owner_total(origin.owner()), 0);
}

#[test]
fn completion_from_another_application_fails_before_payload_dispatch() {
    let mut first = Application::new();
    let entity = first.new_entity(()).unwrap();
    let origin = first.entity_origin(entity.id()).unwrap();
    let (task, ticket) = first
        .register_task::<u32>(origin, "foreign completion")
        .unwrap();
    ticket.into_runnable(|_| 9, Arc::new(NoopDispatcher), None)();

    let mut second = Application::new();
    assert!(matches!(
        second.dispatch_task::<u32>(&task, |_app, _payload| {
            panic!("foreign payload dispatched")
        }),
        Err(TaskError::WrongApplication)
    ));
    let mut output = None;
    first
        .dispatch_task::<u32>(&task, |_app, payload| output = Some(payload))
        .unwrap();
    assert_eq!(output, Some(9));
}

#[test]
fn uncancellable_platform_completion_rejects_stale_origin_before_reused_token_dispatch() {
    let mut app = Application::new();
    let window = AppWindowId::default();
    let token = ClipboardToken(7);
    let old_entity = app.new_entity(()).unwrap();
    let old_origin = app.entity_origin(old_entity.id()).unwrap();
    let pending = PendingClipboardRead {
        origin: old_origin,
        window,
        token,
    };

    drop(old_entity);
    let _ = app.poll_async_work();

    let replacement = app.new_entity(()).unwrap();
    let replacement_origin = app.entity_origin(replacement.id()).unwrap();
    let stale = pending.finish("old epoch text");
    let mut dispatched = Vec::new();

    let rejected = app
        .dispatch_platform_completion(stale, |_app, _origin, _window, payload| {
            dispatched.push(payload);
        })
        .unwrap_err();

    assert_eq!(rejected.origin(), old_origin);
    assert!(dispatched.is_empty(), "stale payload must remain opaque");

    let fresh = PlatformCompletion::for_window(
        replacement_origin,
        window,
        PlatformCompletionPayload::ClipboardReadText {
            token,
            text: "fresh text".to_owned(),
        },
    );
    app.dispatch_platform_completion(fresh, |_app, origin, target, payload| {
        assert_eq!(origin, replacement_origin);
        assert_eq!(target, window);
        dispatched.push(payload);
    })
    .unwrap();

    assert!(matches!(
        dispatched.as_slice(),
        [PlatformCompletionPayload::ClipboardReadText {
            token: ClipboardToken(7),
            text,
        }] if text == "fresh text"
    ));
}

#[test]
fn application_shutdown_quarantines_output_from_a_running_worker() {
    let dropped = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let mut app = Application::new();
    let entity = app.new_entity(()).unwrap();
    let origin = app.entity_origin(entity.id()).unwrap();
    let (_task, ticket) = app
        .register_task::<DropProbe>(origin, "shutdown race")
        .unwrap();
    let runnable = ticket.into_runnable(
        {
            let dropped = dropped.clone();
            move |_| {
                started_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                DropProbe(dropped)
            }
        },
        Arc::new(NoopDispatcher),
        None,
    );
    let worker = thread::spawn(runnable);
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();

    drop(app);
    release_tx.send(()).unwrap();
    worker.join().unwrap();

    assert_eq!(
        dropped.load(Ordering::SeqCst),
        0,
        "an unacknowledged shutdown record is leaked rather than dropping output on the worker"
    );
    drop(entity);
}
