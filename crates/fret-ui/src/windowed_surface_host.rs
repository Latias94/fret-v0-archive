use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use fret_core::NodeId;

use crate::ItemKey;
use crate::element::AnyElement;
use crate::elements::ElementContext;
use crate::virtual_list::VirtualRange;

pub(crate) type RetainedVirtualListKeyAtFn = Arc<dyn Fn(usize) -> ItemKey>;

pub(crate) type RetainedVirtualListRowFn =
    Arc<dyn for<'a> Fn(&mut ElementContext<'a>, usize) -> AnyElement>;

pub(crate) type RetainedVirtualListRangeExtractor = fn(VirtualRange) -> Vec<usize>;

pub(crate) struct RetainedVirtualListHostCallbacks {
    pub key_at: RetainedVirtualListKeyAtFn,
    pub row: RetainedVirtualListRowFn,
    pub range_extractor: RetainedVirtualListRangeExtractor,
}

#[derive(Default)]
pub(crate) struct RetainedVirtualListHostState {
    pub by_key: HashMap<ItemKey, NodeId>,
    pub order: VecDeque<ItemKey>,
}

impl RetainedVirtualListHostState {
    pub(crate) const fn retained_product_is_code_free(&self) -> bool {
        let Self {
            by_key: _,
            order: _,
        } = self;
        true
    }
}
