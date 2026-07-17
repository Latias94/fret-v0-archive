use fret_ui::{ElementContext, Invalidation};
use fret_ui_kit::adaptive::{DeviceShellMode, DeviceShellSwitchPolicy, device_shell_mode};

#[track_caller]
pub(crate) fn resolve_device_shell_mode(
    cx: &mut ElementContext<'_>,
    policy: DeviceShellSwitchPolicy,
) -> DeviceShellMode {
    device_shell_mode(cx, Invalidation::Layout, policy)
}

#[track_caller]
pub(crate) fn is_desktop_shell(
    cx: &mut ElementContext<'_>,
    desktop_min_width: fret_core::Px,
) -> bool {
    resolve_device_shell_mode(
        cx,
        DeviceShellSwitchPolicy::default().desktop_min_width(desktop_min_width),
    )
    .is_desktop()
}
