use super::*;

/// Opaque, code-free native text-session identity. It is not dispatch or focus authority.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowTextInputFocus {
    scope: fret_runtime::resource::ScopeId,
    epoch: fret_runtime::code_epoch::CodeEpoch,
    identity: TextInputIdentity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TextInputIdentity {
    Stable(StableInteractionTarget),
    PublicationLocal {
        publication: WindowPublicationId,
        node: NodeId,
        element: crate::GlobalElementId,
        kind: crate::declarative::KernelElementKind,
    },
}

/// Current paint's focused text target and logical caret geometry, with no text/preedit payload.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub struct WindowTextInputFeedback {
    publication: WindowPublicationId,
    focus: Option<WindowTextInputFocus>,
    cursor_area: Option<Rect>,
}

impl WindowTextInputFeedback {
    pub const fn publication_id(&self) -> WindowPublicationId {
        self.publication
    }

    pub fn focus(&self) -> Option<&WindowTextInputFocus> {
        self.focus.as_ref()
    }

    pub const fn cursor_area(&self) -> Option<Rect> {
        self.cursor_area
    }
}

/// One authoritative lifecycle paint result; the host keeps feedback with its frame ticket.
#[doc(hidden)]
pub struct WindowUiPaintOutput {
    manifest: fret_core::SceneChunkManifest,
    text_input: Option<WindowTextInputFeedback>,
}

impl WindowUiPaintOutput {
    pub(super) fn new(
        manifest: fret_core::SceneChunkManifest,
        text_input: Option<WindowTextInputFeedback>,
    ) -> Self {
        Self {
            manifest,
            text_input,
        }
    }

    pub fn manifest(&self) -> &fret_core::SceneChunkManifest {
        &self.manifest
    }

    pub fn into_parts(
        self,
    ) -> (
        fret_core::SceneChunkManifest,
        Option<WindowTextInputFeedback>,
    ) {
        (self.manifest, self.text_input)
    }
}

pub(super) struct PaintedTextInput {
    publication: WindowPublicationId,
    node: Option<NodeId>,
    cursor_area: Option<Rect>,
}

impl PaintedTextInput {
    pub(super) fn capture(
        tree: &UiTree,
        app: &mut Application,
        phase: &crate::window_phase::WindowUiPhase<'_>,
    ) -> Option<Self> {
        let crate::window_phase::WindowUiPhase::Published { publication, .. } = phase else {
            return None;
        };
        let snapshot = tree.focused_platform_text_input_snapshot_in_phase(app, phase);
        let cursor_area = snapshot
            .filter(|snapshot| snapshot.focus_is_text_input)
            .and_then(|snapshot| snapshot.ime_cursor_area)
            .filter(valid_cursor_area);
        Some(Self {
            publication: *publication,
            node: cursor_area.and(tree.focus()),
            cursor_area,
        })
    }
}

fn valid_cursor_area(rect: &Rect) -> bool {
    rect.origin.x.0.is_finite()
        && rect.origin.y.0.is_finite()
        && rect.size.width.0.is_finite()
        && rect.size.height.0.is_finite()
        && rect.size.width.0 > 0.0
        && rect.size.height.0 > 0.0
}

pub(super) fn finish_capture(
    publications: &HashMap<WindowPublicationId, WindowUiPublication>,
    app: &Application,
    authority: &WindowUiAuthority,
    window: AppWindowId,
    painted: Option<PaintedTextInput>,
) -> Result<Option<WindowTextInputFeedback>, AuthoringError> {
    let Some(painted) = painted else {
        return Ok(None);
    };
    let Some(product) = current_product(publications, app, authority, window)? else {
        return Ok(None);
    };
    if product.id != painted.publication
        || (painted.node.is_some() && product.candidate.tree.focus() != painted.node)
    {
        return Ok(None);
    }
    let focus = painted.node.and_then(|node| {
        if !product.candidate.tree.node_is_attached_to_layer_tree(node) {
            return None;
        }
        let retained = product.candidate.tree.node_element_record(node)?;
        let record = product.candidate.frame.instances.get(node)?;
        let kind = record.instance.kernel_kind();
        if retained.element() != record.element
            || retained.kind() != kind
            || product
                .candidate
                .frame
                .instances
                .node_for_element(record.element)
                != Some(node)
        {
            return None;
        }
        let identity = match product
            .interaction_targets
            .transferable_provenance(record.element)
        {
            Some(provenance) => TextInputIdentity::Stable(StableInteractionTarget {
                provenance,
                element: record.element,
                kind,
            }),
            None => TextInputIdentity::PublicationLocal {
                publication: product.id,
                node,
                element: record.element,
                kind,
            },
        };
        Some(WindowTextInputFocus {
            scope: product.window_scope,
            epoch: product.code_epoch,
            identity,
        })
    });
    let cursor_area = focus.as_ref().and(painted.cursor_area);
    Ok(Some(WindowTextInputFeedback {
        publication: product.id,
        focus,
        cursor_area,
    }))
}
