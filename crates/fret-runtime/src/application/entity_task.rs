use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use crate::census::CodeCarrierKind;
use crate::entity::{EntityError, EntityId, EntityUpdateAdmission};
use crate::execution::{DispatcherHandle, SendDriverPermit};
use crate::extension::ExtensionSessionBinding;
use crate::owner::CodeOrigin;
use crate::restart::RuntimeRestartReason;
use crate::task::{
    EntityTaskCompletionRoute, EntityTaskRegistration, TASK_COMPLETION_CAPACITY, Task, TaskError,
    TaskId, TaskStatus, TaskTicket,
};

use super::{Application, AsyncDispatchProgress, resume_first_panic};

pub(crate) struct PreparedExtensionTask {
    binding: ExtensionSessionBinding,
    prepared: PreparedManagedTask,
}

pub(crate) struct PreparedManagedTask {
    origin: CodeOrigin,
    label: &'static str,
    dispatcher: DispatcherHandle,
    driver_permit: SendDriverPermit,
}

impl PreparedExtensionTask {
    pub(crate) const fn local_key(&self) -> crate::extension::LocalContributionKey {
        self.binding.local_key
    }
}

pub(crate) struct RegisteredExtensionTask {
    pub(crate) task: Task,
    pub(crate) ticket: TaskTicket<()>,
    pub(crate) dispatcher: DispatcherHandle,
    pub(crate) driver_permit: SendDriverPermit,
}

impl Application {
    pub(crate) fn prepare_extension_task(
        &mut self,
        binding: ExtensionSessionBinding,
        label: &'static str,
    ) -> Result<PreparedExtensionTask, TaskError> {
        binding.entry.require(self)?;
        let prepared = self.prepare_managed_task_from_origin(binding.origin, label)?;

        // The executor reservation is an external admission boundary. Revalidate the exact root
        // activation binding after it before handing the linear preparation back to the caller.
        binding.entry.require(self)?;
        self.validate_origin_for_activation(binding.origin)?;
        Ok(PreparedExtensionTask { binding, prepared })
    }

    pub(crate) fn prepare_managed_task_from_origin(
        &mut self,
        origin: CodeOrigin,
        label: &'static str,
    ) -> Result<PreparedManagedTask, TaskError> {
        let (dispatcher, spawner) = self
            .execution_ports()
            .ok_or(TaskError::ExecutionUnavailable)?;
        let driver_permit = spawner
            .reserve_send()
            .map_err(|reason| TaskError::ExecutionRejected { reason })?;

        // Reserve external execution before any owner/code-bearing registration. The caller owns
        // the stronger root- or child-session proof and must revalidate it after this boundary.
        self.validate_origin_for_activation(origin)?;
        Ok(PreparedManagedTask {
            origin,
            label,
            dispatcher,
            driver_permit,
        })
    }

    pub(crate) fn register_prepared_extension_task(
        &mut self,
        prepared: PreparedExtensionTask,
    ) -> RegisteredExtensionTask {
        self.register_prepared_managed_task(prepared.prepared)
    }

    pub(crate) fn register_prepared_managed_task(
        &mut self,
        prepared: PreparedManagedTask,
    ) -> RegisteredExtensionTask {
        let PreparedManagedTask {
            origin,
            label,
            dispatcher,
            driver_permit,
        } = prepared;
        let carrier = self
            .inner
            .register_carrier(origin, CodeCarrierKind::AsyncWork, label);
        let (task, ticket) = self
            .inner
            .tasks
            .borrow_mut()
            .register_extension_session(origin, carrier, label);
        RegisteredExtensionTask {
            task,
            ticket,
            dispatcher,
            driver_permit,
        }
    }

    pub(crate) fn validate_extension_task_after_submission(
        &self,
        task: TaskId,
    ) -> Result<(), TaskError> {
        let (status, unexpected_session_exit) = {
            let tasks = self.inner.tasks.borrow();
            let record = tasks.get(task).ok_or(TaskError::Stale { task })?;
            (record.status(), record.unexpected_extension_session_exit())
        };
        if unexpected_session_exit {
            return Err(TaskError::DriverFailed { task });
        }
        if matches!(status, TaskStatus::Panicked | TaskStatus::Quarantined) {
            return Err(TaskError::Panicked { task });
        }
        Ok(())
    }

    pub(crate) fn reap_staged_managed_task(
        &mut self,
        task: TaskId,
        origin: CodeOrigin,
    ) -> Result<(), TaskError> {
        let record = self
            .inner
            .tasks
            .borrow_mut()
            .take_staged_extension_session_task(task, origin)?;
        let status = record.status();
        let outcome = self.inner.drop_task_record_deferred(record);
        let released = outcome.is_released();
        if let Some(panic) = outcome.into_panic() {
            let _ = crate::task::dispose_panic_payload(panic);
        }
        if !released {
            return Err(TaskError::Panicked { task });
        }
        match status {
            TaskStatus::Cancelled => Ok(()),
            TaskStatus::Panicked => Err(TaskError::Panicked { task }),
            TaskStatus::Aborted => Err(TaskError::DriverFailed { task }),
            _ => Err(TaskError::NotReady { task }),
        }
    }

    pub(crate) fn start_entity_task<V, O, Fut, C>(
        &mut self,
        entity: EntityId,
        execution_origin: CodeOrigin,
        label: &'static str,
        future: Fut,
        complete: C,
    ) -> Result<Task, TaskError>
    where
        V: 'static,
        O: Send + 'static,
        Fut: Future<Output = O> + Send + 'static,
        C: for<'a> FnOnce(&mut V, O, &mut crate::entity::UpdateCx<'a, V>) + 'static,
    {
        self.require_user_dispatch_open()?;
        let (dispatcher, spawner) = self
            .execution_ports()
            .ok_or(TaskError::ExecutionUnavailable)?;
        let completion_permit =
            self.inner
                .task_completions
                .reserve()
                .ok_or(TaskError::CompletionCapacity {
                    limit: TASK_COMPLETION_CAPACITY,
                })?;
        let execution_permit = spawner
            .reserve_send()
            .map_err(|reason| TaskError::ExecutionRejected { reason })?;

        // Reservation precedes every owner/code-bearing registration. Revalidate after the
        // external admission boundary before anything becomes runtime-reachable.
        self.require_user_dispatch_open()?;
        let target = self.bind_entity_work_target(entity, execution_origin)?;

        let carrier =
            self.inner
                .register_carrier(execution_origin, CodeCarrierKind::AsyncWork, label);
        let completion =
            EntityTaskCompletionRoute::new::<V, O, C>(target, execution_origin, complete);
        let (task, ticket) =
            self.inner
                .tasks
                .borrow_mut()
                .register_entity(EntityTaskRegistration {
                    carrier,
                    label,
                    completion,
                    completion_sender: self.inner.task_completions.sender(),
                    completion_permit,
                });
        let driver = ticket.into_send_driver(move |_cancellation| future, dispatcher, None);
        execution_permit.submit(driver);
        Ok(task)
    }

    pub(crate) fn start_local_entity_task<V, O, Fut, C>(
        &mut self,
        entity: EntityId,
        execution_origin: CodeOrigin,
        label: &'static str,
        future: Fut,
        complete: C,
    ) -> Result<Task, TaskError>
    where
        V: 'static,
        O: 'static,
        Fut: Future<Output = O> + 'static,
        C: for<'a> FnOnce(&mut V, O, &mut crate::entity::UpdateCx<'a, V>) + 'static,
    {
        self.require_user_dispatch_open()?;
        let (dispatcher, spawner) = self
            .execution_ports()
            .ok_or(TaskError::ExecutionUnavailable)?;
        let completion_permit =
            self.inner
                .task_completions
                .reserve()
                .ok_or(TaskError::CompletionCapacity {
                    limit: TASK_COMPLETION_CAPACITY,
                })?;
        let execution_permit = spawner
            .reserve_local()
            .map_err(|reason| TaskError::ExecutionRejected { reason })?;

        // Reservation precedes every owner/code-bearing registration. Revalidate after the
        // external admission boundary before anything becomes runtime-reachable.
        self.require_user_dispatch_open()?;
        let target = self.bind_entity_work_target(entity, execution_origin)?;

        let carrier =
            self.inner
                .register_carrier(execution_origin, CodeCarrierKind::AsyncWork, label);
        let completion =
            EntityTaskCompletionRoute::new::<V, O, C>(target, execution_origin, complete);
        let (task, ticket) =
            self.inner
                .tasks
                .borrow_mut()
                .register_entity(EntityTaskRegistration {
                    carrier,
                    label,
                    completion,
                    completion_sender: self.inner.task_completions.sender(),
                    completion_permit,
                });
        let driver = ticket.into_local_driver(move |_cancellation| future, dispatcher, None);
        execution_permit.submit(driver);
        Ok(task)
    }

    pub(super) fn dispatch_entity_task_completions(
        &mut self,
        limit: usize,
    ) -> AsyncDispatchProgress {
        if self.require_user_dispatch_open().is_err() {
            return AsyncDispatchProgress::default();
        }
        if self.inner.task_completions.take_accounting_failure() {
            self.inner
                .request_restart(RuntimeRestartReason::AsyncWorkAccounting {
                    owner: self.owner(),
                });
            return AsyncDispatchProgress::maintenance();
        }
        let batch = self.inner.task_completions.take_ready(limit);
        let progress = AsyncDispatchProgress::callbacks(batch.ready.len());
        for completion in batch.ready {
            let execution_origin = completion.origin();
            if self.validate_origin(execution_origin).is_err() {
                continue;
            }
            let target = match self
                .inner
                .tasks
                .borrow()
                .inspect_entity_completion(&completion)
            {
                Ok(target) => target,
                Err(TaskError::Stale { .. } | TaskError::Cancelled { .. }) => {
                    continue;
                }
                Err(TaskError::Panicked { task }) => {
                    self.inner
                        .request_restart(RuntimeRestartReason::TaskPanicked {
                            owner: execution_origin.owner(),
                            task,
                        });
                    break;
                }
                Err(_) => {
                    self.inner
                        .request_restart(RuntimeRestartReason::AsyncWorkAccounting {
                            owner: execution_origin.owner(),
                        });
                    break;
                }
            };
            match self
                .inner
                .entity_update_admission(target.entity(), target.origin())
            {
                EntityUpdateAdmission::Busy => {
                    self.inner
                        .task_completions
                        .defer(target.entity(), completion);
                    continue;
                }
                EntityUpdateAdmission::Gone => {
                    let discarded = self
                        .inner
                        .tasks
                        .borrow_mut()
                        .discard_entity_completion(&completion);
                    match discarded {
                        Ok(record) => {
                            let panic = self.inner.drop_task_record(record);
                            resume_first_panic(panic);
                        }
                        Err(TaskError::Stale { .. } | TaskError::Cancelled { .. }) => {}
                        Err(_) => {
                            self.inner
                                .request_restart(RuntimeRestartReason::AsyncWorkAccounting {
                                    owner: execution_origin.owner(),
                                });
                            break;
                        }
                    }
                    continue;
                }
                EntityUpdateAdmission::Ready => {}
            }
            let active = self.inner.register_static_code(
                execution_origin,
                CodeCarrierKind::ActiveExecution,
                "Entity Task completion dispatch",
            );
            let taken = self
                .inner
                .tasks
                .borrow_mut()
                .take_entity_completion(completion);
            let (output, route, record) = match taken {
                Ok(taken) => taken,
                Err(TaskError::Stale { .. } | TaskError::Cancelled { .. }) => {
                    drop(active);
                    continue;
                }
                Err(TaskError::Panicked { task }) => {
                    self.inner
                        .request_restart(RuntimeRestartReason::TaskPanicked {
                            owner: execution_origin.owner(),
                            task,
                        });
                    drop(active);
                    break;
                }
                Err(_) => {
                    self.inner
                        .request_restart(RuntimeRestartReason::AsyncWorkAccounting {
                            owner: execution_origin.owner(),
                        });
                    drop(active);
                    break;
                }
            };

            let task = record.id;
            let runtime = Rc::clone(self.inner.runtime());
            let reap_deferral = runtime.defer_owner_reaping();
            let result = catch_unwind(AssertUnwindSafe(|| route.dispatch(self, output)));
            match result {
                Ok(Ok(()))
                | Ok(Err(
                    EntityError::Runtime(_) | EntityError::Stale { .. } | EntityError::Owner(_),
                )) => {
                    let outcome = runtime.drop_task_record_deferred(record);
                    let cleanup_released = outcome.is_released();
                    let panic = outcome.into_panic();
                    drop(reap_deferral);
                    runtime.finish_compound_execution(active, cleanup_released, panic);
                }
                Ok(Err(_)) => {
                    runtime.request_restart(RuntimeRestartReason::AsyncWorkAccounting {
                        owner: execution_origin.owner(),
                    });
                    let outcome = runtime.drop_task_record_deferred(record);
                    let cleanup_released = outcome.is_released();
                    let panic = outcome.into_panic();
                    drop(reap_deferral);
                    runtime.finish_compound_execution(active, cleanup_released, panic);
                    break;
                }
                Err(panic) => {
                    runtime.request_restart(RuntimeRestartReason::TaskDispatchPanicked {
                        owner: execution_origin.owner(),
                        task,
                    });
                    // The callback may have moved output into restored Entity state or its panic
                    // payload. Keep a permanent census blocker until supervised restart.
                    std::mem::forget(record);
                    drop(reap_deferral);
                    runtime.finish_compound_execution(active, false, Some(panic));
                    unreachable!("a captured Entity-Task callback panic must resume");
                }
            }
        }
        progress
    }
}
