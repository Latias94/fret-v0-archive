mod attempt;
mod authority;
mod contract;
mod handler_binding;
mod integration;
mod store;
mod transaction;

pub use attempt::{SealedViewRenderAttempt, ViewRenderAttempt};
pub use authority::WindowUiAuthority;
pub use contract::{
    InvalidatedViewPlacement, RenderAttemptId, ViewPlacementId, WindowHandlerBinding,
    WindowHandlerKindId, WindowPublicationError, WindowPublicationId,
};
#[doc(hidden)]
pub use handler_binding::{PendingEntityHandler, PendingWindowHandler};
pub use transaction::{PreparedWindowPublication, WindowPublicationDraft, WindowPublicationSwap};

pub(crate) use store::WindowPublicationStore;

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::{Rc, Weak};

    use crate::application::{Application, RuntimeInner};
    use crate::resource::{ScopeId, ScopeKey};

    use super::WindowPublicationId;

    struct CandidatePresenceProbe {
        runtime: Weak<RuntimeInner>,
        publication: WindowPublicationId,
        present_during_drop: Rc<Cell<Option<bool>>>,
    }

    impl Drop for CandidatePresenceProbe {
        fn drop(&mut self) {
            let present = self.runtime.upgrade().is_some_and(|runtime| {
                runtime
                    .window_publications
                    .borrow()
                    .publication(self.publication)
                    .is_ok()
            });
            self.present_during_drop.set(Some(present));
        }
    }

    fn window(app: &mut Application) -> ScopeId {
        app.create_window_scope(ScopeKey::from_u128(0x3444_0001), "window", None)
            .unwrap()
    }

    #[test]
    fn prepare_failure_aborts_the_candidate_before_releasing_render_pins() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let draft = app.begin_window_publication(window).unwrap();
        let publication = draft.id();
        let present_during_drop = Rc::new(Cell::new(None));
        let entity = app
            .new_entity(CandidatePresenceProbe {
                runtime: Rc::downgrade(app.runtime()),
                publication,
                present_during_drop: present_during_drop.clone(),
            })
            .unwrap();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap().seal();
        drop(entity);

        assert!(
            app.prepare_window_publication(&authority, draft, vec![attempt])
                .is_err()
        );

        assert_eq!(present_during_drop.get(), Some(false));
        assert_eq!(app.window_publication_head(window).unwrap(), None);
    }

    #[test]
    fn last_strong_release_does_not_mutate_the_current_publication_record() {
        let mut app = Application::new();
        let authority = app.acquire_window_ui_authority().unwrap();
        let window = window(&mut app);
        let entity = app.new_entity(0_u64).unwrap();
        let draft = app.begin_window_publication(window).unwrap();
        let publication = draft.id();
        let placement = app.create_view_placement(&draft, entity.id()).unwrap();
        let attempt = app.begin_view_render(&draft, placement).unwrap();
        let prepared = app
            .prepare_window_publication(&authority, draft, vec![attempt.seal()])
            .unwrap();
        drop(prepared.publish());

        drop(entity);

        let publications = app.runtime().window_publications.borrow();
        let current = publications
            .publication(publication)
            .expect("the current publication must remain live");
        assert!(
            current.placements.contains_key(&placement),
            "last-strong release must affect future publications without rewriting the current head"
        );
    }
}
