use std::collections::HashSet;

use fret_core::AppWindowId;

/// Coalesced animation-frame requests that should wake exactly once per window until drained.
#[derive(Default, Debug, Clone)]
pub(crate) struct AnimationFrameRequests {
    windows: HashSet<AppWindowId>,
}

impl AnimationFrameRequests {
    pub(crate) fn request(&mut self, window: AppWindowId) -> bool {
        self.windows.insert(window)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn clear(&mut self) {
        self.windows.clear();
    }

    pub(crate) fn has_pending(&self) -> bool {
        !self.windows.is_empty()
    }

    pub(crate) fn drain(&mut self) -> impl Iterator<Item = AppWindowId> {
        self.windows.drain()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_coalesces_duplicate_windows() {
        let window = AppWindowId::default();
        let mut requests = AnimationFrameRequests::default();

        assert!(requests.request(window));
        assert!(!requests.request(window));

        let drained: Vec<_> = requests.drain().collect();
        assert_eq!(drained, vec![window]);
        assert!(!requests.has_pending());
    }

    #[test]
    fn drain_clears_pending_state() {
        let mut requests = AnimationFrameRequests::default();
        let window = AppWindowId::default();

        requests.request(window);
        assert!(requests.has_pending());

        let drained: HashSet<_> = requests.drain().collect();
        assert_eq!(drained, HashSet::from([window]));
        assert!(!requests.has_pending());
    }
}
