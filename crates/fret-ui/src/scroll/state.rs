use fret_core::{FrameId, Size};

use super::ScrollHandle;
use crate::element::ScrollAxis;
use crate::layout_constraints::{AvailableSpace, LayoutConstraints, LayoutSize};

const MAX_PROBES_PER_FRAME: usize = 8;

/// Sealed cross-frame mechanism state for one scroll element.
#[derive(Debug, Default, Clone)]
pub(crate) struct ScrollState {
    pub(crate) scroll_handle: ScrollHandle,
    pub(crate) intrinsic_measure_cache: Option<ScrollIntrinsicMeasureCache>,
    pub(crate) pending_extent_probe: bool,
    measure_probe_cache: ScrollFrameProbeCache,
    layout_probe_cache: ScrollFrameProbeCache,
    last_layout_probe: Size,
    probe_deferral: ScrollProbeDeferral,
}

impl ScrollState {
    pub(crate) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            scroll_handle,
            intrinsic_measure_cache,
            pending_extent_probe: _,
            measure_probe_cache,
            layout_probe_cache,
            last_layout_probe: _,
            probe_deferral,
        } = self;
        scroll_handle.retained_product_is_code_free()
            && intrinsic_measure_cache
                .as_ref()
                .is_none_or(ScrollIntrinsicMeasureCache::retained_product_is_code_free)
            && measure_probe_cache.retained_product_is_code_free()
            && layout_probe_cache.retained_product_is_code_free()
            && probe_deferral.retained_product_is_code_free()
    }

    pub(crate) fn measure_probe(
        &mut self,
        frame: FrameId,
        key: ScrollProbeCacheKey,
    ) -> Option<Size> {
        self.measure_probe_cache.get(frame, key)
    }

    pub(crate) fn cache_measure_probe(
        &mut self,
        frame: FrameId,
        key: ScrollProbeCacheKey,
        measured: Size,
    ) {
        self.measure_probe_cache
            .insert_or_replace_bounded(frame, key, measured);
    }

    pub(crate) fn layout_probe(
        &mut self,
        frame: FrameId,
        key: ScrollProbeCacheKey,
    ) -> Option<Size> {
        let cached = self.layout_probe_cache.get(frame, key);
        if let Some(cached) = cached {
            self.last_layout_probe = cached;
        }
        cached
    }

    pub(crate) fn last_layout_probe(&mut self, frame: FrameId) -> Option<Size> {
        self.layout_probe_cache.prepare_for_frame(frame);
        (self.last_layout_probe != Size::default()).then_some(self.last_layout_probe)
    }

    pub(crate) fn commit_layout_probe(
        &mut self,
        cache_entry: Option<(FrameId, ScrollProbeCacheKey)>,
        measured: Size,
    ) {
        if let Some((frame, key)) = cache_entry {
            self.layout_probe_cache
                .insert_or_replace_bounded(frame, key, measured);
        }
        self.last_layout_probe = measured;
    }

    pub(crate) fn probe_deferral(&self) -> ScrollProbeDeferral {
        self.probe_deferral
    }

    pub(crate) fn probe_deferral_mut(&mut self) -> &mut ScrollProbeDeferral {
        &mut self.probe_deferral
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScrollProbeCacheKey {
    avail_w: u64,
    avail_h: u64,
}

impl ScrollProbeCacheKey {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            avail_w: _,
            avail_h: _,
        } = self;
        true
    }

    pub(crate) fn from_available(available: LayoutSize<AvailableSpace>) -> Self {
        Self {
            avail_w: encode_available_space(available.width),
            avail_h: encode_available_space(available.height),
        }
    }
}

fn encode_available_space(space: AvailableSpace) -> u64 {
    match space {
        AvailableSpace::Definite(px) => px.0.to_bits() as u64,
        AvailableSpace::MinContent => 1 << 62,
        AvailableSpace::MaxContent => 2 << 62,
    }
}

#[derive(Debug, Default, Clone)]
struct ScrollFrameProbeCache {
    frame: FrameId,
    entries: Vec<(ScrollProbeCacheKey, Size)>,
}

impl ScrollFrameProbeCache {
    fn retained_product_is_code_free(&self) -> bool {
        let Self { frame: _, entries } = self;
        entries
            .iter()
            .all(|(key, _)| key.retained_product_is_code_free())
    }

    fn prepare_for_frame(&mut self, frame: FrameId) {
        if self.frame != frame {
            self.frame = frame;
            self.entries.clear();
        }
    }

    fn get(&mut self, frame: FrameId, key: ScrollProbeCacheKey) -> Option<Size> {
        self.prepare_for_frame(frame);
        self.entries
            .iter()
            .find_map(|(candidate, value)| (*candidate == key).then_some(*value))
    }

    fn insert_or_replace_bounded(&mut self, frame: FrameId, key: ScrollProbeCacheKey, value: Size) {
        self.prepare_for_frame(frame);
        if let Some((_, existing)) = self
            .entries
            .iter_mut()
            .find(|(candidate, _)| *candidate == key)
        {
            *existing = value;
            return;
        }
        if self.entries.len() >= MAX_PROBES_PER_FRAME {
            self.entries.remove(0);
        }
        self.entries.push((key, value));
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollProbeDeferralKind {
    #[default]
    None,
    Invalidation,
    Resize,
}

impl ScrollProbeDeferralKind {
    const fn retained_product_is_code_free(&self) -> bool {
        match self {
            Self::None | Self::Invalidation | Self::Resize => true,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct ScrollProbeDeferral {
    pub(crate) kind: ScrollProbeDeferralKind,
    pub(crate) stable_frames: u8,
    pub(crate) pending_invalidation_probe: bool,
}

impl ScrollProbeDeferral {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            kind,
            stable_frames: _,
            pending_invalidation_probe: _,
        } = self;
        kind.retained_product_is_code_free()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScrollIntrinsicMeasureCacheKey {
    avail_w: u64,
    avail_h: u64,
    axis: u8,
    probe_unbounded: bool,
    scale_bits: u32,
}

impl ScrollIntrinsicMeasureCacheKey {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            avail_w: _,
            avail_h: _,
            axis: _,
            probe_unbounded: _,
            scale_bits: _,
        } = self;
        true
    }

    pub(crate) fn from_layout(
        axis: ScrollAxis,
        constraints: LayoutConstraints,
        scale_factor: f32,
    ) -> Self {
        let probe = ScrollProbeCacheKey::from_available(constraints.available);
        Self {
            avail_w: probe.avail_w,
            avail_h: probe.avail_h,
            axis: match axis {
                ScrollAxis::X => 0,
                ScrollAxis::Y => 1,
                ScrollAxis::Both => 2,
            },
            probe_unbounded: matches!(constraints.available.width, AvailableSpace::MaxContent)
                || matches!(constraints.available.height, AvailableSpace::MaxContent),
            scale_bits: scale_factor.to_bits(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ScrollIntrinsicMeasureCache {
    pub(crate) key: ScrollIntrinsicMeasureCacheKey,
    pub(crate) max_child: Size,
}

impl ScrollIntrinsicMeasureCache {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self { key, max_child: _ } = self;
        key.retained_product_is_code_free()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fret_core::Px;

    fn constraints(width: AvailableSpace, height: AvailableSpace) -> LayoutConstraints {
        LayoutConstraints::new(LayoutSize::new(None, None), LayoutSize::new(width, height))
    }

    fn definite_key(index: usize) -> ScrollProbeCacheKey {
        ScrollProbeCacheKey::from_available(LayoutSize::new(
            AvailableSpace::Definite(Px(index as f32)),
            AvailableSpace::Definite(Px((index * 10) as f32)),
        ))
    }

    fn measured(index: usize) -> Size {
        Size::new(Px(index as f32), Px((index * 10) as f32))
    }

    #[test]
    fn cache_keys_encode_the_complete_layout_identity() {
        let definite_and_min = ScrollProbeCacheKey::from_available(LayoutSize::new(
            AvailableSpace::Definite(Px(12.5)),
            AvailableSpace::MinContent,
        ));
        let min_and_max = ScrollProbeCacheKey::from_available(LayoutSize::new(
            AvailableSpace::MinContent,
            AvailableSpace::MaxContent,
        ));

        assert_eq!(definite_and_min.avail_w, 12.5f32.to_bits() as u64);
        assert_eq!(definite_and_min.avail_h, 1 << 62);
        assert_eq!(min_and_max.avail_w, 1 << 62);
        assert_eq!(min_and_max.avail_h, 2 << 62);
        assert_ne!(definite_and_min, min_and_max);

        let unbounded = constraints(
            AvailableSpace::Definite(Px(120.0)),
            AvailableSpace::MaxContent,
        );
        let x = ScrollIntrinsicMeasureCacheKey::from_layout(ScrollAxis::X, unbounded, 1.0);
        let y = ScrollIntrinsicMeasureCacheKey::from_layout(ScrollAxis::Y, unbounded, 1.0);
        let scaled = ScrollIntrinsicMeasureCacheKey::from_layout(ScrollAxis::X, unbounded, 2.0);
        let bounded = ScrollIntrinsicMeasureCacheKey::from_layout(
            ScrollAxis::X,
            constraints(
                AvailableSpace::Definite(Px(120.0)),
                AvailableSpace::Definite(Px(240.0)),
            ),
            1.0,
        );

        assert_eq!(x.axis, 0);
        assert!(x.probe_unbounded);
        assert!(!bounded.probe_unbounded);
        assert_ne!(x, y);
        assert_ne!(x, scaled);
        assert_ne!(x, bounded);
    }

    #[test]
    fn probe_caches_replace_duplicates_and_evict_the_oldest_ninth_key() {
        let frame = FrameId(1);
        let mut state = ScrollState::default();
        let keys: Vec<_> = (0..=MAX_PROBES_PER_FRAME).map(definite_key).collect();

        for (index, key) in keys.iter().copied().enumerate() {
            let value = measured(index);
            state.cache_measure_probe(frame, key, value);
            state.commit_layout_probe(Some((frame, key)), value);
        }

        assert_eq!(state.measure_probe(frame, keys[0]), None);
        assert_eq!(state.layout_probe(frame, keys[0]), None);
        for (index, key) in keys.iter().copied().enumerate().skip(1) {
            assert_eq!(state.measure_probe(frame, key), Some(measured(index)));
            assert_eq!(state.layout_probe(frame, key), Some(measured(index)));
        }

        let replacement = Size::new(Px(999.0), Px(1_999.0));
        let newest = keys[MAX_PROBES_PER_FRAME];
        state.cache_measure_probe(frame, newest, replacement);
        state.commit_layout_probe(Some((frame, newest)), replacement);

        assert_eq!(state.measure_probe(frame, newest), Some(replacement));
        assert_eq!(state.layout_probe(frame, newest), Some(replacement));
        assert_eq!(
            state.measure_probe_cache.entries.len(),
            MAX_PROBES_PER_FRAME
        );
        assert_eq!(state.layout_probe_cache.entries.len(), MAX_PROBES_PER_FRAME);
        assert_eq!(state.measure_probe(frame, keys[1]), Some(measured(1)));
        assert_eq!(state.layout_probe(frame, keys[1]), Some(measured(1)));
    }

    #[test]
    fn layout_cache_hit_becomes_the_next_frame_extent_seed() {
        let frame = FrameId(1);
        let mut state = ScrollState::default();
        let first_key = definite_key(1);
        let second_key = definite_key(2);
        let first = measured(1);
        let second = measured(2);

        state.commit_layout_probe(Some((frame, first_key)), first);
        state.commit_layout_probe(Some((frame, second_key)), second);
        assert_eq!(state.last_layout_probe(frame), Some(second));

        assert_eq!(state.layout_probe(frame, first_key), Some(first));
        assert_eq!(state.last_layout_probe(FrameId(2)), Some(first));
    }
}
