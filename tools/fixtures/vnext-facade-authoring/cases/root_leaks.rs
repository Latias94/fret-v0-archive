use fret::async_work::{DispatcherHandle as AsyncDispatcherHandle, FutureSpawnerHandle};
use fret::authoring::ElementContext;
use fret::commands::install_command_default_keybindings_into_keymap;
use fret::extension::point::DecodedExtensionPoint;
use fret::extension::{
    ApplicationLifecycle, DispatcherHandle, ExtensionDependency as FocusedExtensionDependency,
    ExtensionTransaction as FocusedExtensionTransaction,
    ExtensionVersionReq as FocusedExtensionVersionReq, RuntimeRestartReason, ScopeFactoryCx,
    ScopeFactoryId, ScopeFactorySelector, ScopeId, SendDriverPermit, TaskTicket,
};
use fret::resource::ResourceMigrationRegistry;
use fret::resource::SealedResourceMigrationBatch;
use fret::resource::TypedResourceMigrationCodec;
use fret::sources::{
    Source, SourceActivation, SourceCodec, SourceDescriptor, SourceReceiver, SubscriptionIngress,
    SubscriptionTicket,
};
use fret::{
    ApplicationLifecycle as RootApplicationLifecycle, Change, Controller, Element,
    ExtensionActivation, ExtensionActivationCx, ExtensionCommit, ExtensionDependency,
    ExtensionManifest, ExtensionRegistrar, ExtensionTransaction, ExtensionVersionReq, HandlerCx,
    HandlerId, HandlerRoute, InstallOutcome, InvalidOperation, LifecycleExtensionOperationOutcome,
    Operation, PollOutcome, RecoveryRequired, Rejection, ReplaceOutcome, ResourceCodecError,
    ResourceMigration, RuntimeRestartReason as RootRuntimeRestartReason, UninstallOutcome,
    WeakEntity, WindowUiRuntime,
};

fn main() {}
