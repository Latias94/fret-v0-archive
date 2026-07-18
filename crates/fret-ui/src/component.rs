use std::marker::PhantomData;
use std::rc::Rc;

use fret_runtime::resource::Resource;

use crate::authoring::{AuthoringError, Element, ElementLoweringCx, ElementOutput, IntoElement};
use crate::view::ViewRenderCore;

/// Capability-scoped context for identity-free stateless components.
///
/// Resource reads aggregate into the enclosing View placement attempt. A component outside a View
/// may still compose elements, but it cannot manufacture an observation identity.
pub struct ComponentCx<'a> {
    core: Option<&'a mut ViewRenderCore>,
    _main_thread: PhantomData<Rc<()>>,
}

impl<'a> ComponentCx<'a> {
    pub(crate) fn new(core: Option<&'a mut ViewRenderCore>) -> Self {
        Self {
            core,
            _main_thread: PhantomData,
        }
    }

    fn core(&mut self) -> Result<&mut ViewRenderCore, AuthoringError> {
        self.core
            .as_deref_mut()
            .ok_or(AuthoringError::ComponentOutsideView)
    }

    pub fn read_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<R, AuthoringError> {
        self.core()?.read_resource(resource, read)
    }

    pub fn read_optional_resource<T: 'static, R>(
        &mut self,
        resource: Resource<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Result<Option<R>, AuthoringError> {
        self.core()?.read_optional_resource(resource, read)
    }
}

/// Stateless component authoring contract.
pub trait RenderOnce: Sized + 'static {
    fn render_once(self, cx: &mut ComponentCx<'_>) -> impl IntoElement + use<Self>;
}

/// Typed carrier consumed during the current lowering attempt.
#[doc(hidden)]
pub struct RenderOnceElement<T>(T);

impl<T> IntoElement for T
where
    T: RenderOnce,
{
    type Element = RenderOnceElement<T>;

    fn into_element(self) -> Self::Element {
        RenderOnceElement(self)
    }
}

impl<T> Element for RenderOnceElement<T>
where
    T: RenderOnce,
{
    fn lower(self, cx: &mut ElementLoweringCx<'_, '_, '_>, output: &mut ElementOutput<'_>) {
        cx.lower_render_once(self.0, output);
    }
}
