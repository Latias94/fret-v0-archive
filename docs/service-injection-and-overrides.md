# Service Injection & Overrides (Resources + Providers)

Status: Draft (practical guidance; not an ADR)

This repository intentionally keeps the kernel (`crates/*`) mechanism-only and portable (ADR 0066).
Most “service wiring” and policy belongs in app code or ecosystem crates, but we still want a
shared, predictable pattern for:

- installing app-wide services (async spawners, DB pools, caches),
- overriding policy in a subtree (direction, density, theme defaults),
- keeping derived state and async resources observable without leaking borrows across frames.

Fret's vNext ownership model provides two lightweight building blocks:

1) **Scoped Resources** — typed services and ambient data owned by `Application` at App, Workspace,
   or Window scope.
2) **Inherited state providers** (`ElementContext::inherited_state_*`) — subtree-scoped overrides.

Extensions install or replace Resource sets transactionally. They are the integration boundary for
feature packages; they are not a second service locator.

## 1) Scoped Resources (service injection)

Use an App Resource for long-lived services shared across windows and subsystems:

- thread pools / async runtime handles,
- HTTP clients, DB pools,
- asset caches and registries,
- instrumentation knobs and feature flags.

Use Workspace or Window scope when an override must follow that lifetime. Resolution starts at the
consumer scope and selects the nearest compatible slot.

### Example: install an app-scoped service

```rust
use std::sync::Arc;

use fret_runtime::Application;
use fret_runtime::resource::{Resource, ResourceId, ResourceScopes};

struct HttpClient;
struct SharedHttpClient(Arc<HttpClient>);

const HTTP_CLIENT: Resource<SharedHttpClient> = Resource::transient(
    ResourceId::from_u128(0x8d7a_31aa_8fa0_48d1_a613_4c7f_0e2b_0001),
    "example.http-client",
    ResourceScopes::APP,
);

fn install_http_client(app: &mut Application, client: Arc<HttpClient>) {
    app.provide_resource(app.app_scope(), HTTP_CLIENT, SharedHttpClient(client))
        .expect("app scope accepts the HTTP client Resource");
}
```

Read through `Application::read_resource` and mutate through `Application::update_resource`; both
use closures so Resource borrows cannot escape their transaction. Framework-owned asynchronous work
uses owner-bound `Task` / `Subscription` drivers and the managed executor lane rather than storing a
raw future spawner as ambient state.

### Recommendations

- Give every Resource a stable explicit `ResourceId`; Rust `TypeId` is not durable identity.
- Declare its allowed scope set and retention policy at the Resource declaration.
- Prefer storing immutable services behind `Arc<T>` (or `Arc<dyn Trait>`).
- Use a newtype wrapper to make intent explicit (`struct DbPool(Arc<SqlitePool>);`).
- Use `update_resource(...)` for observable mutation so the slot revision changes exactly once.
- Install feature-owned Resources through an Extension transaction so validation, replacement, and
  reverse-topology teardown remain atomic.

### Migration-only typed state

`Application` still carries an internal TypeId-indexed compatibility store while U7-U23 migrate
existing consumers. It is hidden, App-only, and not vNext service doctrine. New code must not build
on it: use a scoped Resource for ambient data, an Entity/View for normal UI state, or an Extension
for feature-owned registration and lifecycle.

## 2) Subtree overrides (provider pattern)

Use subtree overrides for policy that should vary by scope:

- layout direction (LTR/RTL),
- density/spacing defaults,
- component policy (e.g. focus-visible rules, slot defaults),
- per-panel configuration for complex editors.

Important boundary:

- subtree-scoped providers are best for inherited policy/context,
- they should not be confused with layout fragments or author-facing wrapper boxes unless the
  contract explicitly says they are real elements.

Related workstream:

- `docs/workstreams/foreground-style-context-fearless-refactor-v1/DESIGN.md`

Fret does not require a dedicated “context object graph” runtime. Instead, it exposes an
inherited-state search on the element scope stack:

- `cx.inherited_state::<S>() -> Option<&S>`
- `cx.inherited_state_where::<S>(predicate) -> Option<&S>`

### Minimal provider shape

This pattern stores a tiny state object on the current element and restores the previous value on
exit (so siblings are unaffected).

```rust
use fret_ui::ElementContext;

#[derive(Default)]
struct MyProviderState {
    current: Option<u32>,
}

fn inherited_value(cx: &ElementContext<'_>) -> Option<u32> {
    cx.inherited_state_where::<MyProviderState>(|st| st.current.is_some())
        .and_then(|st| st.current)
}

fn with_provider<R>(
    cx: &mut ElementContext<'_>,
    value: u32,
    f: impl FnOnce(&mut ElementContext<'_>) -> R,
) -> R {
    let prev = cx.root_state(MyProviderState::default, |st| {
        let prev = st.current;
        st.current = Some(value);
        prev
    });

    let out = f(cx);

    cx.root_state(MyProviderState::default, |st| {
        st.current = prev;
    });

    out
}
```

Real example (Radix-aligned direction provider):

- `ecosystem/fret-ui-kit/src/primitives/direction.rs`

### Recommendations

- Store `Option<T>` and treat `None` as “inactive” so `inherited_state_where` can skip.
- Keep provider state small and cheap to clone/copy.
- Prefer `Arc<dyn Trait>` when you want downstream crates to plug in behavior.

## 3) Choosing the right owner

Quick rule of thumb:

- **Normal state with identity and lifecycle** -> an Entity/View.
- **Ambient shared or overridable data** -> a scoped Resource.
- **Feature registration and replacement** -> an Extension transaction.
- **Subtree policy** -> an inherited-state provider.
- **Async work** -> an owner-bound Task or Subscription.

Do not use Resource as a second Entity store. A Resource is ambient, scope-resolved, and migratable;
normal component state belongs to the Entity that owns it.

## 4) Query and selector integration

- Selectors should derive cache keys from stable Resource slot/revision observations rather than
  process-local type identity.
- Query clients and caches should be installed as explicit Resources at the scope that owns their
  sharing and teardown policy.
- Query work must run as owner-bound Tasks/Subscriptions so closing a scope or code epoch cancels
  work and rejects late completion.

This keeps it possible for applications to:

- choose tokio vs wasm spawners,
- override services in tests,
- share one service instance across ecosystem crates without coupling them to an application-host
  trait.
