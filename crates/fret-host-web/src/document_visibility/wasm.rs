use std::cell::RefCell;
use std::future;
use std::rc::Rc;
use std::sync::Arc;

use fret_runtime::subscription::SubscriptionUnregisterError;
use fret_ui::window_subscription::{
    SourceActivationError, SourceActivationReceipt, WindowSubscriptionActivation,
};
use wasm_bindgen::JsCast as _;
use wasm_bindgen::closure::Closure;
use web_sys::{Document, Event};

use super::{DocumentVisibility, DocumentVisibilityHubInner};

const EVENT_NAME: &str = "visibilitychange";

struct DomListenerRegistration {
    document: Document,
    callback: Option<Closure<dyn FnMut(Event)>>,
    attached: bool,
}

impl DomListenerRegistration {
    fn detached(document: Document, callback: Closure<dyn FnMut(Event)>) -> Self {
        Self {
            document,
            callback: Some(callback),
            attached: false,
        }
    }

    fn attach(&mut self) -> Result<(), SourceActivationError> {
        let callback = self.callback.as_ref().ok_or_else(|| {
            SourceActivationError::new(
                "the document visibility callback was quarantined after removal failure",
            )
        })?;
        self.document
            .add_event_listener_with_callback(EVENT_NAME, callback.as_ref().unchecked_ref())
            .map_err(|_| {
                SourceActivationError::new("the browser rejected the document visibility listener")
            })?;
        self.attached = true;
        Ok(())
    }

    fn detach(&mut self) -> Result<(), wasm_bindgen::JsValue> {
        if !self.attached {
            return Ok(());
        }
        let callback = self.callback.as_ref().ok_or_else(|| {
            wasm_bindgen::JsValue::from_str(
                "the document visibility callback was quarantined after removal failure",
            )
        })?;
        self.document
            .remove_event_listener_with_callback(EVENT_NAME, callback.as_ref().unchecked_ref())?;
        self.attached = false;
        Ok(())
    }

    fn unregister(mut self) -> Result<(), SubscriptionUnregisterError> {
        self.detach().map_err(|_| {
            SubscriptionUnregisterError::new(
                "the browser rejected document visibility listener removal",
            )
        })
    }
}

impl Drop for DomListenerRegistration {
    fn drop(&mut self) {
        if self.attached && self.detach().is_err() {
            // Keep a callback retained by the DOM valid even when removal itself is failing. The
            // receiver is already fenced by the runtime driver; leaking this inert closure is safer
            // than letting JavaScript call a destroyed wasm-bindgen closure.
            if let Some(callback) = self.callback.take() {
                callback.forget();
            }
        }
    }
}

struct DomListenerCleanup {
    registration: Rc<RefCell<Option<DomListenerRegistration>>>,
    // Retain the allocation used by the source descriptor until physical DOM cleanup completes.
    _hub: Arc<DocumentVisibilityHubInner>,
}

impl DomListenerCleanup {
    fn new(
        registration: Rc<RefCell<Option<DomListenerRegistration>>>,
        hub: Arc<DocumentVisibilityHubInner>,
    ) -> Self {
        Self {
            registration,
            _hub: hub,
        }
    }

    fn unregister(self) -> Result<(), SubscriptionUnregisterError> {
        let registration = self.registration.borrow_mut().take();
        match registration {
            Some(registration) => registration.unregister(),
            None => Err(SubscriptionUnregisterError::new(
                "document visibility registration state was already consumed",
            )),
        }
    }
}

impl Drop for DomListenerCleanup {
    fn drop(&mut self) {
        let Some(registration) = self.registration.borrow_mut().take() else {
            return;
        };
        drop(registration);
    }
}

fn attach_registration(
    registration: &Rc<RefCell<Option<DomListenerRegistration>>>,
) -> Result<(), SourceActivationError> {
    registration
        .borrow_mut()
        .as_mut()
        .ok_or_else(|| {
            SourceActivationError::new(
                "document visibility registration was cancelled during activation",
            )
        })?
        .attach()
}

pub(super) fn activate(
    hub: Arc<DocumentVisibilityHubInner>,
    activation: WindowSubscriptionActivation,
) -> Result<SourceActivationReceipt, SourceActivationError> {
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| SourceActivationError::new("the browser Document is unavailable"))?;
    let registration = Rc::new(RefCell::new(None));
    let cleanup = DomListenerCleanup::new(Rc::clone(&registration), hub);
    let activated = activation
        .into_local()?
        .submit_unregister(move || future::ready(cleanup.unregister()))?;
    let receiver = activated.receiver();
    let callback_document = document.clone();
    let callback = Closure::wrap(Box::new(move |_event: Event| {
        let visibility = DocumentVisibility::from_hidden(callback_document.hidden());
        let _ = receiver.submit(visibility.canonical_payload());
    }) as Box<dyn FnMut(Event)>);
    assert!(
        registration
            .borrow_mut()
            .replace(DomListenerRegistration::detached(document, callback))
            .is_none()
    );

    // The unregister driver owns the complete DOM cleanup path before the listener can run.
    attach_registration(&registration)?;
    Ok(activated.finish())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use fret_core::{AppWindowId, Point, Px, Rect, Size};
    use fret_runtime::execution::{
        DispatchPriority, FutureDrain, FutureDrainClaimed, FutureDriverFailure,
        FutureSpawnRejectReason, FutureSpawnRejected, FutureSpawner, LocalDriver,
        LocalDriverPermit, Runnable, SendDriver,
    };
    use fret_runtime::resource::ScopeKey;
    use fret_runtime::{Dispatcher, ExecCapabilities};
    use fret_ui::element::TextProps;
    use fret_ui::publication::WindowUiRuntime;
    use fret_ui::{IntoElement, View, ViewCx};
    use js_sys::Promise;
    use wasm_bindgen::JsValue;
    use wasm_bindgen_futures::JsFuture;
    use wasm_bindgen_test::*;

    use super::*;
    use crate::{DocumentGeneration, DocumentVisibilityHub, DocumentVisibilitySource};

    // These source-lifecycle tests never execute layout or acquire renderer resources.
    struct PublicationServices;

    impl fret_core::TextService for PublicationServices {
        fn prepare(
            &mut self,
            _input: &fret_core::TextInput,
            _constraints: fret_core::TextConstraints,
        ) -> (fret_core::TextBlobId, fret_core::TextMetrics) {
            panic!("publication-only tests must not prepare text")
        }

        fn release(&mut self, _blob: fret_core::TextBlobId) {
            panic!("publication-only tests own no text blobs")
        }
    }

    impl fret_core::PathService for PublicationServices {
        fn prepare(
            &mut self,
            _commands: &[fret_core::PathCommand],
            _style: fret_core::PathStyle,
            _constraints: fret_core::PathConstraints,
        ) -> (fret_core::PathId, fret_core::PathMetrics) {
            panic!("publication-only tests must not prepare paths")
        }

        fn release(&mut self, _path: fret_core::PathId) {
            panic!("publication-only tests own no paths")
        }
    }

    impl fret_core::SvgService for PublicationServices {
        fn register_svg(&mut self, _bytes: &[u8]) -> fret_core::SvgId {
            panic!("publication-only tests must not register SVGs")
        }

        fn unregister_svg(&mut self, _svg: fret_core::SvgId) -> bool {
            panic!("publication-only tests own no SVGs")
        }
    }

    impl fret_core::MaterialService for PublicationServices {
        fn register_material(
            &mut self,
            _desc: fret_core::MaterialDescriptor,
        ) -> Result<fret_core::MaterialId, fret_core::MaterialRegistrationError> {
            panic!("publication-only tests must not register materials")
        }

        fn unregister_material(&mut self, _id: fret_core::MaterialId) -> bool {
            panic!("publication-only tests own no materials")
        }
    }

    fn attach_window_ui(
        app: &mut fret_runtime::Application,
    ) -> Result<WindowUiRuntime, fret_ui::authoring::AuthoringError> {
        // SAFETY: this browser mechanism test owns the complete Application/Window UI lifecycle.
        unsafe { WindowUiRuntime::attach_unchecked(app) }
    }

    wasm_bindgen_test_configure!(run_in_browser);

    #[derive(Default)]
    struct BrowserTestDispatcher {
        wakes: AtomicUsize,
    }

    impl BrowserTestDispatcher {
        fn wake_count(&self) -> usize {
            self.wakes.load(Ordering::SeqCst)
        }
    }

    // SAFETY: the test dispatcher is process-lifetime for each test, executes every accepted
    // runnable exactly once, and records wake hints without retaining user code.
    unsafe impl Dispatcher for BrowserTestDispatcher {
        fn dispatch_on_main_thread(&self, task: Runnable) {
            task();
        }

        fn dispatch_background(&self, task: Runnable, _priority: DispatchPriority) {
            task();
        }

        fn dispatch_after(&self, _delay: Duration, task: Runnable) {
            task();
        }

        fn wake(&self, _window: Option<AppWindowId>) {
            self.wakes.fetch_add(1, Ordering::SeqCst);
        }

        fn exec_capabilities(&self) -> ExecCapabilities {
            ExecCapabilities::default()
        }
    }

    #[derive(Default)]
    struct BrowserTestSpawner {
        close_claimed: AtomicBool,
    }

    // SAFETY: every accepted local driver is submitted exactly once to the browser microtask
    // executor. Close is single-claim and deliberately fail-closed because this test adapter does
    // not count browser-owned tasks; it can never manufacture a quiescence proof.
    unsafe impl FutureSpawner for BrowserTestSpawner {
        fn spawn_send(&self, driver: SendDriver) -> Result<(), FutureSpawnRejected<SendDriver>> {
            Err(FutureSpawnRejected::new(
                FutureSpawnRejectReason::Unsupported,
                driver,
            ))
        }

        fn spawn_local(&self, driver: LocalDriver) -> Result<(), FutureSpawnRejected<LocalDriver>> {
            wasm_bindgen_futures::spawn_local(driver);
            Ok(())
        }

        fn reserve_local(&self) -> Result<LocalDriverPermit, FutureSpawnRejectReason> {
            if self.close_claimed.load(Ordering::SeqCst) {
                return Err(FutureSpawnRejectReason::Closed);
            }
            // SAFETY: the permit stays on the browser main thread. Submission is infallible and
            // schedules exactly one driver; abandonment has no retained reservation state.
            Ok(unsafe { LocalDriverPermit::new(wasm_bindgen_futures::spawn_local, || {}) })
        }

        fn begin_close(&self) -> Result<FutureDrain, FutureDrainClaimed> {
            self.close_claimed
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .map_err(|_| FutureDrainClaimed)?;
            Ok(Box::pin(std::future::ready(Err(
                FutureDriverFailure::DrainUnsupported,
            ))))
        }
    }

    struct VisibilityView {
        source: DocumentVisibilitySource,
        events: Vec<DocumentVisibility>,
    }

    impl View for VisibilityView {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            cx.subscribe(
                "document-visibility",
                self.source.clone(),
                |view, visibility, _cx| view.events.push(visibility),
            );
            TextProps::new("document visibility")
        }
    }

    fn bounds() -> Rect {
        Rect::new(
            Point::new(Px(0.0), Px(0.0)),
            Size::new(Px(320.0), Px(180.0)),
        )
    }

    fn dispatch_visibility(document: &Document) {
        let event = Event::new(EVENT_NAME).expect("visibility event should construct");
        assert!(
            document
                .dispatch_event(&event)
                .expect("visibility event should dispatch")
        );
    }

    async fn yield_to_browser() {
        JsFuture::from(Promise::resolve(&JsValue::UNDEFINED))
            .await
            .expect("resolved browser promise should settle");
    }

    #[wasm_bindgen_test]
    fn dom_registration_removes_the_exact_callback() {
        let document = web_sys::window()
            .and_then(|window| window.document())
            .expect("browser Document should exist");
        let hits = Rc::new(std::cell::Cell::new(0));
        let callback_hits = Rc::clone(&hits);
        let callback = Closure::wrap(Box::new(move |_event: Event| {
            callback_hits.set(callback_hits.get() + 1);
        }) as Box<dyn FnMut(Event)>);
        let mut registration = DomListenerRegistration::detached(document.clone(), callback);
        registration.attach().expect("listener should attach");

        dispatch_visibility(&document);
        assert_eq!(hits.get(), 1);
        registration
            .unregister()
            .expect("listener should unregister");
        dispatch_visibility(&document);
        assert_eq!(hits.get(), 1);
    }

    #[wasm_bindgen_test]
    fn driver_drop_cleanup_prevents_late_dom_listener_attachment() {
        let document = web_sys::window()
            .and_then(|window| window.document())
            .expect("browser Document should exist");
        let hits = Rc::new(std::cell::Cell::new(0));
        let callback_hits = Rc::clone(&hits);
        let callback = Closure::wrap(Box::new(move |_event: Event| {
            callback_hits.set(callback_hits.get() + 1);
        }) as Box<dyn FnMut(Event)>);
        let registration = Rc::new(RefCell::new(Some(DomListenerRegistration::detached(
            document.clone(),
            callback,
        ))));

        let hub = DocumentVisibilityHub::new();
        drop(DomListenerCleanup::new(Rc::clone(&registration), hub.inner));
        assert!(attach_registration(&registration).is_err());
        dispatch_visibility(&document);
        assert_eq!(hits.get(), 0);
    }

    #[wasm_bindgen_test(async)]
    async fn production_source_reuses_and_fences_late_dom_ingress_before_unregister() {
        let document = web_sys::window()
            .and_then(|window| window.document())
            .expect("browser Document should exist");
        let dispatcher = Arc::new(BrowserTestDispatcher::default());
        let source = DocumentVisibilityHub::new().source(DocumentGeneration::INITIAL);
        let mut app = fret_runtime::execution::integration::new_application_with_execution_ports(
            dispatcher.clone(),
            Arc::new(BrowserTestSpawner::default()),
        );
        let window = AppWindowId::default();
        let scope = app
            .create_window_scope(
                ScopeKey::from_u128(0x7d36_8c21_4b84_4f87_a4ef_9d32_82be_4d92),
                "browser visibility test",
                None,
            )
            .expect("Window scope should construct");
        app.bind_platform_window(window, scope)
            .expect("platform Window should bind");
        let view = app
            .new_entity(VisibilityView {
                source,
                events: Vec::new(),
            })
            .expect("View Entity should construct");
        let mut windows = attach_window_ui(&mut app).expect("Window UI runtime should attach");

        windows
            .publish_window(
                &mut app,
                &mut PublicationServices,
                window,
                bounds(),
                "visibility-root",
                view.clone(),
            )
            .expect("first publication should activate the source");
        yield_to_browser().await;
        dispatch_visibility(&document);
        assert_eq!(
            windows
                .drain_subscriptions(&mut app, window)
                .expect("current source should drain"),
            1
        );
        assert_eq!(
            view.read(&app, |view| view.events.clone()).unwrap(),
            [DocumentVisibility::Visible]
        );

        windows
            .publish_window(
                &mut app,
                &mut PublicationServices,
                window,
                bounds(),
                "visibility-root",
                view.clone(),
            )
            .expect("equal descriptor should reuse the source");
        dispatch_visibility(&document);
        assert_eq!(
            windows
                .drain_subscriptions(&mut app, window)
                .expect("reused source should drain once"),
            1
        );
        assert_eq!(
            view.read(&app, |view| view.events.clone()).unwrap(),
            [DocumentVisibility::Visible, DocumentVisibility::Visible]
        );

        windows
            .publish_window(
                &mut app,
                &mut PublicationServices,
                window,
                bounds(),
                "visibility-root",
                TextProps::new("source removed"),
            )
            .expect("publication without the source should commit");
        let wake_count_before_late_event = dispatcher.wake_count();
        dispatch_visibility(&document);
        assert_eq!(dispatcher.wake_count(), wake_count_before_late_event);
        assert_eq!(
            view.read(&app, |view| view.events.clone()).unwrap(),
            [DocumentVisibility::Visible, DocumentVisibility::Visible]
        );

        yield_to_browser().await;
        let _ = app.poll_async_work();
        let wake_count_after_unregister = dispatcher.wake_count();
        dispatch_visibility(&document);
        assert_eq!(dispatcher.wake_count(), wake_count_after_unregister);
        assert_eq!(
            view.read(&app, |view| view.events.clone()).unwrap(),
            [DocumentVisibility::Visible, DocumentVisibility::Visible]
        );
    }
}
