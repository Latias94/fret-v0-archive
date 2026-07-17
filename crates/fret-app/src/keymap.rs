use std::path::Path;

use fret_runtime::Application;
pub use fret_runtime::keymap::*;
use fret_runtime::resource::{Resource, ResourceError, ResourceId, ResourceScopes};

#[derive(Debug, thiserror::Error)]
pub enum KeymapFileError {
    #[error("failed to read keymap file: {path}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("failed to parse keymap file: {path}")]
    Parse { path: String, source: KeymapError },
}

/// Loads a keymap file from disk and parses it into a `Keymap`.
///
/// Note: `fret-runtime` is intentionally IO-free; file IO lives at the app/runner boundary.
pub fn keymap_from_file(path: &Path) -> Result<Keymap, KeymapError> {
    let bytes = std::fs::read(path).map_err(|source| KeymapError::ReadFailed { source })?;
    Keymap::from_bytes(&bytes)
}

pub fn keymap_from_file_if_exists(
    path: impl AsRef<Path>,
) -> Result<Option<Keymap>, KeymapFileError> {
    let path = path.as_ref();
    if !path.exists() {
        return Ok(None);
    }
    let bytes = std::fs::read(path).map_err(|source| KeymapFileError::Read {
        path: path.display().to_string(),
        source,
    })?;
    Keymap::from_bytes(&bytes)
        .map(Some)
        .map_err(|source| KeymapFileError::Parse {
            path: path.display().to_string(),
            source,
        })
}

/// Installs all command-provided default keybindings into the app keymap.
///
/// This keeps shortcut behavior aligned with the command registry metadata, without hardcoding
/// per-app keymap tables.
pub fn install_command_default_keybindings_into_keymap(
    app: &mut Application,
) -> Result<(), ResourceError> {
    let scope = app.app_scope();
    let mut bindings: Vec<Binding> = Vec::new();

    for (id, meta) in app.commands().iter() {
        for kb in meta.default_keybindings.iter().cloned() {
            bindings.push(Binding {
                platform: kb.platform,
                sequence: kb.sequence,
                when: kb.when.clone().or_else(|| meta.when.clone()),
                command: Some(id.clone()),
            });
        }
    }

    if bindings.is_empty() {
        return Ok(());
    }

    app.update_resource(scope, fret_runtime::ui_resources::KEYMAP, |service, _cx| {
        for binding in bindings {
            service.keymap.push_binding_if_absent(binding);
        }
    })?;
    Ok(())
}

#[derive(Debug, Default)]
struct LayeredKeymapState {
    baseline: Option<Keymap>,
    layered: Keymap,
}

const LAYERED_KEYMAP_STATE: Resource<LayeredKeymapState> = Resource::transient(
    ResourceId::from_u128(0x0081_85e6_6d54_440d_97cd_e22b_9d1d_2a61),
    "fret.app.layered-keymap-state",
    ResourceScopes::APP,
);

/// Applies a "disk layered" keymap on top of the app's baseline keymap.
///
/// This preserves the baseline keymap (defaults + plugin keybindings) and makes it possible to
/// re-apply user/project overrides without accumulating duplicate bindings.
pub fn apply_layered_keymap(app: &mut Application, layered: Keymap) -> Result<(), ResourceError> {
    let scope = app.app_scope();
    let current = app.read_resource(scope, fret_runtime::ui_resources::KEYMAP, |service| {
        service.keymap.clone()
    })?;

    if app
        .read_optional_resource(scope, LAYERED_KEYMAP_STATE, |_| ())?
        .is_none()
    {
        app.provide_resource(
            scope,
            LAYERED_KEYMAP_STATE,
            LayeredKeymapState {
                baseline: Some(current),
                layered,
            },
        )
        .map_err(|rejected| rejected.reason().clone())?;
    } else {
        app.update_resource(scope, LAYERED_KEYMAP_STATE, |state, _cx| {
            state.layered = layered;
        })?;
    }

    let (baseline, layered) = app.read_resource(scope, LAYERED_KEYMAP_STATE, |state| {
        (
            state.baseline.clone().unwrap_or_default(),
            state.layered.clone(),
        )
    })?;
    app.update_resource(scope, fret_runtime::ui_resources::KEYMAP, |service, _cx| {
        service.keymap = baseline;
        service.keymap.extend(layered);
    })?;
    Ok(())
}
