use fret_ui::{ElementContext, GlobalElementId};

pub(in crate::imui) fn model_value_changed_for<T>(
    cx: &mut ElementContext<'_>,
    id: GlobalElementId,
    current: T,
) -> bool
where
    T: Clone + PartialEq + 'static,
{
    cx.state_for(
        id,
        || current.clone(),
        |previous| {
            let changed = previous != &current;
            if changed {
                *previous = current.clone();
            }
            changed
        },
    )
}
