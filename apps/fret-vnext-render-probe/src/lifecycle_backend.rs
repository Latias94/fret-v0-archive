//! Two native lifecycle targets share the first surface-compatible context and its loss latch.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::mpsc::Sender;

use anyhow::{Context, ensure};
use fret_render::{BorrowedSurfaceTarget, RenderBackendBootstrap, SurfaceMetrics};
use fret_render_wgpu::{WgpuBackend, WgpuBackendBootstrap, WgpuContext};

use crate::backend::{ObservedBackend, observe_bootstrap_completion};
use crate::report::{GpuCompletion, ProbeState};

pub(crate) struct LifecycleBootstrap {
    states: [Rc<RefCell<ProbeState>>; 2],
    completions: Sender<GpuCompletion>,
    diagnostics: bool,
    next_target: usize,
    /// Observation and intentional-destroy handle for the runner; never a reset/rebuild slot.
    pub(crate) context: Rc<RefCell<Option<WgpuContext>>>,
}

impl LifecycleBootstrap {
    pub(crate) fn new(
        states: [Rc<RefCell<ProbeState>>; 2],
        completions: Sender<GpuCompletion>,
        diagnostics: bool,
        context: Rc<RefCell<Option<WgpuContext>>>,
    ) -> Self {
        Self {
            states,
            completions,
            diagnostics,
            next_target: 0,
            context,
        }
    }
}

impl RenderBackendBootstrap for LifecycleBootstrap {
    type Backend = ObservedBackend;
    type Error = anyhow::Error;
    type Future = Pin<Box<dyn Future<Output = Result<ObservedBackend, Self::Error>>>>;

    fn begin(
        &mut self,
        target: &BorrowedSurfaceTarget<'_>,
        metrics: SurfaceMetrics,
    ) -> Result<Self::Future, Self::Error> {
        let index = self.next_target;
        ensure!(
            index < self.states.len(),
            "lifecycle bootstrap accepts only two target begins"
        );
        // Failed begins still consume their position; no retry can request a replacement Device.
        self.next_target += 1;
        let state = Rc::clone(&self.states[index]);
        let future: <WgpuBackendBootstrap as RenderBackendBootstrap>::Future = if index == 0 {
            let future = WgpuBackendBootstrap
                .begin(target, metrics)
                .inspect_err(|error| {
                    state
                        .borrow_mut()
                        .failure
                        .get_or_insert_with(|| format!("wgpu bootstrap start failed: {error:?}"));
                })?;
            let context = Rc::clone(&self.context);
            Box::pin(async move {
                let inner = future.await?;
                // Clone only the context, never A's prebound Surface. The existing helper below
                // retains its original async error/font/service observation behavior.
                *context.borrow_mut() = Some(inner.context().clone());
                Ok(inner)
            })
        } else {
            let shared = self.context.borrow().clone().context(
                "second lifecycle target requires the first surface-compatible bootstrap to complete",
            );
            let shared = shared.inspect_err(|error| {
                state
                    .borrow_mut()
                    .failure
                    .get_or_insert_with(|| error.to_string());
            })?;
            let first_frame_complete = self.states[0].borrow().all_frames_complete();
            if !first_frame_complete {
                let message = "second lifecycle target requires A's first GPU frame completion";
                state
                    .borrow_mut()
                    .failure
                    .get_or_insert_with(|| message.to_string());
                anyhow::bail!(message);
            }
            // Independent renderer construction happens only when this future is polled. It has
            // no prebound Surface: coordinator binding will borrow B's exact fresh target and
            // create its surface from the cloned context's original Instance/Adapter/Device.
            Box::pin(async move { Ok(WgpuBackend::from_context(shared)) })
        };
        let completions = self.completions.clone();
        let diagnostics = self.diagnostics;
        Ok(Box::pin(async move {
            let observed = observe_bootstrap_completion(
                future,
                state,
                completions,
                diagnostics,
                true,
                false,
                None,
            )
            .await?;
            Ok(if index == 1 {
                observed.require_shared_surface_compatibility()
            } else {
                observed
            })
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_render::{
        RenderBootstrapStartError, SurfaceRecoveryAction, SurfaceTargetOwner,
        begin_backend_bootstrap,
    };
    use std::sync::mpsc;

    #[test]
    fn failed_first_begin_cannot_fall_back_to_another_device_or_accept_a_third_target() {
        let states: [_; 2] = std::array::from_fn(|_| Rc::new(RefCell::new(ProbeState::default())));
        let (completions, _receiver) = mpsc::channel();
        let context = Rc::new(RefCell::new(None));
        let mut bootstrap =
            LifecycleBootstrap::new(states.clone(), completions, false, Rc::clone(&context));
        assert!(Rc::ptr_eq(&bootstrap.context, &context));
        assert!(bootstrap.context.borrow().is_none());
        for index in 0..3 {
            let mut owner = SurfaceTargetOwner::new_opaque(
                (),
                SurfaceMetrics::initial(320, 240),
                SurfaceRecoveryAction::NativeSupervisedRestart,
            );
            // Opaque targets have no window handle. A's real bootstrap rejects synchronously,
            // before creating an Instance, requesting an adapter, or issuing a GPU future.
            let error = match begin_backend_bootstrap(&mut owner, &mut bootstrap) {
                Err(RenderBootstrapStartError::Backend { error, .. }) => error,
                _ => panic!("each invalid begin must return an explicit backend error"),
            };
            match index {
                0 => {
                    assert!(states[0].borrow().failure.is_some());
                    assert!(states[1].borrow().failure.is_none());
                    assert!(matches!(
                        error.downcast_ref::<fret_render_wgpu::RenderError>(),
                        Some(fret_render_wgpu::RenderError::SurfaceTarget(
                            fret_render::SurfaceTargetError::HandleNotSupported
                        ))
                    ));
                }
                1 => {
                    assert!(
                        error
                            .to_string()
                            .contains("first surface-compatible bootstrap")
                    );
                    assert!(states[1].borrow().failure.is_some());
                }
                _ => assert!(error.to_string().contains("only two target begins")),
            }
            assert!(bootstrap.context.borrow().is_none());
        }
        assert_eq!(bootstrap.next_target, 2);
    }
}
