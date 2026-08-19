use crate::resource::ScopeId;

use super::super::{ViewPlacementId, WindowPublicationId};
use super::{RemovedPublicationProducts, RemovedWindowProducts, WindowPublicationStore};

impl WindowPublicationStore {
    fn current_head_uses_handler(
        &self,
        window: ScopeId,
        handler: crate::handler::HandlerId,
    ) -> bool {
        self.head(window)
            .and_then(|publication| self.publication(publication).ok())
            .is_some_and(|publication| {
                publication
                    .handlers
                    .iter()
                    .any(|product| product.binding.handler_id() == handler)
            })
    }

    pub(in crate::window_publication) fn abort(
        &mut self,
        publication: WindowPublicationId,
    ) -> Option<RemovedPublicationProducts> {
        if publication.runtime != self.runtime {
            return None;
        }
        let record = self.publications.get(publication.slot)?;
        if self.head(record.window) == Some(publication) {
            return None;
        }
        let record = self
            .publications
            .remove(publication.slot)
            .expect("a checked publication must remain live until abort");
        let placement_owners = record
            .created_placements
            .iter()
            .filter_map(|placement| self.remove_placement_record(*placement))
            .collect();
        let handlers = record
            .handlers
            .into_iter()
            .map(|handler| handler.binding)
            .filter(|binding| !self.current_head_uses_handler(record.window, binding.handler_id()))
            .collect();
        Some(RemovedPublicationProducts {
            window: record.window,
            handlers,
            subscription_sources: record
                .subscriptions
                .into_values()
                .map(|subscription| subscription.source)
                .collect(),
            placement_owners,
        })
    }

    pub(in crate::window_publication) fn remove_retired(
        &mut self,
        publication: WindowPublicationId,
    ) -> Option<RemovedPublicationProducts> {
        if publication.runtime != self.runtime {
            return None;
        }
        let retired = self.publications.get(publication.slot)?;
        if self.head(retired.window) == Some(publication) {
            return None;
        }
        let retired = self
            .publications
            .remove(publication.slot)
            .expect("a checked retired publication must remain live until removal");
        let mut placement_owners = Vec::new();
        for placement in retired.placements.into_keys() {
            let remains_current = self
                .head(retired.window)
                .and_then(|head| self.publication(head).ok())
                .is_some_and(|current| current.placements.contains_key(&placement));
            if !remains_current {
                placement_owners.extend(self.remove_placement_record(placement));
            }
        }
        self.remove_invalidations_for_publication(publication);
        let handlers = retired
            .handlers
            .into_iter()
            .map(|handler| handler.binding)
            .filter(|binding| !self.current_head_uses_handler(retired.window, binding.handler_id()))
            .collect();
        Some(RemovedPublicationProducts {
            window: retired.window,
            handlers,
            subscription_sources: retired
                .subscriptions
                .into_values()
                .map(|subscription| subscription.source)
                .collect(),
            placement_owners,
        })
    }

    pub(in crate::window_publication) fn retire_current_for_extension(
        &mut self,
        window: ScopeId,
        publication: WindowPublicationId,
    ) -> Option<RemovedPublicationProducts> {
        if publication.runtime != self.runtime || self.head(window) != Some(publication) {
            return None;
        }
        let current = self.publications.get(publication.slot)?;
        if current.window != window {
            return None;
        }
        let current = self
            .publications
            .remove(publication.slot)
            .expect("a checked current publication must remain live until Extension retirement");
        let placement_owners = current
            .placements
            .into_keys()
            .filter_map(|placement| self.remove_placement_record(placement))
            .collect();
        self.remove_invalidations_for_publication(publication);
        self.heads.remove(&window);
        Some(RemovedPublicationProducts {
            window,
            handlers: current
                .handlers
                .into_iter()
                .map(|handler| handler.binding)
                .collect(),
            subscription_sources: current
                .subscriptions
                .into_values()
                .map(|subscription| subscription.source)
                .collect(),
            placement_owners,
        })
    }

    pub(in crate::window_publication) fn begin_window_retirement(
        &mut self,
        window: ScopeId,
    ) -> RemovedWindowProducts {
        let publications = self
            .publications
            .iter()
            .filter_map(|(slot, record)| {
                (record.window == window).then_some(WindowPublicationId::new(self.runtime, slot))
            })
            .collect::<Vec<_>>();
        let placements = self
            .placements
            .iter()
            .filter_map(|(slot, record)| {
                (record.window == window).then_some(ViewPlacementId::new(self.runtime, slot))
            })
            .collect::<Vec<_>>();
        let placement_owners = placements
            .into_iter()
            .filter_map(|placement| self.remove_placement_record(placement))
            .collect();
        let mut removed = Vec::with_capacity(publications.len());
        for publication in &publications {
            let (handlers, subscription_sources) = self
                .publications
                .remove(publication.slot)
                .map(|record| {
                    (
                        record
                            .handlers
                            .into_iter()
                            .map(|handler| handler.binding)
                            .collect(),
                        record
                            .subscriptions
                            .into_values()
                            .map(|subscription| subscription.source)
                            .collect(),
                    )
                })
                .unwrap_or_default();
            removed.push((*publication, handlers, subscription_sources));
            self.remove_invalidations_for_publication(*publication);
        }
        self.heads.remove(&window);
        RemovedWindowProducts {
            publications: removed,
            placement_owners,
        }
    }

    pub(in crate::window_publication) fn finish_window_retirement(&mut self, window: ScopeId) {
        self.ui_managed_windows.remove(&window);
        if let Some(platform_window) = self.platform_window_by_scope.remove(&window) {
            self.scope_by_platform_window.remove(&platform_window);
        }
    }
}
