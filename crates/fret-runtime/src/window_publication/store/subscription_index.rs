use std::collections::{HashMap, HashSet};

use super::super::subscription_binding::{
    PublishedWindowSubscription, WindowSubscriptionIdentity, WindowSubscriptionSourceId,
};
use super::super::{
    ViewPlacementId, WindowHandlerBinding, WindowPublicationError, WindowPublicationId,
};
use super::WindowPublicationStore;

pub(super) struct PreparedSubscriptionIndex {
    pub(super) products: HashMap<WindowSubscriptionIdentity, PublishedWindowSubscription>,
    pub(super) sources: Vec<WindowSubscriptionSourceId>,
    pub(super) activation_sources: Vec<WindowSubscriptionSourceId>,
}

pub(super) fn prepare(
    publication: WindowPublicationId,
    placement_ranks: &HashMap<ViewPlacementId, u64>,
    products: Vec<PublishedWindowSubscription>,
    new_sources: &[WindowSubscriptionSourceId],
) -> Result<PreparedSubscriptionIndex, WindowPublicationError> {
    let expected_product_count = products.len();
    let expected_new_source_count = new_sources.len();
    let new_sources = new_sources.iter().copied().collect::<HashSet<_>>();
    let mut ordered_sources = products
        .iter()
        .map(|subscription| {
            let rank = placement_ranks
                .get(&subscription.identity.placement)
                .copied()
                .ok_or(WindowPublicationError::StalePlacement {
                    placement: subscription.identity.placement,
                })?;
            Ok((rank, subscription.identity.key.clone(), subscription.source))
        })
        .collect::<Result<Vec<_>, WindowPublicationError>>()?;
    ordered_sources.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
    let activation_sources = ordered_sources
        .iter()
        .filter(|(_, _, source)| new_sources.contains(source))
        .map(|(_, _, source)| *source)
        .collect::<Vec<_>>();
    if new_sources.len() != expected_new_source_count
        || activation_sources.len() != new_sources.len()
    {
        return Err(WindowPublicationError::SubscriptionSourceAccounting { publication });
    }
    let products = products
        .into_iter()
        .map(|subscription| (subscription.identity.clone(), subscription))
        .collect::<HashMap<_, _>>();
    if products.len() != expected_product_count {
        return Err(WindowPublicationError::SubscriptionSourceAccounting { publication });
    }
    Ok(PreparedSubscriptionIndex {
        products,
        sources: ordered_sources
            .into_iter()
            .map(|(_, _, source)| source)
            .collect(),
        activation_sources,
    })
}

impl WindowPublicationStore {
    pub(in crate::window_publication) fn current_subscription(
        &self,
        identity: &WindowSubscriptionIdentity,
    ) -> Option<&PublishedWindowSubscription> {
        let placement = self.placement(identity.placement).ok()?;
        let head = self.head(placement.window)?;
        self.publication(head).ok()?.subscriptions.get(identity)
    }

    pub(in crate::window_publication) fn publication_subscription_sources(
        &self,
        publication: WindowPublicationId,
    ) -> Result<HashSet<WindowSubscriptionSourceId>, WindowPublicationError> {
        Ok(self
            .publication(publication)?
            .subscriptions
            .values()
            .map(|subscription| subscription.source)
            .collect())
    }

    pub(in crate::window_publication) fn subscription_sources_to_activate(
        &self,
        publication: WindowPublicationId,
    ) -> Result<Vec<WindowSubscriptionSourceId>, WindowPublicationError> {
        Ok(self
            .publication(publication)?
            .subscription_activation_sources
            .clone())
    }

    pub(in crate::window_publication) fn current_subscription_sources(
        &self,
        window: crate::resource::ScopeId,
    ) -> Result<Vec<WindowSubscriptionSourceId>, WindowPublicationError> {
        let Some(publication) = self.head(window) else {
            return Ok(Vec::new());
        };
        Ok(self.publication(publication)?.subscription_sources.clone())
    }

    pub(in crate::window_publication) fn resolve_current_subscription(
        &self,
        identity: &WindowSubscriptionIdentity,
        source: WindowSubscriptionSourceId,
    ) -> Result<WindowHandlerBinding, WindowPublicationError> {
        let placement = self.placement(identity.placement)?;
        let head = self
            .head(placement.window)
            .ok_or(WindowPublicationError::StaleWindowSubscription { source_id: source })?;
        let subscription = self
            .publication(head)?
            .subscriptions
            .get(identity)
            .filter(|subscription| subscription.source == source)
            .ok_or(WindowPublicationError::StaleWindowSubscription { source_id: source })?;
        Ok(subscription.callback)
    }
}
