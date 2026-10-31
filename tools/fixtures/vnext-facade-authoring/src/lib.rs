use fret::application::{self, WindowKey};
use fret::authoring::{
    ActionFailure, ActivateOutcome, AuthoringError, EitherElement, ElementKey, Fragment,
    ParentElement,
};
use fret::extension::{
    Controller, ExtensionId, InstallOutcome, LocalContributionKey, Operation, OperationKind,
    PollOutcome, RecoveryRequired, RejectedChange, ReplaceOutcome, ReplacementPolicy,
    UninstallOutcome, Version, VersionRequirement, handler, point, scoped_resource,
    scoped_subscription, scoped_task, subscription, task,
};
use fret::resource::{CodecError, Migration, Mutation, ResourceId, ResourceSchema, ResourceScopes};
use fret::sources::{ByteChannelSender, byte_channel};
use fret::testing::{
    TestApp, TestExitOutcome, TestFrameOutcome, TestPollOutcome, TestWindowCloseOutcome,
};
use fret::{
    ComponentCx, Entity, Extension, ExtensionPoint, IntoElement, RenderOnce, Resource,
    Subscription, Task, UpdateCx, View, ViewCx,
};

pub struct ExampleView;

impl View for ExampleView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        "view"
    }
}

pub struct ChildView {
    label: &'static str,
}

impl View for ChildView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        self.label
    }
}

pub struct ParentView {
    pub first: Entity<ChildView>,
    pub second: Entity<ChildView>,
}

impl View for ParentView {
    fn render(&self, _cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        Fragment::new()
            .child(self.first.clone())
            .child(self.second.clone())
    }
}

pub struct ResourceView {
    resource: Resource<String>,
}

pub struct ExtensionPointView;

impl View for ExtensionPointView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        cx.observe_extension_point(FIXTURE_POINT, |entries| {
            entries
                .first()
                .map(|entry| entry.value().clone())
                .unwrap_or_else(|| "empty point".to_owned())
        })
    }
}

impl View for ResourceView {
    fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
        let label = cx.read_resource(self.resource, Clone::clone)?;
        Ok(label)
    }
}

#[allow(dead_code)]
fn facade_update_context_mutates_the_admitted_scoped_resource(
    cx: &mut UpdateCx<'_, ResourceView>,
) -> Result<(), ActionFailure> {
    cx.update_resource(FIXTURE_RUNTIME_WINDOW_RESOURCE, |value| {
        *value = value.saturating_add(1);
    })
    .map_err(ActionFailure::from_resource_error)
}

#[allow(dead_code)]
fn facade_update_context_invokes_a_provider_defined_scoped_mutation(
    cx: &mut UpdateCx<'_, ResourceView>,
) -> Result<(), ActionFailure> {
    cx.mutate_resource(FIXTURE_WINDOW_MUTATION)
        .map_err(ActionFailure::from_resource_mutation_error)
}

pub struct Badge;

impl RenderOnce for Badge {
    fn render_once(self, _cx: &mut ComponentCx<'_>) -> impl IntoElement + use<> {
        "badge"
    }
}

#[allow(dead_code)]
fn facade_application_spec_uses_one_root_factory_and_a_flat_tuple() {
    let _spec = application::new(|cx| {
        (
            cx.window(WindowKey::new("main"), ExampleView)
                .title("Fret")
                .resource(FIXTURE_RUNTIME_WINDOW_RESOURCE, 0),
            cx.window(WindowKey::new("extensions"), ExtensionPointView),
        )
    })
    .resource(FIXTURE_RUNTIME_APP_RESOURCE, "runtime app".to_owned())
    .extension(migrating_extension_definition());
}

#[allow(dead_code)]
fn facade_application_spec_supports_one_window() {
    let _spec = application::new(|cx| cx.window(WindowKey::new("main"), ExampleView).title("Fret"));
}

#[allow(dead_code)]
fn facade_application_spec_supports_an_extension_owned_startup_window() {
    let mut builder = Extension::builder(
        ExtensionId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0014),
        "facade-extension-startup-window",
        Version::new(1, 0, 0),
    )
    .expect("the facade fixture uses a valid Extension identity");
    let extension = builder
        .finish()
        .expect("the empty Extension has no activation recipes");
    let owner = extension.startup_window_owner();
    let _spec = application::new(move |cx| {
        cx.extension_window(owner, WindowKey::new("extension"), ExampleView)
    })
    .extension(extension);
}

#[allow(dead_code)]
fn facade_application_spec_supports_the_frozen_eight_window_arity() {
    let _spec = application::new(|cx| {
        (
            cx.window(WindowKey::new("one"), ExampleView),
            cx.window(WindowKey::new("two"), ExampleView),
            cx.window(WindowKey::new("three"), ExampleView),
            cx.window(WindowKey::new("four"), ExampleView),
            cx.window(WindowKey::new("five"), ExampleView),
            cx.window(WindowKey::new("six"), ExampleView),
            cx.window(WindowKey::new("seven"), ExampleView),
            cx.window(WindowKey::new("eight"), ExampleView),
        )
    });
}

#[allow(dead_code)]
fn facade_test_app_consumes_the_same_application_spec() {
    let spec = application::new(|cx| {
        (
            cx.window(
                WindowKey::new("main"),
                ResourceView {
                    resource: FIXTURE_RUNTIME_APP_RESOURCE,
                },
            )
            .title("Fret"),
            cx.window(WindowKey::new("extensions"), ExtensionPointView),
        )
    })
    .resource(FIXTURE_RUNTIME_APP_RESOURCE, "runtime app".to_owned());
    let mut app = match TestApp::start(spec) {
        Ok(app) => app,
        Err(_) => return,
    };
    let _ = app.poll() == TestPollOutcome::Idle;
    let _: TestFrameOutcome = app.frame();
    let main = app
        .window(WindowKey::new("main"))
        .expect("the initial Window is available by its stable author key");
    let _: fret::testing::TestPressOutcome = app.press_at(main, 8.0, 8.0);
    let _: Vec<fret::CommandId> = app.take_commands(main);
    let _: Option<std::sync::Arc<str>> = app.focused_test_id(main);
    let _: Vec<std::sync::Arc<str>> = app.published_test_ids(main);
    let close = app.close_window(main);
    if matches!(close, TestWindowCloseOutcome::Pending) {
        let _ = app.poll_window_close(main);
    }
    let mut exit = app.begin_final_exit();
    let _ = matches!(exit.poll(), TestExitOutcome::Pending { .. });
}

#[allow(dead_code)]
type RuntimeVocabulary<'a> = (
    Entity<ExampleView>,
    Extension,
    ExtensionPoint<&'static str>,
    Resource<String>,
    Subscription,
    Task,
    UpdateCx<'a, ExampleView>,
);

#[allow(dead_code)]
fn entity_view_is_direct_element(entity: Entity<ExampleView>) -> impl IntoElement {
    entity
}

#[allow(dead_code)]
fn facade_only_composition(entity: Entity<ExampleView>) -> impl IntoElement {
    let branch: EitherElement<&'static str, &'static str> = EitherElement::left("conditional leaf");
    Fragment::new()
        .child(entity)
        .child(Badge)
        .children(("fixed one", "fixed two"))
        .keyed_child(
            ElementKey::from_stable_bytes("fixture.facade", b"footer"),
            "fragment leaf",
        )
        .optional_child(Some("optional leaf"))
        .child(branch)
}

#[allow(dead_code)]
fn authoring_error_is_nameable(result: Result<(), AuthoringError>) -> bool {
    match result {
        Ok(()) => false,
        Err(AuthoringError::ComponentOutsideView) => true,
        Err(_) => false,
    }
}

#[allow(dead_code)]
fn typed_activation_outcome_is_available_from_the_focused_facade_support()
-> Result<ActivateOutcome, ActionFailure> {
    Ok(ActivateOutcome::dispatch("fixture.facade-action").focus_self())
}

const FIXTURE_EXTENSION: ExtensionId =
    ExtensionId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0001);
const FIXTURE_REQUIRED_EXTENSION: ExtensionId =
    ExtensionId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0101);
const FIXTURE_OPTIONAL_EXTENSION: ExtensionId =
    ExtensionId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0102);
const FIXTURE_MIGRATION_EXTENSION: ExtensionId =
    ExtensionId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0103);
const FIXTURE_SUBSCRIPTION: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0002);
const FIXTURE_RESOURCE_KEY: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0003);
const FIXTURE_MIGRATION_RESOURCE_KEY: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0104);
const FIXTURE_TASK: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0005);
const FIXTURE_HANDLER: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0006);
const FIXTURE_WORKSPACE_RESOURCE_KEY: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_000a);
const FIXTURE_WINDOW_RESOURCE_KEY: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_000b);
const FIXTURE_WINDOW_MUTATION: Mutation<usize> = Mutation::new(
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0014),
    FIXTURE_WINDOW_RESOURCE_KEY,
    FIXTURE_WINDOW_RESOURCE,
);
const FIXTURE_WORKSPACE_TASK: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_000e);
const FIXTURE_WINDOW_TASK: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_000f);
const FIXTURE_WORKSPACE_SUBSCRIPTION: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0010);
const FIXTURE_WINDOW_SUBSCRIPTION: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0011);
const FIXTURE_POINT_OWNER: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0007);
const FIXTURE_POINT_ENTRY: LocalContributionKey =
    LocalContributionKey::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0008);
const FIXTURE_RESOURCE: Resource<String> = Resource::transient(
    ResourceId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0004),
    "facade-managed-resource",
    ResourceScopes::APP,
)
.provided_by_extension(FIXTURE_EXTENSION);
const FIXTURE_MIGRATION_RESOURCE: Resource<String> = Resource::snapshot_bytes(
    ResourceId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0105),
    "facade-managed-migratable-resource",
    2,
    ResourceScopes::APP,
)
.provided_by_extension(FIXTURE_MIGRATION_EXTENSION);
const FIXTURE_WORKSPACE_RESOURCE: Resource<String> = Resource::transient(
    ResourceId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_000c),
    "facade-managed-workspace-resource",
    ResourceScopes::WORKSPACE,
)
.provided_by_extension(FIXTURE_EXTENSION);
const FIXTURE_WINDOW_RESOURCE: Resource<usize> = Resource::transient(
    ResourceId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_000d),
    "facade-managed-window-resource",
    ResourceScopes::WINDOW,
)
.provided_by_extension(FIXTURE_EXTENSION);
const FIXTURE_RUNTIME_WINDOW_RESOURCE: Resource<usize> = Resource::transient(
    ResourceId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0012),
    "facade-runtime-window-resource",
    ResourceScopes::WINDOW,
);
const FIXTURE_RUNTIME_APP_RESOURCE: Resource<String> = Resource::transient(
    ResourceId::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0013),
    "facade-runtime-app-resource",
    ResourceScopes::APP,
);
const FIXTURE_POINT: ExtensionPoint<String> = ExtensionPoint::new(
    point::Id::from_u128(0x8a11_0000_0000_0000_0000_0000_0000_0009),
    "facade-managed-point",
    1,
    ResourceScopes::APP,
    point::Cardinality::Multiple,
);

pub fn managed_extension_definition(
    observed: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> (Extension, ByteChannelSender) {
    let mut builder = Extension::builder(
        FIXTURE_EXTENSION,
        "facade-managed-extension",
        Version::new(1, 0, 0),
    )
    .expect("the facade fixture uses a valid Extension identity");
    builder
        .replacement_policy(ReplacementPolicy::Reset)
        .expect("the facade fixture explicitly selects its in-process replacement disposition");
    builder
        .required_dependency_version(
            FIXTURE_REQUIRED_EXTENSION,
            VersionRequirement::Compatible(Version::new(2, 1, 0)),
        )
        .expect("the facade fixture declares one required compatible dependency");
    builder
        .optional_dependency(FIXTURE_OPTIONAL_EXTENSION)
        .expect("the facade fixture declares one optional dependency");
    builder
        .provide_app_resource(FIXTURE_RESOURCE_KEY, FIXTURE_RESOURCE, "ready".to_owned())
        .expect("the facade fixture Resource names the exact Extension provider");
    builder
        .each_workspace_resource(FIXTURE_WORKSPACE_RESOURCE_KEY, FIXTURE_WORKSPACE_RESOURCE)
        .expect("the facade fixture declares one fresh Resource per Workspace")
        .bind(scoped_resource::provide(|| Ok("workspace".to_owned())))
        .expect("the Workspace Resource recipe belongs to its declared slot");
    builder
        .each_window_resource(FIXTURE_WINDOW_RESOURCE_KEY, FIXTURE_WINDOW_RESOURCE)
        .expect("the facade fixture declares one fresh Resource per Window")
        .bind(scoped_resource::provide(|| Ok(0)))
        .expect("the Window Resource recipe belongs to its declared slot");
    builder
        .resource_mutation(FIXTURE_WINDOW_MUTATION)
        .expect("the facade fixture declares one provider-defined Window mutation")
        .bind(scoped_resource::replace(|value: &usize| {
            Ok(value.saturating_add(1))
        }))
        .expect("the Window mutation recipe belongs to its declared slot");
    builder
        .each_workspace_task(FIXTURE_WORKSPACE_TASK)
        .expect("the facade fixture declares one runtime-owned Task per Workspace")
        .bind(scoped_task::run("facade Workspace Task", || {
            Ok(|_cancellation| async move {})
        }))
        .expect("the Workspace Task recipe belongs to its declared slot");
    builder
        .each_window_task(FIXTURE_WINDOW_TASK)
        .expect("the facade fixture declares one runtime-owned Task per Window")
        .bind(scoped_task::run("facade Window Task", || {
            Ok(|_cancellation| async move {})
        }))
        .expect("the Window Task recipe belongs to its declared slot");
    builder
        .each_workspace_subscription(FIXTURE_WORKSPACE_SUBSCRIPTION)
        .expect("the facade fixture declares one runtime-owned Subscription per Workspace")
        .bind(scoped_subscription::listen(
            "facade Workspace Subscription",
            || {
                let (_sender, source) = byte_channel();
                Ok((source, |_event| Ok(())))
            },
        ))
        .expect("the Workspace Subscription recipe belongs to its declared slot");
    builder
        .each_window_subscription(FIXTURE_WINDOW_SUBSCRIPTION)
        .expect("the facade fixture declares one runtime-owned Subscription per Window")
        .bind(scoped_subscription::listen(
            "facade Window Subscription",
            || {
                let (_sender, source) = byte_channel();
                Ok((source, |_event| Ok(())))
            },
        ))
        .expect("the Window Subscription recipe belongs to its declared slot");
    builder
        .extension_point(FIXTURE_POINT_OWNER, FIXTURE_POINT)
        .expect("the facade fixture declares one typed ExtensionPoint");
    builder
        .contribute_app(
            FIXTURE_POINT_ENTRY,
            FIXTURE_POINT,
            0,
            point::ContributionMode::Multiple,
            &"panel".to_owned(),
        )
        .expect("the facade fixture contributes one code-free App-scoped point value");
    let events = builder
        .subscription(FIXTURE_SUBSCRIPTION)
        .expect("the facade fixture declares one unique Subscription slot");
    let (sender, source) = byte_channel();
    events
        .bind(subscription::listen(
            "facade managed source",
            source,
            move |_, cx| {
                cx.update_resource(FIXTURE_RESOURCE, |state| state.push('!'))?;
                observed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            },
        ))
        .expect("the declared slot belongs to this open builder");
    builder
        .task(FIXTURE_TASK)
        .expect("the facade fixture declares one unique Task slot")
        .bind(task::run(
            "facade managed startup Task",
            |_cancellation| async move {},
        ))
        .expect("the Task slot belongs to this open builder");
    builder
        .handler(FIXTURE_HANDLER, handler::command())
        .expect("the facade fixture declares one code-free Handler slot")
        .bind(handler::handle(|cx| {
            cx.update_resource(FIXTURE_RESOURCE, |state| state.push('?'))?;
            Ok(())
        }))
        .expect("the Handler slot belongs to this open builder");
    let extension = builder
        .finish()
        .expect("every executable declaration has one activation recipe");
    (extension, sender)
}

#[allow(dead_code)]
pub fn migrating_extension_definition() -> Extension {
    let mut builder = Extension::builder(
        FIXTURE_MIGRATION_EXTENSION,
        "facade-managed-migrating-extension",
        Version::new(2, 0, 0),
    )
    .expect("the migration fixture uses a valid Extension identity");
    builder
        .replacement_policy(ReplacementPolicy::Migrate)
        .expect("the migration fixture explicitly selects typed migration");
    builder
        .provide_migratable_app_resource(
            FIXTURE_MIGRATION_RESOURCE_KEY,
            FIXTURE_MIGRATION_RESOURCE,
            "new default".to_owned(),
            Migration::new(
                [ResourceSchema::new("facade-managed-migratable-resource", 1)],
                |value: &String| Ok(value.as_bytes().to_vec()),
                |_, payload| {
                    String::from_utf8(payload.to_vec())
                        .map_err(|_| CodecError::new("expected UTF-8 Resource bytes"))
                },
            ),
        )
        .expect("the migration fixture binds exact source schemas and typed code");
    builder
        .finish()
        .expect("the migration fixture binds every declared author value")
}

#[allow(dead_code)]
pub fn lifecycle_owned_extension_control(
    controller: &mut Controller<'_>,
    install: Extension,
    replacement: Extension,
    uninstall: ExtensionId,
) {
    match controller.install(install) {
        InstallOutcome::Rejected { extension, reason } => {
            let _ = (extension, reason.kind());
        }
        InstallOutcome::Installed(change) => {
            assert_eq!(change.operation(), OperationKind::Install);
        }
        InstallOutcome::RecoveryRequired(mut recovery) => {
            let _ = recovery.take_preserved_extension();
            hand_off_recovery(recovery);
        }
        _ => {}
    }

    let replacement = match controller.replace(replacement) {
        ReplaceOutcome::Rejected { extension, reason } => {
            let _ = reason.kind();
            Some(extension)
        }
        ReplaceOutcome::Pending(operation) => {
            let _ = observe_extension_operation(controller, operation);
            None
        }
        ReplaceOutcome::Committed(change) => {
            assert_eq!(change.operation(), OperationKind::Replace);
            None
        }
        ReplaceOutcome::RecoveryRequired(mut recovery) => {
            let preserved = recovery.take_preserved_extension();
            hand_off_recovery(recovery);
            preserved
        }
        _ => None,
    };
    drop(replacement);

    match controller.uninstall(uninstall) {
        UninstallOutcome::Pending(operation) => {
            let _ = observe_extension_operation(controller, operation);
        }
        UninstallOutcome::Rejected { extension, reason } => {
            let _ = (extension, reason.kind());
        }
        UninstallOutcome::Committed(change) => {
            assert_eq!(change.operation(), OperationKind::Uninstall);
        }
        UninstallOutcome::RecoveryRequired(mut recovery) => {
            let _ = recovery.take_preserved_extension();
            hand_off_recovery(recovery);
        }
        _ => {}
    }
}

fn observe_extension_operation(
    controller: &mut Controller<'_>,
    operation: Operation,
) -> Option<Extension> {
    match controller.poll(operation) {
        PollOutcome::Rejected(rejected) => match rejected {
            RejectedChange::Replace { extension, reason } => {
                let _ = reason.kind();
                Some(extension)
            }
            RejectedChange::Uninstall { extension, reason } => {
                let _ = (extension, reason.kind());
                None
            }
            _ => None,
        },
        PollOutcome::Pending(operation) => {
            drop(operation);
            None
        }
        PollOutcome::Committed(change) => {
            let _ = (change.operation(), change.extension());
            None
        }
        PollOutcome::RecoveryRequired(mut recovery) => {
            let preserved = recovery.take_preserved_extension();
            hand_off_recovery(recovery);
            preserved
        }
        PollOutcome::InvalidOperation(invalid) => {
            let _ = invalid.into_operation();
            None
        }
        _ => None,
    }
}

fn hand_off_recovery(_recovery: RecoveryRequired) {}

pub struct OwnedWorkState {
    pub tasks: Vec<Task>,
    pub subscription: Option<Subscription>,
    pub sender: Option<ByteChannelSender>,
    pub events: Vec<std::sync::Arc<[u8]>>,
}

pub fn start_owned_work(
    state: &mut OwnedWorkState,
    cx: &mut UpdateCx<'_, OwnedWorkState>,
) -> Result<(), Box<dyn std::error::Error>> {
    let task = cx.task("facade task", async { 42_u32 }, |_state, _value, _cx| {})?;
    let (sender, source) = byte_channel();
    let subscription = cx.subscribe("facade source", source, |state, event, _cx| {
        state.events.push(event)
    })?;
    state.tasks.push(task);
    state.subscription = Some(subscription);
    state.sender = Some(sender);
    Ok(())
}

#[cfg(test)]
mod neutral_public_composition {
    use fret::application::{self, WindowKey};
    use fret::authoring::{
        ActivateOutcome, ParentElement, column, container, dialog, pressable, text,
    };
    use fret::commands::{KeyCode, Modifiers};
    use fret::semantics::SemanticsRole;
    use fret::style::{LayoutStyle, Length, Px, SizeStyle};
    use fret::testing::{
        TestApp, TestExitOutcome, TestFrameOutcome, TestPressOutcome, TestWindowCloseOutcome,
    };
    use fret::{IntoElement, View, ViewCx};

    fn fixed_height(height: f32) -> LayoutStyle {
        LayoutStyle {
            size: SizeStyle {
                width: Length::Fill,
                height: Length::Px(Px(height)),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    struct Counter {
        clicks: u64,
    }

    impl View for Counter {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            column()
                .fill()
                .child(
                    text("Counter")
                        .role(SemanticsRole::Heading)
                        .layout(fixed_height(40.0)),
                )
                .child(
                    pressable()
                        .layout(fixed_height(40.0))
                        .test_id("counter.increment")
                        .on_activate(cx.listener(|view, _, _| {
                            view.clicks += 1;
                            Ok(ActivateOutcome::none())
                        }))
                        .child(text("Increment")),
                )
                .child(
                    text(format!("Clicks: {}", self.clicks))
                        .test_id(format!("counter.count.{}", self.clicks)),
                )
        }
    }

    struct PublishedControls {
        first_count: u64,
        second_count: u64,
    }

    impl View for PublishedControls {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            column()
                .fill()
                .child(
                    pressable()
                        .layout(fixed_height(40.0))
                        .test_id("keymap.first")
                        .on_activate(cx.listener(|view, _, _| {
                            view.first_count += 1;
                            Ok(ActivateOutcome::none())
                        }))
                        .child(text("First")),
                )
                .child(
                    pressable()
                        .layout(fixed_height(40.0))
                        .test_id("keymap.second")
                        .on_activate(cx.listener(|view, _, _| {
                            view.second_count += 1;
                            Ok(ActivateOutcome::none())
                        }))
                        .child(text("Second")),
                )
                .child(
                    text(format!("First count: {}", self.first_count))
                        .test_id(format!("keymap.first.count.{}", self.first_count)),
                )
                .child(
                    text(format!("Second count: {}", self.second_count))
                        .test_id(format!("keymap.second.count.{}", self.second_count)),
                )
        }
    }

    struct Modal {
        open: bool,
        trigger_has_id: bool,
    }

    struct SharedPing {
        count: u32,
        last_action: &'static str,
    }

    impl View for SharedPing {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            column()
                .fill()
                .child(
                    pressable()
                        .layout(fixed_height(40.0))
                        .test_id("shared-ping.first")
                        .on_activate(cx.listener(|view, _, _| {
                            view.count = view.count.saturating_add(1);
                            view.last_action = "Ping (view runtime)";
                            Ok(ActivateOutcome::dispatch(
                                "ui-gallery.command.action_first.ping.v1",
                            ))
                        }))
                        .child(text("Ping")),
                )
                .child(
                    pressable()
                        .layout(fixed_height(40.0))
                        .test_id("shared-ping.second")
                        .on_activate(cx.listener(|view, _, _| {
                            view.count = view.count.saturating_add(1);
                            view.last_action = "Ping (view runtime)";
                            Ok(ActivateOutcome::dispatch(
                                "ui-gallery.command.action_first.ping.v1",
                            ))
                        }))
                        .child(text("Ping again")),
                )
                .child(
                    text(format!("Count: {}", self.count))
                        .test_id(format!("shared-ping.count.{}", self.count)),
                )
                .child(
                    text(format!("Last action: {}", self.last_action))
                        .test_id(format!("shared-ping.last-action.{}", self.last_action)),
                )
        }
    }

    #[test]
    fn public_action_first_controls_share_one_saturating_state() {
        use fret::commands::{Binding, KEYMAP, KeyChord, KeymapService, PlatformFilter};

        for initial in [0, u32::MAX] {
            let mut service = KeymapService::default();
            service.keymap.push_binding(Binding {
                platform: PlatformFilter::All,
                sequence: vec![KeyChord::new(KeyCode::Tab, Modifiers::default())],
                when: None,
                command: Some("focus.next".into()),
            });
            let mut app = TestApp::start(
                application::new(move |cx| {
                    cx.window(
                        WindowKey::new("main"),
                        SharedPing {
                            count: initial,
                            last_action: "<none>",
                        },
                    )
                })
                .resource(KEYMAP, service),
            )
            .unwrap_or_else(|error| panic!("shared Ping startup failed: {error:?}"));
            let window = app.window(WindowKey::new("main")).unwrap();
            let ids = app.published_test_ids(window);
            assert!(
                ids.iter()
                    .any(|id| id.as_ref() == format!("shared-ping.count.{initial}"))
            );
            assert!(
                ids.iter()
                    .any(|id| id.as_ref() == "shared-ping.last-action.<none>")
            );
            assert!(app.take_commands(window).is_empty());
            assert_eq!(app.frame(), TestFrameOutcome::Idle);

            for (index, y) in [20.0, 60.0].into_iter().enumerate() {
                assert_eq!(app.press_at(window, 20.0, y), TestPressOutcome::Pressed);
                assert_eq!(
                    app.take_commands(window),
                    vec![fret::CommandId::from(
                        "ui-gallery.command.action_first.ping.v1"
                    )]
                );
                assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
                let expected = initial.saturating_add(index as u32 + 1);
                let ids = app.published_test_ids(window);
                assert!(
                    ids.iter()
                        .any(|id| id.as_ref() == format!("shared-ping.count.{expected}"))
                );
                assert!(
                    ids.iter()
                        .any(|id| id.as_ref() == "shared-ping.last-action.Ping (view runtime)")
                );
                assert_eq!(app.frame(), TestFrameOutcome::Idle);
                assert!(app.take_commands(window).is_empty());
            }

            assert_eq!(
                app.press_key(window, KeyCode::Tab, Modifiers::default()),
                TestPressOutcome::Pressed
            );
            assert_eq!(
                app.focused_test_id(window).as_deref(),
                Some("shared-ping.first")
            );
            assert!(
                app.take_commands(window).is_empty(),
                "Tab must only move focus"
            );
            for (index, key) in [KeyCode::Enter, KeyCode::Space].into_iter().enumerate() {
                assert_eq!(
                    app.press_key(window, key, Modifiers::default()),
                    TestPressOutcome::Pressed
                );
                assert_eq!(
                    app.take_commands(window),
                    vec![fret::CommandId::from(
                        "ui-gallery.command.action_first.ping.v1"
                    )]
                );
                assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
                let expected = initial.saturating_add(index as u32 + 3);
                let ids = app.published_test_ids(window);
                assert!(
                    ids.iter()
                        .any(|id| id.as_ref() == format!("shared-ping.count.{expected}"))
                );
                assert!(
                    ids.iter()
                        .any(|id| id.as_ref() == "shared-ping.last-action.Ping (view runtime)")
                );
                assert_eq!(app.frame(), TestFrameOutcome::Idle);
                assert!(app.take_commands(window).is_empty());
            }
            close_and_exit(app, window);
        }
    }

    impl View for Modal {
        fn render(&self, cx: &mut ViewCx<Self>) -> impl IntoElement + use<> {
            let mut trigger = pressable()
                .layout(fixed_height(40.0))
                .on_activate(cx.listener(|view, _, _| {
                    view.open = true;
                    Ok(ActivateOutcome::none())
                }))
                .child(text("Open"));
            if self.trigger_has_id {
                trigger = trigger.test_id("modal.trigger");
            }
            dialog(
                self.open,
                trigger,
                container().fill(),
                pressable().test_id("modal.content").child(text("Content")),
            )
            .on_dismiss(cx.listener(|view, _, _| {
                view.open = false;
                Ok(ActivateOutcome::none())
            }))
        }
    }

    fn close_and_exit(mut app: TestApp, window: fret::testing::TestWindow) {
        assert_eq!(app.close_window(window), TestWindowCloseOutcome::Closed);
        let mut exit = app.begin_final_exit();
        for _ in 0..32 {
            match exit.poll() {
                TestExitOutcome::Pending { .. } => {}
                TestExitOutcome::Exited => return,
                other => panic!("exit failed: {other:?}"),
            }
        }
        panic!("exit did not complete");
    }

    #[test]
    fn public_neutral_counter_publishes_each_event_created_revision() {
        let mut app = TestApp::start(application::new(|cx| {
            cx.window(WindowKey::new("main"), Counter { clicks: 0 })
        }))
        .unwrap_or_else(|error| panic!("counter startup failed: {error:?}"));
        let window = app.window(WindowKey::new("main")).unwrap();
        assert!(
            app.published_test_ids(window)
                .iter()
                .any(|id| id.as_ref() == "counter.count.0")
        );
        assert_eq!(app.frame(), TestFrameOutcome::Idle);
        for expected in [1, 2] {
            assert_eq!(app.press_at(window, 20.0, 60.0), TestPressOutcome::Pressed);
            assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
            assert!(
                app.published_test_ids(window)
                    .iter()
                    .any(|id| id.as_ref() == format!("counter.count.{expected}"))
            );
        }
        close_and_exit(app, window);
    }

    #[test]
    fn public_neutral_dialog_accepts_escape_and_restores_its_trigger() {
        for trigger_has_id in [true, false] {
            let mut app = TestApp::start(application::new(move |cx| {
                cx.window(
                    WindowKey::new("main"),
                    Modal {
                        open: false,
                        trigger_has_id,
                    },
                )
            }))
            .unwrap_or_else(|error| panic!("modal startup failed: {error:?}"));
            let window = app.window(WindowKey::new("main")).unwrap();
            assert_eq!(app.press_at(window, 20.0, 20.0), TestPressOutcome::Pressed);
            assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
            assert!(
                app.published_test_ids(window)
                    .iter()
                    .any(|id| id.as_ref() == "modal.content")
            );
            assert_eq!(
                app.focused_test_id(window).as_deref(),
                Some("modal.content")
            );
            assert_eq!(
                app.press_key(window, KeyCode::Escape, Modifiers::default()),
                TestPressOutcome::Pressed
            );
            assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
            assert!(
                !app.published_test_ids(window)
                    .iter()
                    .any(|id| id.as_ref() == "modal.content")
            );
            assert_eq!(
                app.focused_test_id(window).as_deref(),
                trigger_has_id.then_some("modal.trigger")
            );
            close_and_exit(app, window);
        }
    }

    #[test]
    fn public_keymap_resource_routes_tab_and_shift_tab_to_published_controls() {
        use fret::commands::{
            Binding, KEYMAP, KeyChord, KeyCode, KeymapService, Modifiers, PlatformFilter,
        };

        let mut service = KeymapService::default();
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        for (modifiers, command) in [
            (Modifiers::default(), "focus.next"),
            (shift, "focus.previous"),
        ] {
            service.keymap.push_binding(Binding {
                platform: PlatformFilter::All,
                sequence: vec![KeyChord::new(KeyCode::Tab, modifiers)],
                when: None,
                command: Some(command.into()),
            });
        }

        let spec = application::new(|cx| {
            cx.window(
                WindowKey::new("main"),
                PublishedControls {
                    first_count: 0,
                    second_count: 0,
                },
            )
        })
        .resource(KEYMAP, service);
        let mut app = TestApp::start(spec)
            .unwrap_or_else(|error| panic!("keymap TestApp startup failed: {error:?}"));
        let window = app.window(WindowKey::new("main")).unwrap();

        let ids = app.published_test_ids(window);
        assert!(ids.iter().any(|id| id.as_ref() == "keymap.first.count.0"));
        assert!(ids.iter().any(|id| id.as_ref() == "keymap.second.count.0"));
        assert_eq!(app.focused_test_id(window), None);

        assert_eq!(
            app.press_key(window, KeyCode::Tab, Modifiers::default()),
            TestPressOutcome::Pressed
        );
        assert_eq!(app.focused_test_id(window).as_deref(), Some("keymap.first"));
        assert_eq!(
            app.press_key(window, KeyCode::Tab, Modifiers::default()),
            TestPressOutcome::Pressed
        );
        assert_eq!(
            app.focused_test_id(window).as_deref(),
            Some("keymap.second")
        );
        assert_eq!(
            app.press_key(window, KeyCode::Tab, shift),
            TestPressOutcome::Pressed
        );
        assert_eq!(app.focused_test_id(window).as_deref(), Some("keymap.first"));

        assert_eq!(
            app.press_key(window, KeyCode::Enter, Modifiers::default()),
            TestPressOutcome::Pressed
        );
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        let ids = app.published_test_ids(window);
        assert!(ids.iter().any(|id| id.as_ref() == "keymap.first.count.1"));
        assert!(ids.iter().any(|id| id.as_ref() == "keymap.second.count.0"));
        assert_eq!(app.focused_test_id(window).as_deref(), Some("keymap.first"));

        assert_eq!(
            app.press_key(window, KeyCode::Space, Modifiers::default()),
            TestPressOutcome::Pressed
        );
        assert_eq!(app.frame(), TestFrameOutcome::Published { windows: 1 });
        let ids = app.published_test_ids(window);
        assert!(ids.iter().any(|id| id.as_ref() == "keymap.first.count.2"));
        assert!(ids.iter().any(|id| id.as_ref() == "keymap.second.count.0"));
        assert_eq!(app.focused_test_id(window).as_deref(), Some("keymap.first"));

        assert_eq!(app.close_window(window), TestWindowCloseOutcome::Closed);
        assert_eq!(
            app.press_key(window, KeyCode::Tab, Modifiers::default()),
            TestPressOutcome::Rejected
        );
        let mut exit = app.begin_final_exit();
        for _ in 0..32 {
            match exit.poll() {
                TestExitOutcome::Pending { .. } => {}
                TestExitOutcome::Exited => return,
                other => panic!("final exit failed: {other:?}"),
            }
        }
        panic!("final exit did not complete within the polling bound");
    }
}
