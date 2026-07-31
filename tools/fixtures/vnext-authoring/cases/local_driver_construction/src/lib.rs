use fret_runtime::execution::LocalDriver;

pub fn arbitrary_local_futures_cannot_enter_the_managed_lane() -> LocalDriver {
    LocalDriver::new(async {})
}
