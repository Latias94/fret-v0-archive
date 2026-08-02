use fret_ui::ViewCx;
use fret_ui::window_subscription::WindowSubscriptionSource;

pub struct ExampleView;

pub fn allowed<S>(cx: &mut ViewCx<ExampleView>, source: S)
where
    S: WindowSubscriptionSource,
{
    cx.subscribe("events", source, |_view, event, _cx| {
        let _: S::Event = event;
    });
}
