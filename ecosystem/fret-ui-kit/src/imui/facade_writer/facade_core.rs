use super::*;

mod disabled_scope;
mod identity;

/// A minimal `UiWriter` implementation used by facade container helpers (e.g. floating windows).
///
/// This mirrors the `fret-imui::ImUi` pattern without depending on the `fret-imui` crate.
pub struct ImUiFacade<'cx, 'a, H> {
    pub(in crate::imui) cx: &'cx mut ElementContext<'a>,
    pub(in crate::imui) out: &'cx mut Vec<AnyElement>,
    pub(in crate::imui) build_focus: Option<Rc<Cell<Option<GlobalElementId>>>>,
    _host: std::marker::PhantomData<fn() -> H>,
}

impl<'cx, 'a, H> ImUiFacade<'cx, 'a, H> {
    pub(in crate::imui) fn new(
        cx: &'cx mut ElementContext<'a>,
        out: &'cx mut Vec<AnyElement>,
        build_focus: Option<Rc<Cell<Option<GlobalElementId>>>>,
    ) -> Self {
        Self {
            cx,
            out,
            build_focus,
            _host: std::marker::PhantomData,
        }
    }

    pub(super) fn record_focusable(&mut self, id: Option<GlobalElementId>, enabled: bool) {
        if !enabled {
            return;
        }
        let Some(id) = id else {
            return;
        };
        let Some(st) = self.build_focus.as_ref() else {
            return;
        };
        if st.get().is_none() {
            st.set(Some(id));
        }
    }

    pub fn cx_mut(&mut self) -> &mut ElementContext<'a> {
        self.cx
    }

    pub fn add(&mut self, element: AnyElement) {
        self.out.push(element);
    }
}

impl<'cx, 'a, H> UiWriter<H> for ImUiFacade<'cx, 'a, H> {
    fn with_cx_mut<R>(&mut self, f: impl FnOnce(&mut ElementContext<'_>) -> R) -> R {
        f(self.cx)
    }

    fn add(&mut self, element: AnyElement) {
        self.out.push(element);
    }
}
