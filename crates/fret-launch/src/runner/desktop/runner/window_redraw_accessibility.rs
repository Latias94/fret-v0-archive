use fret_core::AppWindowId;
use fret_runner_winit::accessibility;
use fret_runtime::Application;

use super::WinitAppDriver;

trait AccessibilityPublicationTarget {
    fn publish(&mut self, publication: fret_core::PublishedSemanticsSnapshot, scale_factor: f64);

    fn clear(&mut self);
}

impl AccessibilityPublicationTarget for accessibility::WinitAccessibility {
    fn publish(&mut self, publication: fret_core::PublishedSemanticsSnapshot, scale_factor: f64) {
        self.publish_semantics_if_active(publication, scale_factor);
    }

    fn clear(&mut self) {
        self.clear_published_semantics();
    }
}

fn reconcile_accessibility_publication<T: AccessibilityPublicationTarget>(
    target: &mut T,
    publication: Option<fret_core::PublishedSemanticsSnapshot>,
    cached_publication: &mut Option<fret_core::PublishedSemanticsSnapshot>,
    scale_factor: f64,
) {
    match publication {
        Some(publication) => {
            target.publish(publication.clone(), scale_factor);
            *cached_publication = Some(publication);
        }
        None => {
            target.clear();
            *cached_publication = None;
        }
    }
}

fn reconcile_accessibility_activity<T: AccessibilityPublicationTarget>(
    target: Option<&mut T>,
    publication: Option<fret_core::PublishedSemanticsSnapshot>,
    cached_publication: &mut Option<fret_core::PublishedSemanticsSnapshot>,
    scale_factor: f64,
) {
    let Some(target) = target else {
        *cached_publication = None;
        return;
    };

    reconcile_accessibility_publication(target, publication, cached_publication, scale_factor);
}

pub(super) fn update_window_redraw_accessibility_snapshot<D: WinitAppDriver>(
    driver: &mut D,
    app: &mut Application,
    app_window: AppWindowId,
    user: &mut D::WindowState,
    accessibility: &mut Option<accessibility::WinitAccessibility>,
    published_semantics_snapshot: &mut Option<fret_core::PublishedSemanticsSnapshot>,
    scale_factor: f64,
) {
    let active = accessibility
        .as_ref()
        .is_some_and(accessibility::WinitAccessibility::is_active);
    let publication = active
        .then(|| driver.published_semantics_snapshot(app, app_window, user))
        .flatten();
    reconcile_accessibility_activity(
        accessibility.as_mut(),
        publication,
        published_semantics_snapshot,
        scale_factor,
    );
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use fret_core::{
        AppWindowId, PublishedSemanticsSnapshot, SemanticsRevision, SemanticsSnapshot,
        SemanticsTreeId,
    };

    use super::{
        AccessibilityPublicationTarget, reconcile_accessibility_activity,
        reconcile_accessibility_publication,
    };

    #[derive(Default)]
    struct RecordingTarget {
        published: Vec<PublishedSemanticsSnapshot>,
        clear_calls: usize,
    }

    impl AccessibilityPublicationTarget for RecordingTarget {
        fn publish(&mut self, publication: PublishedSemanticsSnapshot, _scale_factor: f64) {
            self.published.push(publication);
        }

        fn clear(&mut self) {
            self.clear_calls += 1;
        }
    }

    fn publication(revision: u64) -> PublishedSemanticsSnapshot {
        PublishedSemanticsSnapshot::new(
            SemanticsTreeId::from_raw(7).expect("non-zero tree ID"),
            SemanticsRevision::from_raw(revision).expect("non-zero revision"),
            Arc::new(SemanticsSnapshot {
                window: AppWindowId::default(),
                ..SemanticsSnapshot::default()
            }),
        )
    }

    #[test]
    fn missing_driver_publication_clears_platform_and_runner_cache() {
        let mut target = RecordingTarget::default();
        let mut cache = Some(publication(11));

        reconcile_accessibility_publication(&mut target, None, &mut cache, 1.0);

        assert_eq!(target.clear_calls, 1);
        assert!(target.published.is_empty());
        assert!(cache.is_none());
    }

    #[test]
    fn current_driver_publication_updates_platform_and_runner_cache_together() {
        let mut target = RecordingTarget::default();
        let mut cache = Some(publication(11));
        let current = publication(12);

        reconcile_accessibility_publication(&mut target, Some(current.clone()), &mut cache, 2.0);

        assert_eq!(target.clear_calls, 0);
        assert_eq!(target.published.len(), 1);
        assert_eq!(target.published[0].revision(), current.revision());
        assert_eq!(
            cache.as_ref().map(PublishedSemanticsSnapshot::revision),
            Some(current.revision())
        );
    }

    #[test]
    fn inactive_accessibility_clears_platform_and_runner_cache() {
        let mut target = RecordingTarget::default();
        let mut cache = Some(publication(11));

        reconcile_accessibility_activity(Some(&mut target), None, &mut cache, 1.0);

        assert_eq!(target.clear_calls, 1);
        assert!(target.published.is_empty());
        assert!(cache.is_none());
    }
}
