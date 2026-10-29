use super::super::*;
use crate::layout_engine::{AvailableSpaceKind, LayoutEngineSolveReason};

#[derive(Debug, Clone, Default)]
pub struct UiDebugLayoutEngineMeasureHotspot {
    pub node: NodeId,
    pub measure_time: Duration,
    pub calls: u64,
    pub cache_hits: u64,
    pub element: Option<GlobalElementId>,
    pub element_kind: Option<&'static str>,
    pub top_children: Vec<UiDebugLayoutEngineMeasureChildHotspot>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct UiDebugLayoutEngineMeasureChildHotspot {
    pub child: NodeId,
    pub measure_time: Duration,
    pub calls: u64,
    pub element: Option<GlobalElementId>,
    pub element_kind: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct UiDebugLayoutDirtyDescendant {
    pub node: NodeId,
    pub element: Option<GlobalElementId>,
    pub element_kind: Option<&'static str>,
    pub element_path: Option<String>,
    pub subtree_layout_dirty_count: u32,
    pub source_root: Option<NodeId>,
    pub source: Option<UiDebugInvalidationSource>,
    pub detail: Option<UiDebugInvalidationDetail>,
}

#[derive(Debug, Clone)]
pub struct UiDebugLayoutRequestBuildRoot {
    pub root: NodeId,
    pub root_kind: &'static str,
    pub root_element: Option<GlobalElementId>,
    pub root_element_kind: Option<&'static str>,
    pub root_element_path: Option<String>,
    pub elapsed: Duration,
    pub mode: &'static str,
    pub had_layout_engine_node: bool,
    pub layout_invalidated: bool,
    pub subtree_layout_dirty: bool,
    pub subtree_layout_dirty_count: u32,
    pub descendant_layout_dirty_count: u32,
    pub needs_layout: bool,
    pub is_translation_only: bool,
    pub nodes_marked_seen: u32,
    pub dirty_descendants: Vec<UiDebugLayoutDirtyDescendant>,
}

#[derive(Debug, Clone)]
pub struct UiDebugLayoutRootApply {
    pub root: NodeId,
    pub root_kind: &'static str,
    pub root_element: Option<GlobalElementId>,
    pub root_element_kind: Option<&'static str>,
    pub root_element_path: Option<String>,
    pub elapsed: Duration,
    pub mode: &'static str,
    pub layout_invalidated: bool,
    pub subtree_layout_dirty: bool,
    pub subtree_layout_dirty_count: u32,
    pub nodes_visited: u32,
    pub nodes_performed: u32,
    pub clean_geometry_apply_nodes: u32,
    pub clean_geometry_fallback_layouts: u32,
}

#[derive(Debug, Clone)]
pub struct UiDebugLayoutEngineSolve {
    pub root: NodeId,
    pub root_element: Option<GlobalElementId>,
    pub root_element_kind: Option<&'static str>,
    pub root_element_path: Option<String>,
    pub solve_time: Duration,
    pub solve_profile: Option<UiDebugLayoutEngineSolveProfile>,
    pub clean_geometry_solve_skip_rejection: Option<UiDebugCleanGeometrySolveSkipRejection>,
    pub measure_calls: u64,
    pub measure_cache_hits: u64,
    pub measure_time: Duration,
    pub top_measures: Vec<UiDebugLayoutEngineMeasureHotspot>,
}

#[derive(Debug, Clone)]
pub struct UiDebugCleanGeometrySolveSkipRejection {
    pub reason: &'static str,
    pub detail: Option<&'static str>,
    pub node: Option<NodeId>,
    pub element: Option<GlobalElementId>,
    pub element_kind: Option<&'static str>,
    pub element_path: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct UiDebugLayoutEngineSolveProfile {
    pub reason: &'static str,
    pub available_w_kind: &'static str,
    pub available_h_kind: &'static str,
    pub available_w: Option<f32>,
    pub available_h: Option<f32>,
    pub previous_available_w_kind: Option<&'static str>,
    pub previous_available_h_kind: Option<&'static str>,
    pub previous_available_w: Option<f32>,
    pub previous_available_h: Option<f32>,
    pub available_w_delta: Option<f32>,
    pub available_h_delta: Option<f32>,
    pub scale_factor: f32,
    pub previous_scale_factor: Option<f32>,
    pub scale_factor_delta: Option<f32>,
    pub previous_frame_delta: Option<u64>,
    pub batch_roots: u32,
    pub subtree_nodes: u32,
    pub flex_wrap_patch_time: Duration,
    pub flex_wrap_patch_visited_nodes: u32,
    pub flex_wrap_patch_wrap_nodes: u32,
    pub flex_wrap_patch_candidate_children: u32,
    pub flex_wrap_patch_probes: u32,
    pub flex_wrap_patch_mutations: u32,
    pub flex_wrap_patch_skipped_no_wrap_descendant: bool,
}

impl LayoutEngineSolveReason {
    fn as_str(self) -> &'static str {
        match self {
            Self::FirstSolve => "first_solve",
            Self::SameFrameSameKeyForced => "same_frame_same_key_forced",
            Self::SameFrameKeyChanged => "same_frame_key_changed",
            Self::NewFrameSameKey => "new_frame_same_key",
            Self::NewFrameKeyChanged => "new_frame_key_changed",
        }
    }
}

impl AvailableSpaceKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Definite => "definite",
            Self::MinContent => "min_content",
            Self::MaxContent => "max_content",
            Self::Unknown => "unknown",
        }
    }
}

impl From<crate::layout_engine::LayoutEngineSolveProfile> for UiDebugLayoutEngineSolveProfile {
    fn from(profile: crate::layout_engine::LayoutEngineSolveProfile) -> Self {
        Self {
            reason: profile.reason.as_str(),
            available_w_kind: profile.available_w_kind.as_str(),
            available_h_kind: profile.available_h_kind.as_str(),
            available_w: profile.available_w,
            available_h: profile.available_h,
            previous_available_w_kind: profile
                .previous_available_w_kind
                .map(AvailableSpaceKind::as_str),
            previous_available_h_kind: profile
                .previous_available_h_kind
                .map(AvailableSpaceKind::as_str),
            previous_available_w: profile.previous_available_w,
            previous_available_h: profile.previous_available_h,
            available_w_delta: profile.available_w_delta,
            available_h_delta: profile.available_h_delta,
            scale_factor: profile.scale_factor,
            previous_scale_factor: profile.previous_scale_factor,
            scale_factor_delta: profile.scale_factor_delta,
            previous_frame_delta: profile.previous_frame_delta,
            batch_roots: profile.batch_roots,
            subtree_nodes: profile.subtree_nodes,
            flex_wrap_patch_time: profile.flex_wrap_patch.elapsed,
            flex_wrap_patch_visited_nodes: profile.flex_wrap_patch.visited_nodes,
            flex_wrap_patch_wrap_nodes: profile.flex_wrap_patch.wrap_nodes,
            flex_wrap_patch_candidate_children: profile.flex_wrap_patch.candidate_children,
            flex_wrap_patch_probes: profile.flex_wrap_patch.probes,
            flex_wrap_patch_mutations: profile.flex_wrap_patch.mutations,
            flex_wrap_patch_skipped_no_wrap_descendant: profile
                .flex_wrap_patch
                .skipped_no_wrap_descendant,
        }
    }
}

#[derive(Debug, Clone)]
pub struct UiDebugLayoutHotspot {
    pub node: NodeId,
    pub element: Option<GlobalElementId>,
    pub element_kind: Option<&'static str>,
    pub element_path: Option<String>,
    pub widget_type: &'static str,
    pub inclusive_time: Duration,
    pub exclusive_time: Duration,
}

#[derive(Debug, Clone)]
pub struct UiDebugWidgetMeasureHotspot {
    pub node: NodeId,
    pub element: Option<GlobalElementId>,
    pub element_kind: Option<&'static str>,
    pub element_path: Option<String>,
    pub widget_type: &'static str,
    pub inclusive_time: Duration,
    pub exclusive_time: Duration,
}

#[derive(Debug, Clone)]
pub struct UiDebugPaintWidgetHotspot {
    pub node: NodeId,
    pub element: Option<GlobalElementId>,
    pub element_kind: Option<&'static str>,
    pub element_path: Option<String>,
    pub widget_type: &'static str,
    pub inclusive_time: Duration,
    pub exclusive_time: Duration,
    pub inclusive_scene_ops_delta: u32,
    pub exclusive_scene_ops_delta: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout_engine::{LayoutEngineFlexWrapPatchProfile, LayoutEngineSolveProfile};

    #[test]
    fn diagnostic_solve_profile_is_code_free_and_preserves_text_and_values() {
        let profile = LayoutEngineSolveProfile {
            reason: LayoutEngineSolveReason::NewFrameKeyChanged,
            available_w_kind: AvailableSpaceKind::Definite,
            available_h_kind: AvailableSpaceKind::Definite,
            available_w: Some(120.0),
            available_h: Some(70.0),
            previous_available_w_kind: Some(AvailableSpaceKind::Definite),
            previous_available_h_kind: Some(AvailableSpaceKind::Definite),
            previous_available_w: Some(100.0),
            previous_available_h: Some(40.0),
            available_w_delta: Some(20.0),
            available_h_delta: Some(30.0),
            scale_factor: 2.0,
            previous_scale_factor: Some(1.0),
            scale_factor_delta: Some(1.0),
            previous_frame_delta: Some(3),
            batch_roots: 2,
            subtree_nodes: 7,
            flex_wrap_patch: LayoutEngineFlexWrapPatchProfile {
                elapsed: Duration::from_micros(17),
                visited_nodes: 7,
                wrap_nodes: 3,
                candidate_children: 11,
                probes: 13,
                mutations: 5,
                skipped_no_wrap_descendant: true,
            },
        };
        assert!(profile.retained_product_is_code_free());

        let debug = UiDebugLayoutEngineSolveProfile::from(profile);
        assert_eq!(
            (
                debug.reason,
                debug.available_w_kind,
                debug.available_h_kind,
                debug.previous_available_w_kind,
                debug.previous_available_h_kind,
            ),
            (
                "new_frame_key_changed",
                "definite",
                "definite",
                Some("definite"),
                Some("definite"),
            )
        );
        assert_eq!(
            (
                debug.available_w,
                debug.available_h,
                debug.previous_available_w,
                debug.previous_available_h,
                debug.available_w_delta,
                debug.available_h_delta,
            ),
            (
                Some(120.0),
                Some(70.0),
                Some(100.0),
                Some(40.0),
                Some(20.0),
                Some(30.0)
            )
        );
        assert_eq!(
            (
                debug.scale_factor,
                debug.previous_scale_factor,
                debug.scale_factor_delta,
                debug.previous_frame_delta,
                debug.batch_roots,
                debug.subtree_nodes,
            ),
            (2.0, Some(1.0), Some(1.0), Some(3), 2, 7)
        );
        assert_eq!(
            (
                debug.flex_wrap_patch_time,
                debug.flex_wrap_patch_visited_nodes,
                debug.flex_wrap_patch_wrap_nodes,
                debug.flex_wrap_patch_candidate_children,
                debug.flex_wrap_patch_probes,
                debug.flex_wrap_patch_mutations,
                debug.flex_wrap_patch_skipped_no_wrap_descendant,
            ),
            (Duration::from_micros(17), 7, 3, 11, 13, 5, true)
        );

        for (reason, text) in [
            (LayoutEngineSolveReason::FirstSolve, "first_solve"),
            (
                LayoutEngineSolveReason::SameFrameSameKeyForced,
                "same_frame_same_key_forced",
            ),
            (
                LayoutEngineSolveReason::SameFrameKeyChanged,
                "same_frame_key_changed",
            ),
            (
                LayoutEngineSolveReason::NewFrameSameKey,
                "new_frame_same_key",
            ),
            (
                LayoutEngineSolveReason::NewFrameKeyChanged,
                "new_frame_key_changed",
            ),
        ] {
            let profile = LayoutEngineSolveProfile { reason, ..profile };
            assert!(profile.retained_product_is_code_free());
            assert_eq!(UiDebugLayoutEngineSolveProfile::from(profile).reason, text);
        }

        for (kind, text) in [
            (AvailableSpaceKind::Definite, "definite"),
            (AvailableSpaceKind::MinContent, "min_content"),
            (AvailableSpaceKind::MaxContent, "max_content"),
            (AvailableSpaceKind::Unknown, "unknown"),
        ] {
            let profile = LayoutEngineSolveProfile {
                available_w_kind: kind,
                available_h_kind: kind,
                previous_available_w_kind: Some(kind),
                previous_available_h_kind: Some(kind),
                ..profile
            };
            assert!(profile.retained_product_is_code_free());
            let debug = UiDebugLayoutEngineSolveProfile::from(profile);
            assert_eq!(debug.available_w_kind, text);
            assert_eq!(debug.available_h_kind, text);
            assert_eq!(debug.previous_available_w_kind, Some(text));
            assert_eq!(debug.previous_available_h_kind, Some(text));
        }

        let debug = UiDebugLayoutEngineSolveProfile::from(LayoutEngineSolveProfile {
            previous_available_w_kind: None,
            previous_available_h_kind: None,
            ..profile
        });
        assert_eq!(debug.previous_available_w_kind, None);
        assert_eq!(debug.previous_available_h_kind, None);
    }
}
