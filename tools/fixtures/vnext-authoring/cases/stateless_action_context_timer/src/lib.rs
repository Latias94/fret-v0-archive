use std::time::Duration;

use fret_ui::StatelessActionCx;

pub fn timer_is_not_a_stateless_action_capability(cx: &mut StatelessActionCx<'_>) {
    let _ = cx.set_timer(Duration::ZERO, None);
}
