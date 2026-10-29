use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayoutEngineSolveReason {
    FirstSolve,
    SameFrameSameKeyForced,
    SameFrameKeyChanged,
    NewFrameSameKey,
    NewFrameKeyChanged,
}

impl LayoutEngineSolveReason {
    const fn retained_product_is_code_free(self) -> bool {
        match self {
            Self::FirstSolve
            | Self::SameFrameSameKeyForced
            | Self::SameFrameKeyChanged
            | Self::NewFrameSameKey
            | Self::NewFrameKeyChanged => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AvailableSpaceKind {
    Definite,
    MinContent,
    MaxContent,
    Unknown,
}

impl AvailableSpaceKind {
    const fn retained_product_is_code_free(self) -> bool {
        match self {
            Self::Definite | Self::MinContent | Self::MaxContent | Self::Unknown => true,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct LayoutEngineSolveProfile {
    pub(crate) reason: LayoutEngineSolveReason,
    pub(crate) available_w_kind: AvailableSpaceKind,
    pub(crate) available_h_kind: AvailableSpaceKind,
    pub(crate) available_w: Option<f32>,
    pub(crate) available_h: Option<f32>,
    pub(crate) previous_available_w_kind: Option<AvailableSpaceKind>,
    pub(crate) previous_available_h_kind: Option<AvailableSpaceKind>,
    pub(crate) previous_available_w: Option<f32>,
    pub(crate) previous_available_h: Option<f32>,
    pub(crate) available_w_delta: Option<f32>,
    pub(crate) available_h_delta: Option<f32>,
    pub(crate) scale_factor: f32,
    pub(crate) previous_scale_factor: Option<f32>,
    pub(crate) scale_factor_delta: Option<f32>,
    pub(crate) previous_frame_delta: Option<u64>,
    pub(crate) batch_roots: u32,
    pub(crate) subtree_nodes: u32,
    pub(crate) flex_wrap_patch: LayoutEngineFlexWrapPatchProfile,
}

impl LayoutEngineSolveProfile {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            reason,
            available_w_kind,
            available_h_kind,
            available_w,
            available_h,
            previous_available_w_kind,
            previous_available_h_kind,
            previous_available_w,
            previous_available_h,
            available_w_delta,
            available_h_delta,
            scale_factor,
            previous_scale_factor,
            scale_factor_delta,
            previous_frame_delta,
            batch_roots,
            subtree_nodes,
            flex_wrap_patch,
        } = self;
        let _: &LayoutEngineSolveReason = reason;
        let _: &AvailableSpaceKind = available_w_kind;
        let _: &AvailableSpaceKind = available_h_kind;
        let _: &Option<f32> = available_w;
        let _: &Option<f32> = available_h;
        let _: &Option<AvailableSpaceKind> = previous_available_w_kind;
        let _: &Option<AvailableSpaceKind> = previous_available_h_kind;
        let _: &Option<f32> = previous_available_w;
        let _: &Option<f32> = previous_available_h;
        let _: &Option<f32> = available_w_delta;
        let _: &Option<f32> = available_h_delta;
        let _: &f32 = scale_factor;
        let _: &Option<f32> = previous_scale_factor;
        let _: &Option<f32> = scale_factor_delta;
        let _: &Option<u64> = previous_frame_delta;
        let _: &u32 = batch_roots;
        let _: &u32 = subtree_nodes;
        let _: &LayoutEngineFlexWrapPatchProfile = flex_wrap_patch;

        reason.retained_product_is_code_free()
            && available_w_kind.retained_product_is_code_free()
            && available_h_kind.retained_product_is_code_free()
            && previous_available_w_kind
                .is_none_or(AvailableSpaceKind::retained_product_is_code_free)
            && previous_available_h_kind
                .is_none_or(AvailableSpaceKind::retained_product_is_code_free)
            && flex_wrap_patch.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct LayoutEngineFlexWrapPatchProfile {
    pub(crate) elapsed: Duration,
    pub(crate) visited_nodes: u32,
    pub(crate) wrap_nodes: u32,
    pub(crate) candidate_children: u32,
    pub(crate) probes: u32,
    pub(crate) mutations: u32,
    pub(crate) skipped_no_wrap_descendant: bool,
}

impl LayoutEngineFlexWrapPatchProfile {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            elapsed,
            visited_nodes,
            wrap_nodes,
            candidate_children,
            probes,
            mutations,
            skipped_no_wrap_descendant,
        } = self;
        let _: &Duration = elapsed;
        let _: &u32 = visited_nodes;
        let _: &u32 = wrap_nodes;
        let _: &u32 = candidate_children;
        let _: &u32 = probes;
        let _: &u32 = mutations;
        let _: &bool = skipped_no_wrap_descendant;
        true
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct LayoutEngineSolveProfileBase {
    pub(super) reason: LayoutEngineSolveReason,
    pub(super) available_w_kind: AvailableSpaceKind,
    pub(super) available_h_kind: AvailableSpaceKind,
    pub(super) available_w: Option<f32>,
    pub(super) available_h: Option<f32>,
    pub(super) previous_available_w_kind: Option<AvailableSpaceKind>,
    pub(super) previous_available_h_kind: Option<AvailableSpaceKind>,
    pub(super) previous_available_w: Option<f32>,
    pub(super) previous_available_h: Option<f32>,
    pub(super) available_w_delta: Option<f32>,
    pub(super) available_h_delta: Option<f32>,
    pub(super) scale_factor: f32,
    pub(super) previous_scale_factor: Option<f32>,
    pub(super) scale_factor_delta: Option<f32>,
    pub(super) previous_frame_delta: Option<u64>,
    pub(super) batch_roots: u32,
}
