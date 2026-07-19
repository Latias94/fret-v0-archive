//! Native Window event sources exposed to placement-local View subscriptions.

mod focus;

pub use focus::{FocusDispatchReport, FocusSource, FocusSourceGeneration, FocusSourceHub};
