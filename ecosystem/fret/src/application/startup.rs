//! Shared application specification intake before any initial Window target is created.

use std::mem;

use fret_runtime::lifecycle::{
    ApplicationLifecycle, ApplicationLifecycleBootstrap, ApplicationLifecycleFinalExit,
    ApplicationLifecyclePort, LifecycleApplicationStartupError, LifecycleApplicationStartupOutcome,
};

use super::{
    InitialWindowSpecError, InitialWindows, InitialWindowsAdapter, Spec, StartupCx, WindowKey,
};
use crate::Extension;

pub(crate) struct Prepared<P: ApplicationLifecyclePort, W: InitialWindows> {
    pub(crate) lifecycle: ApplicationLifecycle<P>,
    pub(crate) windows: W,
    pub(crate) keys: Vec<WindowKey>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StartError {
    EmptyWindowKey {
        member: usize,
    },
    DuplicateWindowKey {
        key: WindowKey,
        first_member: usize,
        duplicate_member: usize,
    },
    ExtensionRejected,
    ExtensionRecoveryRequired,
    ApplicationResourceRejected,
    ApplicationResourceRecoveryRequired,
    UiAuthorityRejected,
    RootFactoryPanicked,
}

pub(crate) enum Failure<P: ApplicationLifecyclePort, F, W: InitialWindows> {
    RejectedSpec {
        spec: Spec<F>,
        error: StartError,
        exit: ApplicationLifecycleFinalExit<P>,
    },
    RejectedWindows {
        windows: W,
        error: StartError,
        exit: ApplicationLifecycleFinalExit<P>,
    },
    RecoveryRequired {
        spec: Option<Box<Spec<F>>>,
        factory: Option<F>,
        extensions: Vec<Extension>,
        windows: W::Recovery,
        error: StartError,
        exit: ApplicationLifecycleFinalExit<P>,
    },
}

pub(crate) fn prepare<P, F, W>(
    spec: Spec<F>,
    mut bootstrap: ApplicationLifecycleBootstrap<P>,
) -> Result<Prepared<P, W>, Box<Failure<P, F, W>>>
where
    P: ApplicationLifecyclePort,
    F: FnOnce(&mut StartupCx<'_>) -> W,
    W: InitialWindows
        + InitialWindowsAdapter<Windows = W, Recovery = <W as InitialWindows>::Recovery>,
{
    let (resources, extensions, factory) = spec.into_parts();
    match bootstrap.install_application_resources_and_extensions(resources, extensions) {
        LifecycleApplicationStartupOutcome::Rejected {
            resources,
            extensions,
            error,
        } => {
            let error = match error {
                LifecycleApplicationStartupError::Resource(_) => {
                    StartError::ApplicationResourceRejected
                }
                LifecycleApplicationStartupError::Extension(_) => StartError::ExtensionRejected,
                LifecycleApplicationStartupError::ResourcePanic => {
                    StartError::ApplicationResourceRecoveryRequired
                }
                LifecycleApplicationStartupError::ExtensionPanic => {
                    StartError::ExtensionRecoveryRequired
                }
            };
            let spec = Spec::from_parts(resources, extensions, factory);
            let exit = bootstrap.begin_cancelled_final_exit();
            return Err(Box::new(Failure::RejectedSpec { spec, error, exit }));
        }
        LifecycleApplicationStartupOutcome::Installed { .. } => {}
        LifecycleApplicationStartupOutcome::RecoveryRequired {
            resources,
            extensions,
            error,
        } => {
            let error = match error {
                LifecycleApplicationStartupError::Resource(_)
                | LifecycleApplicationStartupError::ResourcePanic => {
                    StartError::ApplicationResourceRecoveryRequired
                }
                LifecycleApplicationStartupError::Extension(_)
                | LifecycleApplicationStartupError::ExtensionPanic => {
                    StartError::ExtensionRecoveryRequired
                }
            };
            let (spec, factory, extensions) = match resources {
                Some(resources) => (
                    Some(Box::new(Spec::from_parts(resources, extensions, factory))),
                    None,
                    Vec::new(),
                ),
                None => (None, Some(factory), extensions),
            };
            let exit = match bootstrap.begin_final_exit() {
                Ok(exit) => exit,
                Err(rejected) => rejected.into_bootstrap().begin_cancelled_final_exit(),
            };
            return Err(Box::new(Failure::RecoveryRequired {
                spec,
                factory,
                extensions,
                windows: <W as InitialWindowsAdapter>::empty_recovery(),
                error,
                exit,
            }));
        }
    }

    let lifecycle = match bootstrap.attach_ui() {
        Ok(lifecycle) => lifecycle,
        Err(failure) => {
            let (bootstrap, _) = failure.into_parts();
            let exit = bootstrap.begin_cancelled_final_exit();
            return Err(Box::new(Failure::RecoveryRequired {
                spec: None,
                factory: Some(factory),
                extensions: Vec::new(),
                windows: <W as InitialWindowsAdapter>::empty_recovery(),
                error: StartError::UiAuthorityRejected,
                exit,
            }));
        }
    };

    let windows = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut context = StartupCx::new();
        factory(&mut context)
    })) {
        Ok(windows) => windows,
        Err(payload) => {
            mem::forget(payload);
            let exit = lifecycle.begin_final_exit();
            return Err(Box::new(Failure::RecoveryRequired {
                spec: None,
                factory: None,
                extensions: Vec::new(),
                windows: <W as InitialWindowsAdapter>::empty_recovery(),
                error: StartError::RootFactoryPanicked,
                exit,
            }));
        }
    };

    let keys = match windows.validate() {
        Ok(keys) => keys,
        Err(error) => {
            let error = match error {
                InitialWindowSpecError::EmptyKey { member } => {
                    StartError::EmptyWindowKey { member }
                }
                InitialWindowSpecError::DuplicateKey {
                    key,
                    first_member,
                    duplicate_member,
                } => StartError::DuplicateWindowKey {
                    key,
                    first_member,
                    duplicate_member,
                },
            };
            let exit = lifecycle.begin_final_exit();
            return Err(Box::new(Failure::RejectedWindows {
                windows,
                error,
                exit,
            }));
        }
    };

    Ok(Prepared {
        lifecycle,
        windows,
        keys,
    })
}
