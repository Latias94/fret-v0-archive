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

#[derive(Default)]
pub(crate) struct RetainedVirtualListHostMarker;

pub(crate) struct RetainedVirtualListHostCallbacks {
    pub key_at: RetainedVirtualListKeyAtFn,
    pub row: RetainedVirtualListRowFn,
    pub range_extractor: RetainedVirtualListRangeExtractor,
}

#[derive(Default)]
pub(crate) struct RetainedVirtualListKeepAliveState {
    pub by_key: HashMap<ItemKey, NodeId>,
    pub order: VecDeque<ItemKey>,
}
