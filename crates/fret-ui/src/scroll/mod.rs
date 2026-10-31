use std::{
    cell::{Cell, RefCell},
    ops::Deref,
    rc::Rc,
};

use fret_core::{FrameId, Point, Px, Size};

mod state;

pub(crate) use state::{
    ScrollIntrinsicMeasureCache, ScrollIntrinsicMeasureCacheKey, ScrollProbeCacheKey,
    ScrollProbeDeferral, ScrollProbeDeferralKind, ScrollState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollStrategy {
    Start,
    Center,
    End,
    Nearest,
}

impl ScrollStrategy {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Start | Self::Center | Self::End | Self::Nearest => true,
        }
    }
}

#[derive(Debug, Default)]
struct ScrollHandleState {
    offset: Point,
    viewport: Size,
    content: Size,
    revision: u64,
}

impl ScrollHandleState {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            offset: _,
            viewport: _,
            content: _,
            revision: _,
        } = self;
        true
    }
}

/// A lightweight imperative handle for driving scroll state.
///
/// This is intentionally small and allocation-free to clone, so component-layer code can store it
/// and pass it back into declarative elements each frame.
#[derive(Debug, Default, Clone)]
pub struct ScrollHandle {
    state: Rc<RefCell<ScrollHandleState>>,
}

impl ScrollHandle {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self { state } = self;
        state
            .try_borrow()
            .is_ok_and(|state| state.retained_product_is_code_free())
    }

    pub(crate) fn binding_key(&self) -> usize {
        Rc::as_ptr(&self.state) as usize
    }

    pub(crate) fn bump_revision(&self) {
        let mut state = self.state.borrow_mut();
        state.revision = state.revision.saturating_add(1);
    }

    pub fn offset(&self) -> Point {
        self.state.borrow().offset
    }

    /// Monotonic revision counter that increments when the scroll offset changes via
    /// [`ScrollHandle::set_offset`] (or helpers that call it).
    ///
    /// The declarative runtime uses this to detect out-of-band scroll changes (e.g.
    /// component-driven "scroll into view") and invalidate the bound scroll nodes, even when the
    /// element instances themselves did not change.
    pub fn revision(&self) -> u64 {
        self.state.borrow().revision
    }

    pub fn max_offset(&self) -> Point {
        let state = self.state.borrow();
        Point::new(
            Px((state.content.width.0 - state.viewport.width.0).max(0.0)),
            Px((state.content.height.0 - state.viewport.height.0).max(0.0)),
        )
    }

    pub fn clamp_offset(&self, offset: Point) -> Point {
        let state = self.state.borrow();
        let max_x = (state.content.width.0 - state.viewport.width.0).max(0.0);
        let max_y = (state.content.height.0 - state.viewport.height.0).max(0.0);
        let clamp_x = state.viewport.width.0 > 0.0 && state.content.width.0 > 0.0;
        let clamp_y = state.viewport.height.0 > 0.0 && state.content.height.0 > 0.0;

        let x = offset.x.0.max(0.0);
        let y = offset.y.0.max(0.0);
        Point::new(
            Px(if clamp_x { x.min(max_x) } else { x }),
            Px(if clamp_y { y.min(max_y) } else { y }),
        )
    }

    #[track_caller]
    pub fn set_offset(&self, offset: Point) {
        let clamped = self.clamp_offset(offset);
        let mut state = self.state.borrow_mut();
        if (state.offset.x.0 - clamped.x.0).abs() <= 0.01
            && (state.offset.y.0 - clamped.y.0).abs() <= 0.01
        {
            return;
        }
        if crate::runtime_config::ui_runtime_config().debug_scroll_handle_set_offset
            && state.offset.y.0 > 0.01
            && clamped.y.0 <= 0.01
        {
            let loc = std::panic::Location::caller();
            eprintln!(
                "scroll_handle.set_offset -> clamped_to_top handle_key={} prev=({:.3},{:.3}) next=({:.3},{:.3}) caller={}::{}:{}",
                self.binding_key(),
                state.offset.x.0,
                state.offset.y.0,
                clamped.x.0,
                clamped.y.0,
                loc.file(),
                loc.line(),
                loc.column(),
            );
        }
        state.offset = clamped;
        state.revision = state.revision.saturating_add(1);
    }

    /// Internal offset setter used by the runtime during layout passes.
    ///
    /// Unlike [`ScrollHandle::set_offset`], this does **not** bump the handle revision because the
    /// runtime is already invalidating and recomputing layout/paint in the same frame.
    pub(crate) fn set_offset_internal(&self, offset: Point) {
        let clamped = self.clamp_offset(offset);
        self.state.borrow_mut().offset = clamped;
    }

    pub fn scroll_to_offset(&self, offset: Point) {
        self.set_offset(offset);
    }

    pub fn viewport_size(&self) -> Size {
        self.state.borrow().viewport
    }

    pub fn set_viewport_size(&self, viewport: Size) {
        let mut state = self.state.borrow_mut();
        let next = Size::new(
            Px(viewport.width.0.max(0.0)),
            Px(viewport.height.0.max(0.0)),
        );
        let mut changed = false;
        if state.viewport != next {
            state.viewport = next;
            changed = true;
        }

        let clamped = {
            let max_x = (state.content.width.0 - state.viewport.width.0).max(0.0);
            let max_y = (state.content.height.0 - state.viewport.height.0).max(0.0);
            let clamp_x = state.viewport.width.0 > 0.0 && state.content.width.0 > 0.0;
            let clamp_y = state.viewport.height.0 > 0.0 && state.content.height.0 > 0.0;

            let x = state.offset.x.0.max(0.0);
            let y = state.offset.y.0.max(0.0);
            Point::new(
                Px(if clamp_x { x.min(max_x) } else { x }),
                Px(if clamp_y { y.min(max_y) } else { y }),
            )
        };
        if (state.offset.x.0 - clamped.x.0).abs() > 0.01
            || (state.offset.y.0 - clamped.y.0).abs() > 0.01
        {
            state.offset = clamped;
            changed = true;
        }

        if changed {
            state.revision = state.revision.saturating_add(1);
        }
    }

    /// Internal viewport setter used by the runtime during layout passes.
    ///
    /// Unlike [`ScrollHandle::set_viewport_size`], this does **not** bump the handle revision
    /// because the runtime is already invalidating and recomputing layout/paint in the same frame.
    pub(crate) fn set_viewport_size_internal(&self, viewport: Size) {
        let mut state = self.state.borrow_mut();
        state.viewport = Size::new(
            Px(viewport.width.0.max(0.0)),
            Px(viewport.height.0.max(0.0)),
        );
        let max_x = (state.content.width.0 - state.viewport.width.0).max(0.0);
        let max_y = (state.content.height.0 - state.viewport.height.0).max(0.0);
        let clamp_x = state.viewport.width.0 > 0.0 && state.content.width.0 > 0.0;
        let clamp_y = state.viewport.height.0 > 0.0 && state.content.height.0 > 0.0;

        let x = state.offset.x.0.max(0.0);
        let y = state.offset.y.0.max(0.0);
        state.offset = Point::new(
            Px(if clamp_x { x.min(max_x) } else { x }),
            Px(if clamp_y { y.min(max_y) } else { y }),
        );
    }

    pub fn content_size(&self) -> Size {
        self.state.borrow().content
    }

    pub fn set_content_size(&self, content: Size) {
        let mut state = self.state.borrow_mut();
        let next = Size::new(Px(content.width.0.max(0.0)), Px(content.height.0.max(0.0)));
        let mut changed = false;
        if state.content != next {
            state.content = next;
            changed = true;
        }

        let clamped = {
            let max_x = (state.content.width.0 - state.viewport.width.0).max(0.0);
            let max_y = (state.content.height.0 - state.viewport.height.0).max(0.0);
            let clamp_x = state.viewport.width.0 > 0.0 && state.content.width.0 > 0.0;
            let clamp_y = state.viewport.height.0 > 0.0 && state.content.height.0 > 0.0;

            let x = state.offset.x.0.max(0.0);
            let y = state.offset.y.0.max(0.0);
            Point::new(
                Px(if clamp_x { x.min(max_x) } else { x }),
                Px(if clamp_y { y.min(max_y) } else { y }),
            )
        };
        if (state.offset.x.0 - clamped.x.0).abs() > 0.01
            || (state.offset.y.0 - clamped.y.0).abs() > 0.01
        {
            state.offset = clamped;
            changed = true;
        }

        if changed {
            state.revision = state.revision.saturating_add(1);
        }
    }

    /// Internal content-size setter used by the runtime during layout passes.
    ///
    /// Unlike [`ScrollHandle::set_content_size`], this does **not** bump the handle revision
    /// because the runtime is already invalidating and recomputing layout/paint in the same frame.
    pub(crate) fn set_content_size_internal(&self, content: Size) {
        let mut state = self.state.borrow_mut();
        state.content = Size::new(Px(content.width.0.max(0.0)), Px(content.height.0.max(0.0)));
        let max_x = (state.content.width.0 - state.viewport.width.0).max(0.0);
        let max_y = (state.content.height.0 - state.viewport.height.0).max(0.0);
        let clamp_x = state.viewport.width.0 > 0.0 && state.content.width.0 > 0.0;
        let clamp_y = state.viewport.height.0 > 0.0 && state.content.height.0 > 0.0;

        let x = state.offset.x.0.max(0.0);
        let y = state.offset.y.0.max(0.0);
        state.offset = Point::new(
            Px(if clamp_x { x.min(max_x) } else { x }),
            Px(if clamp_y { y.min(max_y) } else { y }),
        );
    }

    pub fn scroll_to_range_y(&self, start_y: Px, end_y: Px, strategy: ScrollStrategy) {
        let start_y = Px(start_y.0.max(0.0));
        let end_y = Px(end_y.0.max(start_y.0));

        let viewport_h = Px(self.viewport_size().height.0.max(0.0));
        if viewport_h.0 <= 0.0 {
            return;
        }

        let prev = self.offset();
        let view_top = prev.y;
        let view_bottom = Px(view_top.0 + viewport_h.0);

        let next_y = match strategy {
            ScrollStrategy::Start => start_y,
            ScrollStrategy::End => Px(end_y.0 - viewport_h.0),
            ScrollStrategy::Center => {
                let center = 0.5 * (start_y.0 + end_y.0);
                Px(center - 0.5 * viewport_h.0)
            }
            ScrollStrategy::Nearest => {
                if start_y.0 < view_top.0 {
                    start_y
                } else if end_y.0 > view_bottom.0 {
                    Px(end_y.0 - viewport_h.0)
                } else {
                    view_top
                }
            }
        };

        self.set_offset(Point::new(prev.x, next_y));
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum VirtualListScrollCommand {
    Offset(Point),
    Item {
        index: usize,
        strategy: ScrollStrategy,
    },
}

impl VirtualListScrollCommand {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::Offset(_) => true,
            Self::Item { strategy, .. } => strategy.retained_product_is_code_free(),
        }
    }
}

/// Monotonic identity for one explicit VirtualList command.
///
/// This identity is intentionally independent from [`ScrollHandle`] telemetry. A repeated command
/// with the same payload is still a new request, while viewport/content observations cannot mint
/// or replace it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VirtualListScrollCommandId {
    handle: u64,
    sequence: u64,
}

impl VirtualListScrollCommandId {
    fn initial() -> Self {
        thread_local! {
            static NEXT_HANDLE: Cell<u64> = const { Cell::new(1) };
        }

        let handle = NEXT_HANDLE.with(|next| {
            let handle = next.get();
            next.set(
                handle
                    .checked_add(1)
                    .expect("VirtualList scroll-handle identity space exhausted"),
            );
            handle
        });
        Self {
            handle,
            sequence: 0,
        }
    }

    fn next(self) -> Self {
        Self {
            handle: self.handle,
            sequence: self
                .sequence
                .checked_add(1)
                .expect("VirtualList command identity space exhausted"),
        }
    }

    pub(super) fn is_after(self, watermark: Self) -> bool {
        self.handle == watermark.handle && self.sequence > watermark.sequence
    }

    pub(super) fn shares_handle(self, other: Self) -> bool {
        self.handle == other.handle
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct VirtualListScrollCommandState {
    id: VirtualListScrollCommandId,
    command: VirtualListScrollCommand,
    consumed_frame_id: Option<FrameId>,
}

impl VirtualListScrollCommandState {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            id: _,
            command,
            consumed_frame_id: _,
        } = self;
        command.retained_product_is_code_free()
    }

    fn is_live_in(self, frame_id: FrameId) -> bool {
        self.consumed_frame_id
            .is_none_or(|consumed| consumed == frame_id)
    }
}

#[derive(Debug)]
struct VirtualListScrollHandleState {
    last_issued_command_id: VirtualListScrollCommandId,
    command: Option<VirtualListScrollCommandState>,
}

impl Default for VirtualListScrollHandleState {
    fn default() -> Self {
        Self {
            last_issued_command_id: VirtualListScrollCommandId::initial(),
            command: None,
        }
    }
}

impl VirtualListScrollHandleState {
    fn retained_product_is_code_free(&self) -> bool {
        let Self {
            last_issued_command_id: _,
            command,
        } = self;
        command
            .as_ref()
            .is_none_or(VirtualListScrollCommandState::retained_product_is_code_free)
    }
}

/// A scroll handle with VirtualList-specific programmatic scroll commands.
///
/// Mounted VirtualList geometry remains placement-owned. When one handle is shared by multiple
/// placements, commands are applied independently against each placement's viewport and extent
/// state; the underlying [`ScrollHandle`] values are only last-observed telemetry.
#[derive(Debug, Default, Clone)]
pub struct VirtualListScrollHandle {
    state: Rc<RefCell<VirtualListScrollHandleState>>,
    base_handle: ScrollHandle,
}

impl Deref for VirtualListScrollHandle {
    type Target = ScrollHandle;

    fn deref(&self) -> &Self::Target {
        &self.base_handle
    }
}

impl VirtualListScrollHandle {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self { state, base_handle } = self;
        state
            .try_borrow()
            .is_ok_and(|state| state.retained_product_is_code_free())
            && base_handle.retained_product_is_code_free()
    }

    pub fn new() -> Self {
        Self::default()
    }

    pub fn base_handle(&self) -> &ScrollHandle {
        &self.base_handle
    }

    #[track_caller]
    pub fn set_offset(&self, offset: Point) {
        let offset = self.base_handle.clamp_offset(offset);
        self.base_handle.set_offset_internal(offset);
        self.base_handle.bump_revision();
        let mut state = self.state.borrow_mut();
        let id = state.last_issued_command_id.next();
        state.last_issued_command_id = id;
        state.command = Some(VirtualListScrollCommandState {
            id,
            command: VirtualListScrollCommand::Offset(offset),
            consumed_frame_id: None,
        });
    }

    pub fn scroll_to_offset(&self, offset: Point) {
        self.set_offset(offset);
    }

    pub fn scroll_to_item(&self, index: usize, strategy: ScrollStrategy) {
        let next = VirtualListScrollCommand::Item { index, strategy };
        self.base_handle.bump_revision();
        let mut state = self.state.borrow_mut();
        let id = state.last_issued_command_id.next();
        state.last_issued_command_id = id;
        state.command = Some(VirtualListScrollCommandState {
            id,
            command: next,
            consumed_frame_id: None,
        });
    }

    pub fn scroll_to_index(&self, index: usize, strategy: ScrollStrategy) {
        self.scroll_to_item(index, strategy);
    }

    pub fn scroll_to_bottom(&self) {
        // Avoid relying on the runtime-driven `items_count` bookkeeping for "scroll to end".
        // The layout pass will clamp the requested index against the current list count.
        self.scroll_to_item(usize::MAX, ScrollStrategy::End);
    }

    pub(crate) fn deferred_scroll_to_item(&self) -> Option<(usize, ScrollStrategy)> {
        let state = self.state.borrow();
        let command = state.command?;
        if command.consumed_frame_id.is_some() {
            return None;
        }
        match command.command {
            VirtualListScrollCommand::Item { index, strategy } => Some((index, strategy)),
            VirtualListScrollCommand::Offset(_) => None,
        }
    }

    pub(crate) fn pending_command(
        &self,
        frame_id: FrameId,
    ) -> Option<(VirtualListScrollCommandId, VirtualListScrollCommand)> {
        self.state
            .borrow()
            .command
            .filter(|command| command.is_live_in(frame_id))
            .map(|command| (command.id, command.command))
    }

    pub(crate) fn current_command(
        &self,
    ) -> Option<(VirtualListScrollCommandId, VirtualListScrollCommand)> {
        self.state
            .borrow()
            .command
            .map(|command| (command.id, command.command))
    }

    pub(crate) fn current_command_id(&self) -> VirtualListScrollCommandId {
        self.state.borrow().last_issued_command_id
    }

    pub(crate) fn current_scroll_to_item_command(
        &self,
        frame_id: FrameId,
    ) -> Option<(usize, ScrollStrategy)> {
        match self.pending_command(frame_id)?.1 {
            VirtualListScrollCommand::Item { index, strategy } => Some((index, strategy)),
            VirtualListScrollCommand::Offset(_) => None,
        }
    }

    pub(crate) fn clear_deferred_scroll_to_item(&self, frame_id: FrameId) {
        if let Some((id, VirtualListScrollCommand::Item { .. })) = self.pending_command(frame_id) {
            self.acknowledge_command(id, frame_id);
        }
    }

    pub(crate) fn acknowledge_command(&self, id: VirtualListScrollCommandId, frame_id: FrameId) {
        let mut state = self.state.borrow_mut();
        if let Some(command) = state.command.as_mut()
            && command.id == id
            && command.is_live_in(frame_id)
        {
            command.consumed_frame_id = Some(frame_id);
        }
    }

    pub(crate) fn scroll_to_item_consumed_in_frame(&self, frame_id: FrameId) -> bool {
        self.state.borrow().command.is_some_and(|command| {
            matches!(command.command, VirtualListScrollCommand::Item { .. })
                && command.consumed_frame_id == Some(frame_id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_handle_clamps_offset_to_content_bounds() {
        let handle = ScrollHandle::default();
        handle.set_viewport_size(Size::new(Px(10.0), Px(10.0)));
        handle.set_content_size(Size::new(Px(20.0), Px(30.0)));

        handle.set_offset(Point::new(Px(-5.0), Px(999.0)));
        assert_eq!(handle.offset(), Point::new(Px(0.0), Px(20.0)));
    }

    #[test]
    fn scroll_handle_clamps_offset_when_content_shrinks_via_set_content_size() {
        let handle = ScrollHandle::default();
        handle.set_viewport_size(Size::new(Px(10.0), Px(10.0)));
        handle.set_content_size(Size::new(Px(10.0), Px(100.0)));
        handle.set_offset(Point::new(Px(0.0), Px(90.0)));

        handle.set_content_size(Size::new(Px(10.0), Px(50.0)));
        assert_eq!(handle.offset(), Point::new(Px(0.0), Px(40.0)));
    }

    #[test]
    fn scroll_handle_clamps_offset_when_viewport_grows_via_set_viewport_size() {
        let handle = ScrollHandle::default();
        handle.set_viewport_size(Size::new(Px(10.0), Px(10.0)));
        handle.set_content_size(Size::new(Px(10.0), Px(100.0)));
        handle.set_offset(Point::new(Px(0.0), Px(90.0)));

        handle.set_viewport_size(Size::new(Px(10.0), Px(50.0)));
        assert_eq!(handle.offset(), Point::new(Px(0.0), Px(50.0)));
    }

    #[test]
    fn scroll_handle_internal_setters_do_not_bump_revision() {
        let handle = ScrollHandle::default();
        let rev0 = handle.revision();

        handle.set_viewport_size_internal(Size::new(Px(10.0), Px(10.0)));
        handle.set_content_size_internal(Size::new(Px(20.0), Px(30.0)));
        handle.set_offset_internal(Point::new(Px(0.0), Px(5.0)));
        assert_eq!(handle.revision(), rev0);

        handle.set_viewport_size(Size::new(Px(11.0), Px(10.0)));
        assert_eq!(handle.revision(), rev0.saturating_add(1));
    }

    #[test]
    fn retained_inventory_fails_closed_while_scroll_state_is_borrowed() {
        let handle = ScrollHandle::default();
        assert!(handle.retained_product_is_code_free());

        let _borrow = handle.state.borrow_mut();
        assert!(!handle.retained_product_is_code_free());
    }

    #[test]
    fn normal_element_catalog_admission_keeps_live_scroll_borrow_failure_in_both_buffers() {
        let handle = ScrollHandle::default();
        let mut state = crate::elements::WindowElementState::default();
        state
            .prepare_detached_for_frame(FrameId(1))
            .resume_primary_if_panicked();
        state.with_scroll_state(crate::elements::GlobalElementId(1), |scroll| {
            scroll.scroll_handle = handle.clone();
        });
        for frame in [1, 2] {
            state
                .prepare_detached_for_frame(FrameId(frame))
                .resume_primary_if_panicked();
            assert!(state.retained_product_is_code_free());
            assert!(state.retained_product_is_code_free_for_normal_phase(None));
            let borrow = handle.state.borrow_mut();
            let mut normal_visits = 0;
            let mut full_visits = 0;
            assert!(
                !state.retained_product_is_code_free_with_catalog_visits(Some(&mut full_visits))
            );
            assert!(
                !state.retained_product_is_code_free_for_normal_phase(Some(&mut normal_visits))
            );
            assert_eq!(
                (full_visits, normal_visits),
                (0, 0),
                "borrow rejection precedes the catalogs"
            );
            drop(borrow);
            assert!(state.retained_product_is_code_free());
            assert!(state.retained_product_is_code_free_for_normal_phase(None));
        }
    }

    #[test]
    fn scroll_handle_revision_bumps_on_user_visible_clamps() {
        let handle = ScrollHandle::default();
        let rev0 = handle.revision();

        handle.set_viewport_size(Size::new(Px(10.0), Px(10.0)));
        let rev1 = handle.revision();
        assert!(rev1 > rev0);

        handle.set_content_size(Size::new(Px(10.0), Px(100.0)));
        let rev2 = handle.revision();
        assert!(rev2 > rev1);

        handle.set_offset(Point::new(Px(0.0), Px(90.0)));
        let rev3 = handle.revision();
        assert!(rev3 > rev2);

        // Clamp via shrink should bump the revision (observable offset change).
        handle.set_content_size(Size::new(Px(10.0), Px(50.0)));
        let rev4 = handle.revision();
        assert!(rev4 > rev3);
    }

    #[test]
    fn virtual_list_scroll_to_bottom_requests_end_sentinel() {
        let handle = VirtualListScrollHandle::default();
        handle.scroll_to_bottom();
        assert_eq!(
            handle.deferred_scroll_to_item(),
            Some((usize::MAX, ScrollStrategy::End))
        );
    }

    #[test]
    fn virtual_list_scroll_handle_inventory_recurses_and_fails_closed_while_borrowed() {
        let handle = VirtualListScrollHandle::new();
        handle.scroll_to_item(7, ScrollStrategy::Center);
        assert!(handle.retained_product_is_code_free());

        let _borrow = handle.state.borrow_mut();
        assert!(!handle.retained_product_is_code_free());
    }

    #[test]
    fn scroll_handle_scroll_to_range_nearest_keeps_range_visible() {
        let handle = ScrollHandle::default();
        handle.set_viewport_size(Size::new(Px(10.0), Px(10.0)));
        handle.set_content_size(Size::new(Px(10.0), Px(100.0)));

        handle.set_offset(Point::new(Px(0.0), Px(20.0)));
        handle.scroll_to_range_y(Px(25.0), Px(28.0), ScrollStrategy::Nearest);
        assert_eq!(handle.offset().y, Px(20.0));

        handle.scroll_to_range_y(Px(5.0), Px(8.0), ScrollStrategy::Nearest);
        assert_eq!(handle.offset().y, Px(5.0));

        handle.scroll_to_range_y(Px(95.0), Px(99.0), ScrollStrategy::Nearest);
        assert_eq!(handle.offset().y, Px(89.0));
    }

    #[test]
    fn virtual_list_scroll_to_item_reissue_mints_a_fresh_command_identity() {
        let handle = VirtualListScrollHandle::new();
        handle.set_viewport_size(Size::new(Px(10.0), Px(10.0)));
        handle.set_content_size(Size::new(Px(10.0), Px(100.0)));

        let initial_revision = handle.revision();
        handle.scroll_to_item(5, ScrollStrategy::Nearest);
        let first_rev = handle.revision();
        assert!(first_rev > initial_revision);

        // A repeated explicit call is a new command even when its payload is identical. Receiver
        // watermarks, rather than payload or base-handle telemetry, decide who may consume it.
        handle.clear_deferred_scroll_to_item(FrameId(1));
        handle.scroll_to_item(5, ScrollStrategy::Nearest);
        assert!(handle.revision() > first_rev);
    }

    #[test]
    fn virtual_list_base_handle_offset_is_telemetry_not_a_typed_command() {
        let handle = VirtualListScrollHandle::new();

        handle
            .base_handle()
            .set_offset(Point::new(Px(0.0), Px(40.0)));

        assert!(handle.pending_command(FrameId(1)).is_none());
    }

    #[test]
    fn virtual_list_typed_command_survives_unrelated_base_telemetry_revision() {
        let handle = VirtualListScrollHandle::new();
        handle.scroll_to_item(5, ScrollStrategy::Center);

        handle
            .base_handle()
            .set_viewport_size(Size::new(Px(10.0), Px(10.0)));

        assert_eq!(
            handle.current_scroll_to_item_command(FrameId(1)),
            Some((5, ScrollStrategy::Center))
        );
        handle.clear_deferred_scroll_to_item(FrameId(1));
        assert!(handle.deferred_scroll_to_item().is_none());
    }
}
