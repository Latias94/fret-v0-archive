//! Same-epoch controlled editor custody, separate from shared-description kernel transfer.

use super::*;
use crate::authoring::{TEXT_EDIT_HANDLER_KIND, UiHandlerBinding};
use crate::declarative::{ElementInstance, KernelElementKind};
use crate::element::TextInputProps;
use crate::elements::TimerTarget;

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TextContinuationInstallFault {
    BeforeFirstMove,
    AfterFirstMove,
}

#[cfg(test)]
std::thread_local! {
    static INSTALL_FAULT: std::cell::Cell<Option<TextContinuationInstallFault>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(super) struct TextContinuationInstallFaultGuard;

#[cfg(test)]
impl Drop for TextContinuationInstallFaultGuard {
    fn drop(&mut self) {
        INSTALL_FAULT.set(None);
    }
}

#[cfg(test)]
pub(super) fn inject_install_fault(
    fault: TextContinuationInstallFault,
) -> TextContinuationInstallFaultGuard {
    assert!(INSTALL_FAULT.replace(Some(fault)).is_none());
    TextContinuationInstallFaultGuard
}

#[cfg(test)]
fn check_install_fault(fault: TextContinuationInstallFault) {
    assert!(
        INSTALL_FAULT.get() != Some(fault),
        "injected controlled text installation panic"
    );
}

#[derive(Default)]
pub(super) struct PreparedControlledTextContinuation {
    coordinates: Option<ControlledTextContinuationAuthority>,
    editors: Vec<Editor>,
    topology: Option<(
        crate::tree::PreparedControlledTextTopology,
        crate::tree::PreparedControlledTextTopology,
    )>,
}

pub(super) struct ControlledTextContinuationAuthority {
    source: WindowPublicationId,
    target: WindowPublicationId,
    window: AppWindowId,
    scope: fret_runtime::resource::ScopeId,
    epoch: fret_runtime::code_epoch::CodeEpoch,
    scale_factor: f32,
}

struct Editor {
    element: crate::GlobalElementId,
    owner: ViewPlacementBinding,
    source: NodeId,
    target: NodeId,
    allocation: *const crate::text_input::ControlledTextInput,
    revision: u64,
    focused: bool,
    composing: bool,
    timers: [Option<fret_runtime::TimerToken>; 2],
    clipboard_tokens: [Option<fret_runtime::ClipboardToken>; 2],
    routes: [Option<(TimerTarget, TimerTarget)>; 2],
    props: TextInputProps,
    binding: Option<UiHandlerBinding>,
    releases: Vec<fret_core::TextBlobId>,
}

fn exact_node(
    candidate: &DetachedWindowUiCandidate,
    element: crate::GlobalElementId,
) -> Option<NodeId> {
    let node = exact_record_node(candidate, element)?;
    candidate
        .tree
        .node_is_attached_to_layer_tree(node)
        .then_some(node)
}

fn exact_record_node(
    candidate: &DetachedWindowUiCandidate,
    element: crate::GlobalElementId,
) -> Option<NodeId> {
    let node = candidate.frame.instances.node_for_element(element)?;
    let retained = candidate.tree.node_element_record(node)?;
    let frame = candidate.frame.instances.get(node)?;
    (retained.element() == element
        && retained.kind() == KernelElementKind::TextInput
        && frame.element == element
        && matches!(&frame.instance, ElementInstance::TextInput(props) if props.controlled_value().is_some()))
        .then_some(node)
}

fn owner(
    candidate: &DetachedWindowUiCandidate,
    seeds: &HashMap<ViewPlacementId, ViewPlacementAuthoringSeed>,
    element: crate::GlobalElementId,
) -> Option<ViewPlacementBinding> {
    let placement = candidate
        .view_placement_elements
        .placement_for_element(element)?;
    let seed = seeds.get(&placement)?;
    (seed.binding.placement == placement).then_some(seed.binding)
}

fn compatible_focus(candidate: &DetachedWindowUiCandidate, node: NodeId) -> bool {
    compatible_ancestor_gates(candidate, node)
        && candidate
            .tree
            .interaction_patch_target_is_in_active_focus_layer(node)
}

fn compatible_ancestor_gates(candidate: &DetachedWindowUiCandidate, node: NodeId) -> bool {
    let mut ancestor = Some(node);
    while let Some(current) = ancestor {
        if candidate
            .frame
            .instances
            .get(current)
            .is_some_and(|record| !record.instance.allows_interaction_patch_descendant())
        {
            return false;
        }
        ancestor = candidate.tree.node_parent_in_layer_tree(current);
    }
    true
}

fn in_virtual_row(candidate: &DetachedWindowUiCandidate, node: NodeId) -> bool {
    let mut ancestor = candidate.tree.node_parent_in_layer_tree(node);
    while let Some(current) = ancestor {
        if candidate
            .frame
            .instances
            .get(current)
            .is_some_and(|record| matches!(record.instance, ElementInstance::VirtualList(_)))
        {
            return true;
        }
        ancestor = candidate.tree.node_parent_in_layer_tree(current);
    }
    false
}

fn timer_destination(route: TimerTarget, editor: &Editor) -> Option<TimerTarget> {
    match route {
        TimerTarget::Node(node) if node == editor.source => Some(TimerTarget::Node(editor.target)),
        TimerTarget::Element(element) if element == editor.element => Some(route),
        _ => None,
    }
}

impl PreparedControlledTextContinuation {
    /// Captured immediately before Runtime takes exclusive Application authority. Its prepared
    /// transaction retains that borrow until installation and retirement have completed.
    pub(super) fn authenticate(
        app: &Application,
        source: &WindowUiPublication,
        target: &DetachedWindowUiPublication,
    ) -> Result<ControlledTextContinuationAuthority, AuthoringError> {
        if source.id == target.id
            || source.platform_window != target.platform_window
            || source.window_scope != target.window_scope
            || app.window_scope_for_platform_window(source.platform_window)? != source.window_scope
            || app.window_publication_head(source.window_scope)? != Some(source.id)
            || target.code_epoch != app.code_epoch()
        {
            return Err(AuthoringError::ControlledTextContinuationRejected {
                window: target.platform_window,
            });
        }
        Ok(ControlledTextContinuationAuthority {
            source: source.id,
            target: target.id,
            window: source.platform_window,
            scope: source.window_scope,
            epoch: app.code_epoch(),
            scale_factor: source
                .candidate
                .tree
                .controlled_text_layout_scale()
                .unwrap_or(0.0),
        })
    }

    pub(super) fn prepare(
        authority: ControlledTextContinuationAuthority,
        source: &WindowUiPublication,
        target: &mut DetachedWindowUiPublication,
    ) -> Result<Self, AuthoringError> {
        let window = target.platform_window;
        let rejected = || AuthoringError::ControlledTextContinuationRejected { window };
        if source.id != authority.source
            || target.id != authority.target
            || source.platform_window != authority.window
            || target.platform_window != authority.window
            || source.window_scope != authority.scope
            || target.window_scope != authority.scope
            || target.code_epoch != authority.epoch
            || !source
                .candidate
                .tree
                .controlled_text_window_matches(authority.window)
            || !target
                .candidate
                .tree
                .controlled_text_window_matches(authority.window)
        {
            return Err(rejected());
        }
        let mut editors = Vec::new();
        for (source_node, record) in source.candidate.frame.instances.iter() {
            let Some(input) = source.candidate.tree.controlled_text_state(source_node) else {
                continue;
            };
            if input.is_cold_staging() {
                continue;
            }
            let element = record.element;
            let matched = (|| {
                if source.code_epoch != target.code_epoch
                    || exact_node(&source.candidate, element) != Some(source_node)
                    || in_virtual_row(&source.candidate, source_node)
                    || !input.can_continue()
                {
                    return None;
                }
                let target_node = exact_node(&target.candidate, element)?;
                let provenance = source
                    .interaction_targets
                    .transferable_provenance(element)?;
                if target.interaction_targets.transferable_provenance(element) != Some(provenance)
                    || in_virtual_row(&target.candidate, target_node)
                {
                    return None;
                }
                let owner = owner(
                    &source.candidate,
                    &source.placement_authoring_seeds,
                    element,
                )?;
                if self::owner(
                    &target.candidate,
                    &target.placement_authoring_seeds,
                    element,
                ) != Some(owner)
                {
                    return None;
                }
                let target_record = target.candidate.frame.instances.get(target_node)?;
                let ElementInstance::TextInput(props) = &target_record.instance else {
                    return None;
                };
                if props.controlled_value()?.as_ref() != input.base_text()
                    || (input.composing() && props.read_only)
                {
                    return None;
                }
                let focused = source.candidate.tree.focus() == Some(source_node);
                if focused
                    && (!props.enabled
                        || !props.focusable
                        || !compatible_focus(&target.candidate, target_node))
                {
                    return None;
                }
                Some((target_node, owner, props.clone(), focused))
            })();
            let Some((target_node, owner, props, focused)) = matched else {
                // Removing/replacing live composition or a gesture needs a declared host outcome.
                if input.composing()
                    || !input.can_continue()
                    || input.timers().iter().any(Option::is_some)
                    || input.clipboard_tokens().iter().any(Option::is_some)
                {
                    return Err(rejected());
                }
                continue;
            };
            if input.composing() && !focused {
                return Err(rejected());
            }
            let binding = target.candidate.tree.text_edit_handler_for_element(element);
            if binding.is_some_and(|binding| {
                binding.target() != element
                    || binding.runtime_binding().publication_id() != target.id
                    || binding.runtime_binding().kind() != TEXT_EDIT_HANDLER_KIND
            }) || (props.enabled && !props.read_only && binding.is_none())
            {
                return Err(rejected());
            }
            if !target.candidate.tree.stage_controlled_text(target_node)
                || !target
                    .candidate
                    .tree
                    .controlled_text_state(target_node)
                    .is_some_and(crate::text_input::ControlledTextInput::is_cold_staging)
                || editors.iter().any(|editor: &Editor| {
                    editor.source == source_node || editor.target == target_node
                })
            {
                return Err(rejected());
            }
            let mut releases = Vec::new();
            releases
                .try_reserve_exact(input.pending_release_count().saturating_add(5))
                .map_err(|_| AuthoringError::PublicationCapacity)?;
            let mut editor = Editor {
                element,
                owner,
                source: source_node,
                target: target_node,
                allocation: input,
                revision: input.revision(),
                focused,
                composing: input.composing(),
                timers: input.timers(),
                clipboard_tokens: input.clipboard_tokens(),
                props,
                binding,
                releases,
                routes: [None; 2],
            };
            if editor.timers[0].is_some() && editor.timers[0] == editor.timers[1] {
                return Err(rejected());
            }
            for (index, token) in editor.timers.into_iter().enumerate() {
                let Some(token) = token else { continue };
                let route = source
                    ._element_state
                    .controlled_text_timer_target(token)
                    .ok_or_else(rejected)?;
                let destination = timer_destination(route, &editor).ok_or_else(rejected)?;
                if target
                    .element_state
                    .controlled_text_timer_target(token)
                    .is_some()
                    || editors
                        .iter()
                        .any(|prior| prior.timers.contains(&Some(token)))
                {
                    return Err(rejected());
                }
                editor.routes[index] = Some((route, destination));
            }
            editors
                .try_reserve(1)
                .map_err(|_| AuthoringError::PublicationCapacity)?;
            editors.push(editor);
        }
        if editors.is_empty() {
            return Ok(Self::default());
        }
        target
            .element_state
            .reserve_controlled_text_timers(editors.len().saturating_mul(2))
            .map_err(|_| AuthoringError::PublicationCapacity)?;
        if !editors.is_empty()
            && (!authority.scale_factor.is_finite() || authority.scale_factor <= 0.0)
        {
            return Err(rejected());
        }
        Ok(Self {
            coordinates: Some(authority),
            topology: Some((
                source
                    .candidate
                    .tree
                    .prepare_controlled_text_topology()
                    .map_err(|_| AuthoringError::PublicationCapacity)?,
                target
                    .candidate
                    .tree
                    .prepare_controlled_text_topology()
                    .map_err(|_| AuthoringError::PublicationCapacity)?,
            )),
            editors,
        })
    }

    /// Validate the whole batch before taking any source editor or timer route.
    pub(super) fn validate(
        &self,
        source: &WindowUiPublication,
        target: &WindowUiPublication,
    ) -> Result<(), ()> {
        let Some(c) = &self.coordinates else {
            return Ok(());
        };
        let Some((source_topology, target_topology)) = &self.topology else {
            return Err(());
        };
        if !source_topology.is_current(&source.candidate.tree)
            || !target_topology.is_current(&target.candidate.tree)
        {
            return Err(());
        }
        if source.id != c.source
            || target.id != c.target
            || source.platform_window != c.window
            || target.platform_window != c.window
            || source.window_scope != c.scope
            || target.window_scope != c.scope
            || target.code_epoch != c.epoch
            || !source
                .candidate
                .tree
                .controlled_text_window_matches(c.window)
            || !target
                .candidate
                .tree
                .controlled_text_window_matches(c.window)
        {
            return Err(());
        }
        for editor in &self.editors {
            let input = source
                .candidate
                .tree
                .controlled_text_state(editor.source)
                .ok_or(())?;
            let target_input = target
                .candidate
                .tree
                .controlled_text_state(editor.target)
                .ok_or(())?;
            if source.code_epoch != c.epoch
                || !std::ptr::eq(input, editor.allocation)
                || input.revision() != editor.revision
                || !input.can_continue()
                || input.composing() != editor.composing
                || input.timers() != editor.timers
                || input.clipboard_tokens() != editor.clipboard_tokens
                || input.base_text() != editor.props.controlled_value().ok_or(())?.as_ref()
                || input.pending_release_count().saturating_add(5) > editor.releases.capacity()
                || !target_input.is_cold_staging()
                || exact_record_node(&source.candidate, editor.element) != Some(editor.source)
                || exact_record_node(&target.candidate, editor.element) != Some(editor.target)
                || owner(
                    &source.candidate,
                    &source.placement_authoring_seeds,
                    editor.element,
                ) != Some(editor.owner)
                || owner(
                    &target.candidate,
                    &target.placement_authoring_seeds,
                    editor.element,
                ) != Some(editor.owner)
                || source
                    .interaction_targets
                    .transferable_provenance(editor.element)
                    .is_none()
                || source
                    .interaction_targets
                    .transferable_provenance(editor.element)
                    != target
                        .interaction_targets
                        .transferable_provenance(editor.element)
                || target
                    .candidate
                    .tree
                    .text_edit_handler_for_element(editor.element)
                    != editor.binding
                || (source.candidate.tree.focus() == Some(editor.source)) != editor.focused
                || (editor.focused && !compatible_ancestor_gates(&target.candidate, editor.target))
            {
                return Err(());
            }
            for (token, routes) in editor.timers.into_iter().zip(editor.routes) {
                let (token, expected) = match (token, routes) {
                    (None, None) => continue,
                    (Some(token), Some((expected, _))) => (token, expected),
                    _ => return Err(()),
                };
                if source._element_state.controlled_text_timer_target(token) != Some(expected)
                    || target
                        ._element_state
                        .controlled_text_timer_target(token)
                        .is_some()
                {
                    return Err(());
                }
            }
        }
        Ok(())
    }

    pub(super) fn apply(
        self,
        source: &mut WindowUiPublication,
        target: &mut WindowUiPublication,
    ) -> Result<(), ()> {
        self.validate(source, target)?;
        let needs_layout = !self.editors.is_empty();
        #[cfg(test)]
        if needs_layout {
            check_install_fault(TextContinuationInstallFault::BeforeFirstMove);
        }
        for editor in self.editors {
            let input = source
                .candidate
                .tree
                .take_controlled_text(editor.source)
                .ok_or(())?;
            if let Err(input) = target
                .candidate
                .tree
                .install_controlled_text(editor.target, input)
            {
                std::mem::forget(input);
                return Err(());
            }
            #[cfg(test)]
            check_install_fault(TextContinuationInstallFault::AfterFirstMove);
            // Keep the moved Box in its product even if geometry invalidation/configuration panics.
            target.candidate.tree.continue_controlled_text(
                editor.target,
                editor.props,
                editor.binding,
                editor.releases,
            )?;
            for (token, routes) in editor.timers.into_iter().zip(editor.routes) {
                if let (Some(token), Some((_, destination))) = (token, routes) {
                    source._element_state.move_controlled_text_timer(
                        &mut target._element_state,
                        token,
                        destination,
                    );
                }
            }
            if editor.focused {
                target
                    .candidate
                    .tree
                    .restore_controlled_text_focus(editor.target, editor.composing);
            }
        }
        if needs_layout {
            target.candidate.controlled_text_layout_pending =
                self.coordinates.map(|c| c.scale_factor);
        }
        Ok(())
    }
}
