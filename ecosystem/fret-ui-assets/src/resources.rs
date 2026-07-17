use std::cell::RefCell;
use std::rc::Rc;

use fret_runtime::Application;
use fret_runtime::resource::{Resource, ResourceError};

pub(crate) type AppResourceCell<T> = Rc<RefCell<T>>;

pub(crate) fn app_resource_cell<T: Default + 'static>(
    app: &mut Application,
    resource: Resource<AppResourceCell<T>>,
) -> Result<AppResourceCell<T>, ResourceError> {
    let scope = app.app_scope();
    if let Some(cell) = app.read_optional_resource(scope, resource, Rc::clone)? {
        return Ok(cell);
    }

    let cell = Rc::new(RefCell::new(T::default()));
    app.provide_resource(scope, resource, Rc::clone(&cell))
        .map(|_slot| cell)
        .map_err(|rejected| rejected.into_parts().0)
}
