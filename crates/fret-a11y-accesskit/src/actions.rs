use accesskit::{Action, ActionRequest, TextPosition, TreeId};
use fret_core::{
    NodeId, PublishedSemanticsSnapshot, SemanticsAction, SemanticsActionRequest,
    SemanticsActionValue, SemanticsNumericValue, SemanticsScrollDelta, SemanticsSnapshot,
    SemanticsTextSelection,
};

use crate::ids::{from_accesskit_id, parent_from_synthetic_id};

/// Failure to translate a native AccessKit request into Fret's portable action vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccessKitActionDecodeError {
    UnsupportedTargetTree,
    InvalidTarget,
    UnsupportedAction,
    MissingPayload,
    UnexpectedPayload,
    InvalidPayload,
    TargetDataUnavailable,
}

impl std::fmt::Display for AccessKitActionDecodeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::UnsupportedTargetTree => "AccessKit action targets a non-root tree",
            Self::InvalidTarget => "AccessKit action target cannot be decoded",
            Self::UnsupportedAction => "AccessKit action has no portable Fret equivalent",
            Self::MissingPayload => "AccessKit action is missing its required payload",
            Self::UnexpectedPayload => "AccessKit action carries an unexpected payload",
            Self::InvalidPayload => "AccessKit action payload is invalid",
            Self::TargetDataUnavailable => {
                "published semantics data required to decode the action is unavailable"
            }
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for AccessKitActionDecodeError {}

/// Translates one AccessKit request using the coordinates of the snapshot given to AccessKit.
///
/// The returned request deliberately retains those coordinates. Capability, liveness, barrier,
/// mutability, composition, and handler-epoch validation remain the UI dispatcher's responsibility.
pub fn decode_action_request(
    request: &ActionRequest,
    published: &PublishedSemanticsSnapshot,
) -> Result<SemanticsActionRequest, AccessKitActionDecodeError> {
    if request.target_tree != TreeId::ROOT {
        return Err(AccessKitActionDecodeError::UnsupportedTargetTree);
    }

    let snapshot = published.snapshot();
    let target = action_target(request)?;
    let action = match request.action {
        Action::Focus => {
            require_no_payload(request)?;
            SemanticsAction::Focus
        }
        Action::Click => {
            require_no_payload(request)?;
            SemanticsAction::Invoke
        }
        Action::SetValue => decode_set_value(request)?,
        Action::Decrement => {
            require_no_payload(request)?;
            SemanticsAction::Decrement
        }
        Action::Increment => {
            require_no_payload(request)?;
            SemanticsAction::Increment
        }
        Action::ScrollDown
        | Action::ScrollUp
        | Action::ScrollLeft
        | Action::ScrollRight
        | Action::SetScrollOffset => decode_scroll(request, target, snapshot)?,
        Action::SetTextSelection => decode_text_selection(request, target, snapshot)?,
        Action::ReplaceSelectedText => decode_replace_selected_text(request)?,
        _ => return Err(AccessKitActionDecodeError::UnsupportedAction),
    };

    Ok(SemanticsActionRequest {
        window: published.window(),
        tree: published.tree(),
        revision: published.revision(),
        target,
        action,
    })
}

fn action_target(request: &ActionRequest) -> Result<NodeId, AccessKitActionDecodeError> {
    parent_from_synthetic_id(request.target_node)
        .or_else(|| from_accesskit_id(request.target_node))
        .ok_or(AccessKitActionDecodeError::InvalidTarget)
}

fn require_no_payload(request: &ActionRequest) -> Result<(), AccessKitActionDecodeError> {
    if request.data.is_some() {
        return Err(AccessKitActionDecodeError::UnexpectedPayload);
    }
    Ok(())
}

fn decode_set_value(
    request: &ActionRequest,
) -> Result<SemanticsAction, AccessKitActionDecodeError> {
    match request
        .data
        .as_ref()
        .ok_or(AccessKitActionDecodeError::MissingPayload)?
    {
        accesskit::ActionData::Value(value) => Ok(SemanticsAction::SetValue(
            SemanticsActionValue::Text(value.to_string()),
        )),
        accesskit::ActionData::NumericValue(value) => SemanticsNumericValue::new(*value)
            .map(SemanticsActionValue::Numeric)
            .map(SemanticsAction::SetValue)
            .ok_or(AccessKitActionDecodeError::InvalidPayload),
        _ => Err(AccessKitActionDecodeError::InvalidPayload),
    }
}

fn decode_scroll(
    request: &ActionRequest,
    target: NodeId,
    snapshot: &SemanticsSnapshot,
) -> Result<SemanticsAction, AccessKitActionDecodeError> {
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == target)
        .ok_or(AccessKitActionDecodeError::TargetDataUnavailable)?;

    let (x, y) = match request.action {
        Action::ScrollDown => {
            let unit = directional_scroll_unit(request)?;
            (0.0, scroll_delta_for_unit(unit, node.bounds.size.height.0))
        }
        Action::ScrollUp => {
            let unit = directional_scroll_unit(request)?;
            (0.0, -scroll_delta_for_unit(unit, node.bounds.size.height.0))
        }
        Action::ScrollLeft => {
            let unit = directional_scroll_unit(request)?;
            (-scroll_delta_for_unit(unit, node.bounds.size.width.0), 0.0)
        }
        Action::ScrollRight => {
            let unit = directional_scroll_unit(request)?;
            (scroll_delta_for_unit(unit, node.bounds.size.width.0), 0.0)
        }
        Action::SetScrollOffset => {
            let accesskit::ActionData::SetScrollOffset(point) = request
                .data
                .as_ref()
                .ok_or(AccessKitActionDecodeError::MissingPayload)?
            else {
                return Err(AccessKitActionDecodeError::InvalidPayload);
            };
            if !point.x.is_finite() || !point.y.is_finite() {
                return Err(AccessKitActionDecodeError::InvalidPayload);
            }

            let x = if node.extra.scroll.x.is_some() || node.extra.scroll.x_max.is_some() {
                point.x - node.extra.scroll.x.unwrap_or(0.0)
            } else {
                0.0
            };
            let y = if node.extra.scroll.y.is_some() || node.extra.scroll.y_max.is_some() {
                point.y - node.extra.scroll.y.unwrap_or(0.0)
            } else {
                0.0
            };
            (x, y)
        }
        _ => return Err(AccessKitActionDecodeError::UnsupportedAction),
    };

    SemanticsScrollDelta::new(x, y)
        .map(SemanticsAction::ScrollBy)
        .ok_or(AccessKitActionDecodeError::InvalidPayload)
}

fn directional_scroll_unit(
    request: &ActionRequest,
) -> Result<accesskit::ScrollUnit, AccessKitActionDecodeError> {
    match request.data.as_ref() {
        None => Ok(accesskit::ScrollUnit::Item),
        Some(accesskit::ActionData::ScrollUnit(unit)) => Ok(*unit),
        Some(_) => Err(AccessKitActionDecodeError::InvalidPayload),
    }
}

fn decode_text_selection(
    request: &ActionRequest,
    target: NodeId,
    snapshot: &SemanticsSnapshot,
) -> Result<SemanticsAction, AccessKitActionDecodeError> {
    let accesskit::ActionData::SetTextSelection(selection) = request
        .data
        .as_ref()
        .ok_or(AccessKitActionDecodeError::MissingPayload)?
    else {
        return Err(AccessKitActionDecodeError::InvalidPayload);
    };

    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == target)
        .ok_or(AccessKitActionDecodeError::TargetDataUnavailable)?;
    let value = node
        .value
        .as_deref()
        .ok_or(AccessKitActionDecodeError::TargetDataUnavailable)?;
    let anchor_target = text_selection_target_from_position(&selection.anchor)
        .ok_or(AccessKitActionDecodeError::InvalidPayload)?;
    let focus_target = text_selection_target_from_position(&selection.focus)
        .ok_or(AccessKitActionDecodeError::InvalidPayload)?;
    if anchor_target != target || focus_target != target {
        return Err(AccessKitActionDecodeError::InvalidPayload);
    }

    Ok(SemanticsAction::SetTextSelection(
        SemanticsTextSelection::new(
            character_index_to_byte_offset(value, selection.anchor.character_index)
                .ok_or(AccessKitActionDecodeError::InvalidPayload)?,
            character_index_to_byte_offset(value, selection.focus.character_index)
                .ok_or(AccessKitActionDecodeError::InvalidPayload)?,
        ),
    ))
}

fn decode_replace_selected_text(
    request: &ActionRequest,
) -> Result<SemanticsAction, AccessKitActionDecodeError> {
    match request
        .data
        .as_ref()
        .ok_or(AccessKitActionDecodeError::MissingPayload)?
    {
        accesskit::ActionData::Value(value) => {
            Ok(SemanticsAction::ReplaceSelectedText(value.to_string()))
        }
        _ => Err(AccessKitActionDecodeError::InvalidPayload),
    }
}

fn scroll_delta_for_unit(unit: accesskit::ScrollUnit, viewport_extent: f32) -> f64 {
    match unit {
        accesskit::ScrollUnit::Item => 40.0,
        accesskit::ScrollUnit::Page => {
            // Best-effort approximation: a page scroll is usually close to the viewport size.
            //
            // Use a small overlap so repeated PageDown/PageUp keeps context.
            ((viewport_extent as f64) * 0.9).max(40.0)
        }
    }
}

fn character_index_to_byte_offset(value: &str, character_index: usize) -> Option<u32> {
    let byte_offset = if character_index == value.chars().count() {
        value.len()
    } else {
        value.char_indices().nth(character_index)?.0
    };
    debug_assert!(value.is_char_boundary(byte_offset));
    u32::try_from(byte_offset).ok()
}

fn text_selection_target_from_position(pos: &TextPosition) -> Option<fret_core::NodeId> {
    parent_from_synthetic_id(pos.node).or_else(|| from_accesskit_id(pos.node))
}
