use std::collections::HashMap;

use crate::ItemKey;

/// Code-free indexed measurements retained by the UI kernel.
///
/// The former third-party virtualizer stored estimate and key callbacks in its options. Fret only
/// needs stable keyed measurements and prefix-sum queries here, so retaining executable options
/// would make the Window state depend on patch-domain vtables without adding behavior.
#[derive(Clone, Debug, Default)]
pub(super) struct IndexedMeasurements {
    estimate: u32,
    gap: u32,
    padding_start: u32,
    keys: Vec<ItemKey>,
    index_by_key: HashMap<ItemKey, usize>,
    sizes: Vec<u32>,
    measured: Vec<bool>,
    sums: Fenwick,
    measured_by_key: HashMap<ItemKey, u32>,
}

impl IndexedMeasurements {
    pub(super) fn retained_product_is_code_free(&self) -> bool {
        let Self {
            estimate: _,
            gap: _,
            padding_start: _,
            keys: _,
            index_by_key: _,
            sizes: _,
            measured: _,
            sums,
            measured_by_key: _,
        } = self;
        sums.retained_product_is_code_free()
    }

    pub(super) fn count(&self) -> usize {
        self.sizes.len()
    }

    pub(super) fn configure(
        &mut self,
        count: usize,
        estimate: u32,
        gap: u32,
        padding_start: u32,
        retain_keyed_measurements: bool,
    ) {
        let rebuild_measurements =
            !retain_keyed_measurements || self.count() != count || self.estimate != estimate;
        let rebuild_sums = rebuild_measurements || self.gap != gap;
        if !rebuild_sums && self.padding_start == padding_start {
            return;
        }

        if !retain_keyed_measurements {
            self.measured_by_key.clear();
        }
        self.estimate = estimate;
        self.gap = gap;
        self.padding_start = padding_start;
        if rebuild_measurements {
            self.rebuild(count);
        } else if rebuild_sums {
            self.sums = Fenwick::from_sizes(&self.sizes, self.gap);
        }
    }

    pub(super) fn configure_with_keys(
        &mut self,
        count: usize,
        estimate: u32,
        gap: u32,
        padding_start: u32,
        retain_keyed_measurements: bool,
        keys: impl IntoIterator<Item = ItemKey>,
    ) {
        if !retain_keyed_measurements {
            self.measured_by_key.clear();
        }
        self.estimate = estimate;
        self.gap = gap;
        self.padding_start = padding_start;
        self.keys.clear();
        self.keys.extend(keys);
        self.rebuild_key_index();
        self.rebuild(count);
    }

    pub(super) fn configure_with_keyed_measurements(
        &mut self,
        count: usize,
        estimate: u32,
        gap: u32,
        padding_start: u32,
        mut key_at: impl FnMut(usize) -> Option<ItemKey>,
        mut measurement_at: impl FnMut(usize) -> u32,
    ) {
        self.estimate = estimate;
        self.gap = gap;
        self.padding_start = padding_start;
        self.keys.clear();
        self.index_by_key.clear();
        self.measured_by_key.clear();
        for index in 0..count {
            let cached_key = key_at(index);
            let key = cached_key.unwrap_or(index as ItemKey);
            if let Some(cached_key) = cached_key {
                self.keys.push(cached_key);
                self.index_by_key.entry(cached_key).or_insert(index);
            }
            self.measured_by_key.insert(key, measurement_at(index));
        }
        self.rebuild(count);
    }

    pub(super) fn configure_with_measurements(
        &mut self,
        count: usize,
        estimate: u32,
        gap: u32,
        padding_start: u32,
        measurements: impl IntoIterator<Item = Option<u32>>,
    ) {
        self.estimate = estimate;
        self.gap = gap;
        self.padding_start = padding_start;
        self.measured_by_key.clear();
        for (index, measurement) in measurements.into_iter().take(count).enumerate() {
            if let Some(measurement) = measurement {
                let key = self.key_for(index);
                self.measured_by_key.insert(key, measurement);
            }
        }
        self.rebuild(count);
    }

    pub(super) fn sync_keys(&mut self, keys: &[ItemKey]) {
        if self.keys == keys {
            return;
        }
        self.replace_keys(keys.iter().copied());
    }

    pub(super) fn keys_match(&self, keys: &[ItemKey]) -> bool {
        self.keys == keys
    }

    pub(super) fn replace_keys(&mut self, keys: impl IntoIterator<Item = ItemKey>) {
        let count = self.count();
        self.keys.clear();
        self.keys.extend(keys);
        self.rebuild_key_index();
        self.rebuild(count);
    }

    pub(super) fn replace_keys_without_index(&mut self, keys: impl IntoIterator<Item = ItemKey>) {
        self.keys.clear();
        self.keys.extend(keys);
        self.rebuild_key_index();
        self.sizes.clear();
        self.measured.clear();
        self.sums = Fenwick::default();
    }

    pub(super) fn reset_measurements(&mut self) {
        if self.measured_by_key.is_empty() {
            debug_assert!(!self.measured.iter().any(|measured| *measured));
            return;
        }
        let count = self.count();
        self.measured_by_key.clear();
        self.rebuild(count);
    }

    pub(super) fn total_size(&self) -> u64 {
        (self.padding_start as u64).saturating_add(self.sums.total())
    }

    pub(super) fn key_for(&self, index: usize) -> ItemKey {
        self.cached_key(index).unwrap_or(index as ItemKey)
    }

    pub(super) fn cached_key(&self, index: usize) -> Option<ItemKey> {
        self.keys.get(index).copied()
    }

    pub(super) fn cached_index(&self, key: ItemKey) -> Option<usize> {
        self.index_by_key.get(&key).copied()
    }

    fn rebuild_key_index(&mut self) {
        self.index_by_key.clear();
        self.index_by_key.reserve(self.keys.len());
        for (index, key) in self.keys.iter().copied().enumerate() {
            self.index_by_key.entry(key).or_insert(index);
        }
    }

    pub(super) fn item_size(&self, index: usize) -> Option<u32> {
        self.sizes.get(index).copied()
    }

    pub(super) fn is_measured(&self, index: usize) -> bool {
        self.measured.get(index).copied().unwrap_or(false)
    }

    pub(super) fn item_start(&self, index: usize) -> Option<u64> {
        (index < self.count())
            .then(|| (self.padding_start as u64).saturating_add(self.sums.prefix_sum(index)))
    }

    pub(super) fn item_end(&self, index: usize) -> Option<u64> {
        Some(
            self.item_start(index)?
                .saturating_add(self.item_size(index)? as u64),
        )
    }

    pub(super) fn index_at_offset(&self, offset: u64) -> Option<usize> {
        let count = self.count();
        if count == 0 {
            return None;
        }
        if offset < self.padding_start as u64 {
            return Some(0);
        }
        let offset = offset - self.padding_start as u64;
        Some(self.sums.lower_bound(offset).min(count - 1))
    }

    pub(super) fn measure(&mut self, index: usize, size: u32) {
        let key = self.key_for(index);
        let Some(current) = self.sizes.get_mut(index) else {
            return;
        };
        let previous = *current;
        *current = size;
        self.measured[index] = true;
        self.measured_by_key.insert(key, size);
        self.sums.add(index, size as i64 - previous as i64);
    }

    fn rebuild(&mut self, count: usize) {
        self.sizes.clear();
        self.measured.clear();
        self.sizes.reserve(count);
        self.measured.reserve(count);
        for index in 0..count {
            let key = self.key_for(index);
            if let Some(size) = self.measured_by_key.get(&key).copied() {
                self.sizes.push(size);
                self.measured.push(true);
            } else {
                self.sizes.push(self.estimate);
                self.measured.push(false);
            }
        }
        self.sums = Fenwick::from_sizes(&self.sizes, self.gap);
    }
}

/// Fenwick prefix-sum index adapted from `virtualizer` 0.4.0 (MIT OR Apache-2.0).
#[derive(Clone, Debug, Default)]
struct Fenwick {
    tree: Vec<u64>,
    total: u64,
    max_bit: usize,
}

impl Fenwick {
    const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            tree: _,
            total: _,
            max_bit: _,
        } = self;
        true
    }
}

impl Fenwick {
    fn from_sizes(sizes: &[u32], gap: u32) -> Self {
        let count = sizes.len();
        let mut tree = vec![0_u64; count + 1];
        let mut total = 0_u64;
        let gap = gap as u64;
        for index in 1..=count {
            let value =
                (sizes[index - 1] as u64).saturating_add(if index < count { gap } else { 0 });
            total = total.saturating_add(value);
            tree[index] = tree[index].saturating_add(value);
            let parent = index + least_significant_bit(index);
            if parent <= count {
                tree[parent] = tree[parent].saturating_add(tree[index]);
            }
        }
        Self {
            tree,
            total,
            max_bit: highest_power_of_two_at_most(count),
        }
    }

    fn len(&self) -> usize {
        self.tree.len().saturating_sub(1)
    }

    fn add(&mut self, index: usize, delta: i64) {
        let count = self.len();
        if index >= count || delta == 0 {
            return;
        }
        if delta > 0 {
            self.total = self.total.saturating_add(delta as u64);
        } else {
            self.total = self.total.saturating_sub(delta.unsigned_abs());
        }

        let mut cursor = index + 1;
        while cursor <= count {
            let next = (self.tree[cursor] as i128) + (delta as i128);
            debug_assert!(next >= 0, "Fenwick prefix sum underflow");
            self.tree[cursor] = next.clamp(0, u64::MAX as i128) as u64;
            cursor += least_significant_bit(cursor);
        }
    }

    fn prefix_sum(&self, count: usize) -> u64 {
        let mut cursor = count.min(self.len());
        let mut sum = 0_u64;
        while cursor > 0 {
            sum = sum.saturating_add(self.tree[cursor]);
            cursor &= cursor - 1;
        }
        sum
    }

    fn total(&self) -> u64 {
        self.total
    }

    /// Returns the number of item extents whose prefix sum is at most `target`.
    fn lower_bound(&self, mut target: u64) -> usize {
        let count = self.len();
        let mut index = 0_usize;
        let mut bit = self.max_bit;
        while bit != 0 {
            let next = index + bit;
            if next <= count && self.tree[next] <= target {
                target -= self.tree[next];
                index = next;
            }
            bit >>= 1;
        }
        index
    }
}

fn least_significant_bit(value: usize) -> usize {
    value & value.wrapping_neg()
}

fn highest_power_of_two_at_most(value: usize) -> usize {
    if value == 0 {
        return 0;
    }
    1_usize << (usize::BITS - 1 - value.leading_zeros())
}

#[cfg(test)]
mod tests {
    use super::IndexedMeasurements;

    #[test]
    fn indexed_measurements_preserve_sizes_by_key_across_reorder() {
        let mut measurements = IndexedMeasurements::default();
        measurements.configure(3, 10, 2, 5, true);
        measurements.sync_keys(&[10, 20, 30]);
        measurements.measure(1, 25);

        measurements.sync_keys(&[20, 10, 30]);

        assert_eq!(measurements.item_size(0), Some(25));
        assert!(measurements.is_measured(0));
        assert_eq!(measurements.item_size(1), Some(10));
        assert!(!measurements.is_measured(1));
    }

    #[test]
    fn indexed_measurements_rebuild_the_exact_key_index_with_first_duplicate_semantics() {
        let mut measurements = IndexedMeasurements::default();
        measurements.configure(4, 10, 0, 0, true);
        measurements.sync_keys(&[30, 10, 30, 20]);

        assert_eq!(measurements.cached_index(30), Some(0));
        assert_eq!(measurements.cached_index(20), Some(3));

        measurements.sync_keys(&[20, 30, 10, 40]);

        assert_eq!(measurements.cached_index(30), Some(1));
        assert_eq!(measurements.cached_index(40), Some(3));
        assert_eq!(measurements.cached_index(99), None);
    }

    #[test]
    fn indexed_measurements_include_padding_and_gaps_in_prefix_queries() {
        let mut measurements = IndexedMeasurements::default();
        measurements.configure(3, 10, 2, 5, true);

        assert_eq!(measurements.total_size(), 39);
        assert_eq!(measurements.item_start(0), Some(5));
        assert_eq!(measurements.item_start(1), Some(17));
        assert_eq!(measurements.item_start(2), Some(29));
        assert_eq!(measurements.index_at_offset(16), Some(0));
        assert_eq!(measurements.index_at_offset(17), Some(1));

        measurements.measure(1, 20);
        assert_eq!(measurements.total_size(), 49);
        assert_eq!(measurements.item_start(2), Some(39));

        measurements.configure(3, 10, 4, 9, true);
        assert_eq!(measurements.item_size(1), Some(20));
        assert!(measurements.is_measured(1));
        assert_eq!(measurements.total_size(), 57);
        assert_eq!(measurements.item_start(2), Some(47));
    }
}
