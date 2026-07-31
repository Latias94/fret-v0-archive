use fret_runtime::execution::SendDriver;

pub fn arbitrary_send_futures_cannot_enter_the_managed_lane() -> SendDriver {
    SendDriver::new(async {})
}
