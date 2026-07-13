use serde::{Deserialize, Serialize};

use crate::resource::{ScopeKey, ScopeKind};

/// Stable target used by an inert Extension contribution.
///
/// Extensions retain a scope descriptor, never a generational [`crate::resource::ScopeId`]. The
/// runtime resolves the descriptor to a live scope during transaction preparation. `App` is the
/// normal global-extension target; workspace and window targets are explicit stable keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ExtensionScopeTarget {
    App,
    Workspace(ScopeKey),
    Window(ScopeKey),
}

impl ExtensionScopeTarget {
    pub const fn app() -> Self {
        Self::App
    }

    pub const fn workspace(key: ScopeKey) -> Self {
        Self::Workspace(key)
    }

    pub const fn window(key: ScopeKey) -> Self {
        Self::Window(key)
    }

    pub const fn kind(self) -> ScopeKind {
        match self {
            Self::App => ScopeKind::App,
            Self::Workspace(_) => ScopeKind::Workspace,
            Self::Window(_) => ScopeKind::Window,
        }
    }

    pub const fn key(self) -> ScopeKey {
        match self {
            Self::App => ScopeKey::APP,
            Self::Workspace(key) | Self::Window(key) => key,
        }
    }
}
