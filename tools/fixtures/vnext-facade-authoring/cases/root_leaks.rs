use fret::authoring::ElementContext;
use fret::async_work::{DispatcherHandle as AsyncDispatcherHandle, FutureSpawnerHandle};
use fret::sources::{
    Source, SourceActivation, SourceCodec, SourceDescriptor, SourceReceiver, SubscriptionIngress,
    SubscriptionTicket,
};
use fret::extension::{DispatcherHandle, SendDriverPermit, TaskTicket};
use fret::{
    Element, ExtensionActivation, ExtensionActivationCx, ExtensionCommit, ExtensionManifest,
    ExtensionRegistrar, ExtensionTransaction, HandlerCx, HandlerId, HandlerRoute, WeakEntity,
    WindowUiRuntime,
};

fn main() {}
