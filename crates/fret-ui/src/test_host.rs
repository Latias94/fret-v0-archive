use std::ops::{Deref, DerefMut};

use fret_runtime::{Application, Effect};

/// Test-only convenience wrapper around the production application owner.
///
/// Tests exercise the same portable services as production. The wrapper only preserves the
/// historical helper that drains effects as a plain vector.
#[derive(Default)]
pub(crate) struct TestHost(Application);

#[allow(dead_code)]
impl TestHost {
    pub(crate) fn new() -> Self {
        Self(Application::new())
    }

    pub(crate) fn take_effects(&mut self) -> Vec<Effect> {
        self.0.flush_effects()
    }
}

impl Deref for TestHost {
    type Target = Application;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for TestHost {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
