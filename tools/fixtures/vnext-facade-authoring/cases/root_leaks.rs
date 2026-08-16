use fret::authoring::ElementContext;
use fret::async_work::{DispatcherHandle as AsyncDispatcherHandle, FutureSpawnerHandle};
use fret::sources::{
    Source, SourceActivation, SourceCodec, SourceDescriptor, SourceReceiver, SubscriptionIngress,
    SubscriptionTicket,
};
use fret::extension::{
    ApplicationLifecycle, DispatcherHandle, ExtensionTransaction as FocusedExtensionTransaction,
    RuntimeRestartReason, ScopeFactoryCx, ScopeFactoryId, ScopeFactorySelector, ScopeId,
    SendDriverPermit, TaskTicket,
};
use fret::extension::point::DecodedExtensionPoint;
use fret::{
    ApplicationLifecycle as RootApplicationLifecycle, Change, Controller, Element,
    ExtensionActivation,
    ExtensionActivationCx, ExtensionCommit, ExtensionManifest, ExtensionRegistrar,
    ExtensionTransaction, HandlerCx, HandlerId, HandlerRoute, InstallOutcome, InvalidOperation,
    LifecycleExtensionOperationOutcome, Operation, PollOutcome, RecoveryRequired, Rejection,
    ReplaceOutcome, RuntimeRestartReason as RootRuntimeRestartReason, UninstallOutcome, WeakEntity,
    WindowUiRuntime,
};

fn main() {}
