use std::collections::HashMap;

use super::super::GlobalElementId;

/// Concrete kernel state touched in one frame may move only from the immediately previous frame.
pub(super) struct TwoFrameKernelStateStore<T> {
    rendered: HashMap<GlobalElementId, T>,
    next: HashMap<GlobalElementId, T>,
}

impl<T> Default for TwoFrameKernelStateStore<T> {
    fn default() -> Self {
        Self {
            rendered: HashMap::new(),
            next: HashMap::new(),
        }
    }
}

impl<T> TwoFrameKernelStateStore<T> {
    pub(super) fn retained_product_is_code_free(&self, mut audit: impl FnMut(&T) -> bool) -> bool {
        let Self { rendered, next } = self;
        rendered.values().chain(next.values()).all(&mut audit)
    }

    pub(super) fn prepare_for_frame(&mut self) {
        std::mem::swap(&mut self.rendered, &mut self.next);
        self.next.clear();
    }

    pub(super) fn with_mut<R>(
        &mut self,
        element: GlobalElementId,
        init: impl FnOnce() -> T,
        f: impl FnOnce(&mut T) -> R,
    ) -> R {
        let state = match self.next.entry(element) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                entry.insert(self.rendered.remove(&element).unwrap_or_else(init))
            }
        };
        f(state)
    }

    pub(super) fn touch(&mut self, element: GlobalElementId) -> bool {
        match self.next.entry(element) {
            std::collections::hash_map::Entry::Occupied(_) => true,
            std::collections::hash_map::Entry::Vacant(entry) => {
                let Some(value) = self.rendered.remove(&element) else {
                    return false;
                };
                entry.insert(value);
                true
            }
        }
    }

    pub(super) fn contains(&self, element: GlobalElementId) -> bool {
        self.next.contains_key(&element) || self.rendered.contains_key(&element)
    }

    pub(super) fn get(&self, element: GlobalElementId) -> Option<&T> {
        self.next
            .get(&element)
            .or_else(|| self.rendered.get(&element))
    }

    pub(super) fn get_mut(&mut self, element: GlobalElementId) -> Option<&mut T> {
        self.next
            .get_mut(&element)
            .or_else(|| self.rendered.get_mut(&element))
    }

    #[cfg(feature = "diagnostics")]
    pub(super) fn rendered_len(&self) -> usize {
        self.rendered.len()
    }

    #[cfg(feature = "diagnostics")]
    pub(super) fn next_len(&self) -> usize {
        self.next.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum KernelStateMembership {
    SelectableText(GlobalElementId),
    VirtualList(GlobalElementId),
    RetainedVirtualListHost(GlobalElementId),
    Scroll(GlobalElementId),
    Scrollbar(GlobalElementId),
}

impl KernelStateMembership {
    pub(super) const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::SelectableText(_)
            | Self::VirtualList(_)
            | Self::RetainedVirtualListHost(_)
            | Self::Scroll(_)
            | Self::Scrollbar(_) => true,
        }
    }

    pub(super) fn element(self) -> GlobalElementId {
        match self {
            Self::SelectableText(element) => element,
            Self::VirtualList(element) => element,
            Self::RetainedVirtualListHost(element) => element,
            Self::Scroll(element) => element,
            Self::Scrollbar(element) => element,
        }
    }
}
