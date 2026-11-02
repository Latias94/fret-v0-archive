//! Production dispatcher aliases for the managed native validation probe.

pub(crate) use fret_executor::TokioDispatcher as ProbeDispatcher;
#[cfg(feature = "managed-validation-native")]
pub(crate) use fret_executor::TokioMainDrain as MainDrain;
