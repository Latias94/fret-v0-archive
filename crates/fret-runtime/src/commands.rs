use std::{collections::HashMap, sync::Arc};

use fret_core::AppWindowId;

use crate::application::Application;
use crate::census::{CodeCarrierKind, CodeLease};
use crate::origin_queue::RejectedOrigin;
use crate::owner::CodeOrigin;
use crate::{CommandId, DefaultKeybinding, WhenExpr};

pub struct OriginatedCommand {
    origin: CodeOrigin,
    window: Option<AppWindowId>,
    command: CommandId,
    _queue_lease: CodeLease,
}

impl OriginatedCommand {
    pub(crate) fn new(
        origin: CodeOrigin,
        window: Option<AppWindowId>,
        command: CommandId,
        queue_lease: CodeLease,
    ) -> Self {
        Self {
            origin,
            window,
            command,
            _queue_lease: queue_lease,
        }
    }

    pub fn origin(&self) -> CodeOrigin {
        self.origin
    }

    pub fn window(&self) -> Option<AppWindowId> {
        self.window
    }

    pub fn command(&self) -> &CommandId {
        &self.command
    }

    pub fn dispatch<R>(
        self,
        app: &mut Application,
        dispatch: impl FnOnce(&mut Application, CodeOrigin, Option<AppWindowId>, CommandId) -> R,
    ) -> Result<R, Box<RejectedOrigin<Self>>> {
        let active = match app.enter_user_code(
            self.origin,
            CodeCarrierKind::ActiveExecution,
            "command dispatch",
        ) {
            Ok(active) => active,
            Err(reason) => {
                return Err(Box::new(RejectedOrigin::new(self.origin, reason, self)));
            }
        };
        let Self {
            origin,
            window,
            command,
            _queue_lease,
        } = self;
        let result = dispatch(app, origin, window, command);
        drop(active);
        drop(_queue_lease);
        Ok(result)
    }
}

impl std::fmt::Debug for OriginatedCommand {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OriginatedCommand")
            .field("origin", &self.origin)
            .field("window", &self.window)
            .field("command", &self.command)
            .finish()
    }
}

impl PartialEq for OriginatedCommand {
    fn eq(&self, other: &Self) -> bool {
        self.origin == other.origin && self.window == other.window && self.command == other.command
    }
}

impl Eq for OriginatedCommand {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
/// A command that should be forwarded to the host OS when supported (e.g. menu integration).
pub enum OsAction {
    Cut,
    Copy,
    Paste,
    SelectAll,
    Undo,
    Redo,
}

#[derive(Default)]
/// Registry of known commands and their metadata.
///
/// Apps typically populate this during startup and use it to drive keybinding resolution,
/// command palettes, and menu surfaces.
pub struct CommandRegistry {
    commands: HashMap<CommandId, CommandMeta>,
    revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// Metadata describing a command (title, keybindings, visibility, routing scope).
pub struct CommandMeta {
    pub title: Arc<str>,
    pub description: Option<Arc<str>>,
    pub category: Option<Arc<str>>,
    pub keywords: Vec<Arc<str>>,
    pub default_keybindings: Vec<DefaultKeybinding>,
    pub when: Option<WhenExpr>,
    pub os_action: Option<OsAction>,
    pub scope: CommandScope,
    pub hidden: bool,
    pub repeatable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
/// Routing scope for a command.
pub enum CommandScope {
    /// Routed through the focused UI node (with bubbling), per ADR 0020.
    FocusedNode,
    /// Handled at the window/app driver boundary (e.g. create/close windows, toggle overlays).
    Window,
    /// Global, cross-window command handled by the app.
    App,
}

impl CommandMeta {
    pub fn new(title: impl Into<Arc<str>>) -> Self {
        Self {
            title: title.into(),
            description: None,
            category: None,
            keywords: Vec::new(),
            default_keybindings: Vec::new(),
            when: None,
            os_action: None,
            scope: CommandScope::Window,
            hidden: false,
            repeatable: false,
        }
    }

    pub fn with_description(mut self, description: impl Into<Arc<str>>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn with_category(mut self, category: impl Into<Arc<str>>) -> Self {
        self.category = Some(category.into());
        self
    }

    pub fn with_keywords(
        mut self,
        keywords: impl IntoIterator<Item = impl Into<Arc<str>>>,
    ) -> Self {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }

    pub fn with_default_keybindings(
        mut self,
        bindings: impl IntoIterator<Item = DefaultKeybinding>,
    ) -> Self {
        self.default_keybindings = bindings.into_iter().collect();
        self
    }

    pub fn with_when(mut self, when: WhenExpr) -> Self {
        self.when = Some(when);
        self
    }

    pub fn with_os_action(mut self, os_action: OsAction) -> Self {
        self.os_action = Some(os_action);
        self
    }

    pub fn with_scope(mut self, scope: CommandScope) -> Self {
        self.scope = scope;
        self
    }

    pub fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }

    pub fn repeatable(mut self) -> Self {
        self.repeatable = true;
        self
    }
}

impl CommandRegistry {
    pub fn register(&mut self, id: CommandId, meta: CommandMeta) {
        self.commands.insert(id, meta);
        self.revision = self.revision.saturating_add(1);
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn get(&self, id: CommandId) -> Option<&CommandMeta> {
        self.commands.get(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&CommandId, &CommandMeta)> {
        self.commands.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_bumps_revision() {
        let mut registry = CommandRegistry::default();
        assert_eq!(registry.revision(), 0);

        registry.register(CommandId::from("app.test"), CommandMeta::new("Test"));
        assert_eq!(registry.revision(), 1);

        registry.register(CommandId::from("app.test"), CommandMeta::new("Test"));
        assert_eq!(registry.revision(), 2);
    }
}
