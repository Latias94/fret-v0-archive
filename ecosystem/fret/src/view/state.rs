use std::any::Any;
use std::hash::Hash;

use super::{AppUi, LocalState, WatchedState};

/// Grouped LocalState-first helpers for the default app authoring surface.
#[doc(hidden)]
pub struct AppUiState<'view, 'cx, 'a> {
    pub(super) cx: &'view mut AppUi<'cx, 'a>,
}

impl<'view, 'cx, 'a> AppUiState<'view, 'cx, 'a> {
    #[track_caller]
    pub fn local<T>(self) -> LocalState<T>
    where
        T: Any + Default,
    {
        self.cx.local_with(T::default)
    }

    #[track_caller]
    pub fn local_keyed<K: Hash, T>(self, key: K) -> LocalState<T>
    where
        T: Any + Default,
    {
        self.cx.keyed(key, |cx| cx.local_with(T::default))
    }

    #[track_caller]
    pub fn local_init<T>(self, init: impl FnOnce() -> T) -> LocalState<T>
    where
        T: Any,
    {
        self.cx.local_with(init)
    }

    pub fn watch<T: Any>(self, local: &'view LocalState<T>) -> WatchedState<'view, 'view, 'a, T> {
        self.cx.watch_local(local)
    }
}
