use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

use accesskit::{ActionRequest, Rect, TreeUpdate};
use fret_core::PublishedSemanticsSnapshot;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::raw_window_handle::HasWindowHandle;
use winit::window::Window;

struct ActivationHandlerImpl {
    requested: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
}

impl accesskit::ActivationHandler for ActivationHandlerImpl {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.requested.store(true, Ordering::SeqCst);
        self.active.store(true, Ordering::SeqCst);
        None
    }
}

struct ActionHandlerImpl {
    tx: mpsc::Sender<QueuedAccessibilityAction>,
    current_publication: Arc<Mutex<Option<PublishedSemanticsSnapshot>>>,
}

impl accesskit::ActionHandler for ActionHandlerImpl {
    fn do_action(&mut self, request: ActionRequest) {
        let publication = match self.current_publication.lock() {
            Ok(publication) => publication.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        let Some(publication) = publication else {
            tracing::debug!("ignored accessibility action without a published semantics tree");
            return;
        };
        let _ = self
            .tx
            .send(QueuedAccessibilityAction::new(request, publication));
    }
}

struct DeactivationHandlerImpl {
    active: Arc<AtomicBool>,
    current_publication: Arc<Mutex<Option<PublishedSemanticsSnapshot>>>,
}

impl accesskit::DeactivationHandler for DeactivationHandlerImpl {
    fn deactivate_accessibility(&mut self) {
        self.active.store(false, Ordering::SeqCst);
        replace_publication(&self.current_publication, None);
    }
}

/// One native accessibility request paired with the semantics publication current at callback
/// ingress.
///
/// This is an ingress snapshot used for fail-closed stale validation. It does not claim that the
/// retained publication causally produced the native request.
#[derive(Debug, Clone)]
pub struct QueuedAccessibilityAction {
    request: ActionRequest,
    publication: PublishedSemanticsSnapshot,
}

impl QueuedAccessibilityAction {
    pub fn new(request: ActionRequest, publication: PublishedSemanticsSnapshot) -> Self {
        Self {
            request,
            publication,
        }
    }

    pub fn request(&self) -> &ActionRequest {
        &self.request
    }

    pub fn publication(&self) -> &PublishedSemanticsSnapshot {
        &self.publication
    }
}

fn replace_publication(
    current: &Mutex<Option<PublishedSemanticsSnapshot>>,
    publication: Option<PublishedSemanticsSnapshot>,
) {
    match current.lock() {
        Ok(mut current) => *current = publication,
        Err(poisoned) => *poisoned.into_inner() = publication,
    }
}

pub struct WinitAccessibility {
    adapter: Option<crate::accessibility_accesskit_platform::Adapter>,
    actions_rx: mpsc::Receiver<QueuedAccessibilityAction>,
    current_publication: Arc<Mutex<Option<PublishedSemanticsSnapshot>>>,
    activation_requested: Arc<AtomicBool>,
    is_active: Arc<AtomicBool>,
}

impl WinitAccessibility {
    pub fn new(event_loop: &dyn ActiveEventLoop, window: &dyn Window) -> Self {
        let _ = event_loop;

        let (actions_tx, actions_rx) = mpsc::channel::<QueuedAccessibilityAction>();
        let current_publication = Arc::new(Mutex::new(None));
        let activation_requested: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));
        let is_active: Arc<AtomicBool> = Arc::new(AtomicBool::new(false));

        let current_publication_for_action = current_publication.clone();
        let current_publication_for_deactivation = current_publication.clone();
        let actions_tx_for_handler = actions_tx.clone();
        let activation_requested_for_handler = activation_requested.clone();
        let is_active_for_handler = is_active.clone();

        let adapter = window.window_handle().ok().map(|h| h.as_raw()).map(|raw| {
            crate::accessibility_accesskit_platform::Adapter::new(
                raw,
                ActivationHandlerImpl {
                    requested: activation_requested_for_handler,
                    active: is_active_for_handler.clone(),
                },
                ActionHandlerImpl {
                    tx: actions_tx_for_handler,
                    current_publication: current_publication_for_action,
                },
                DeactivationHandlerImpl {
                    active: is_active_for_handler,
                    current_publication: current_publication_for_deactivation,
                },
            )
        });

        let mut out = Self {
            adapter,
            actions_rx,
            current_publication,
            activation_requested,
            is_active,
        };
        out.refresh_window_bounds(window);
        out
    }

    pub fn process_event(&mut self, window: &dyn Window, event: &WindowEvent) {
        match event {
            WindowEvent::Focused(is_focused) => {
                if let Some(adapter) = self.adapter.as_mut() {
                    adapter.set_focus(*is_focused);
                }
            }
            WindowEvent::Moved(_) | WindowEvent::SurfaceResized(_) => {
                self.refresh_window_bounds(window);
            }
            #[allow(unreachable_patterns)]
            WindowEvent::ScaleFactorChanged { .. } => {
                self.refresh_window_bounds(window);
            }
            _ => {}
        }
    }

    pub fn publish_semantics_if_active(
        &mut self,
        publication: PublishedSemanticsSnapshot,
        scale_factor: f64,
    ) {
        let Some(adapter) = self.adapter.as_mut() else {
            return;
        };
        let current_publication = self.current_publication.clone();
        adapter.update_if_active(move || {
            let update = fret_a11y_accesskit::tree_update_from_published_snapshot(
                &publication,
                scale_factor,
            );
            replace_publication(&current_publication, Some(publication));
            update
        });
    }

    pub fn clear_published_semantics(&mut self) {
        replace_publication(&self.current_publication, None);
    }

    pub fn take_activation_request(&self) -> bool {
        self.activation_requested.swap(false, Ordering::SeqCst)
    }

    pub fn is_active(&self) -> bool {
        self.is_active.load(Ordering::SeqCst)
    }

    pub fn drain_actions(&mut self, out: &mut Vec<QueuedAccessibilityAction>) {
        while let Ok(req) = self.actions_rx.try_recv() {
            out.push(req);
        }
    }

    fn refresh_window_bounds(&mut self, window: &dyn Window) {
        let Some(adapter) = self.adapter.as_mut() else {
            return;
        };

        let outer_position: (_, _) = window
            .outer_position()
            .unwrap_or_default()
            .cast::<f64>()
            .into();
        let outer_size: (_, _) = window.outer_size().cast::<f64>().into();
        let inner_position: (_, _) = window.surface_position().cast::<f64>().into();
        let inner_size: (_, _) = window.surface_size().cast::<f64>().into();

        adapter.set_window_bounds(
            Rect::from_origin_size(outer_position, outer_size),
            Rect::from_origin_size(inner_position, inner_size),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use accesskit::{
        Action, ActionHandler, ActivationHandler, DeactivationHandler, NodeId, TreeId,
    };
    use fret_core::{
        AppWindowId, PublishedSemanticsSnapshot, SemanticsRevision, SemanticsSnapshot,
        SemanticsTreeId,
    };

    fn publication(tree: u64, revision: u64) -> PublishedSemanticsSnapshot {
        PublishedSemanticsSnapshot::new(
            SemanticsTreeId::from_raw(tree).expect("non-zero tree ID"),
            SemanticsRevision::from_raw(revision).expect("non-zero revision"),
            Arc::new(SemanticsSnapshot {
                window: AppWindowId::default(),
                ..Default::default()
            }),
        )
    }

    #[test]
    fn activation_handler_requests_initial_tree_and_sets_flags() {
        let requested = Arc::new(AtomicBool::new(false));
        let active = Arc::new(AtomicBool::new(false));
        let mut handler = ActivationHandlerImpl {
            requested: requested.clone(),
            active: active.clone(),
        };

        assert!(handler.request_initial_tree().is_none());
        assert!(requested.load(Ordering::SeqCst));
        assert!(active.load(Ordering::SeqCst));
    }

    #[test]
    fn action_handler_queues_once_with_the_publication_current_at_callback_ingress() {
        let first = publication(7, 11);
        let current_publication = Arc::new(Mutex::new(Some(first.clone())));
        let (tx, rx) = mpsc::channel();
        let mut handler = ActionHandlerImpl {
            tx,
            current_publication: current_publication.clone(),
        };

        let req = ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: NodeId(1),
            data: None,
        };
        handler.do_action(req.clone());
        *current_publication.lock().expect("publication lock") = Some(publication(8, 12));

        let queued = rx.try_recv().expect("queued action");
        assert_eq!(queued.request(), &req);
        assert_eq!(queued.publication().tree(), first.tree());
        assert_eq!(queued.publication().revision(), first.revision());
        assert!(
            rx.try_recv().is_err(),
            "one callback ingress must produce exactly one queued action"
        );
    }

    #[test]
    fn deactivation_handler_clears_active_flag_and_publication() {
        let active = Arc::new(AtomicBool::new(true));
        let current_publication = Arc::new(Mutex::new(Some(publication(7, 11))));
        let mut handler = DeactivationHandlerImpl {
            active: active.clone(),
            current_publication: current_publication.clone(),
        };

        handler.deactivate_accessibility();
        assert!(!active.load(Ordering::SeqCst));
        assert!(
            current_publication
                .lock()
                .expect("publication lock")
                .is_none()
        );
    }
}
