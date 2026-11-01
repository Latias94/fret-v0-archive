//! Shared, monotonic observation of the originally requested device.

use super::WgpuContext;
use crate::WgpuBackendError;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

// These encodings are independent of wgpu's DeviceLostReason discriminants.
const NO_LOSS_REPORTED: u8 = 0;
const DESTROYED: u8 = 1;
const UNKNOWN: u8 = 2;

fn report_loss(observation: &AtomicU8, reason: wgpu::DeviceLostReason) {
    let reported = match reason {
        wgpu::DeviceLostReason::Destroyed => DESTROYED,
        wgpu::DeviceLostReason::Unknown => UNKNOWN,
    };
    let _ = observation.compare_exchange(
        NO_LOSS_REPORTED,
        reported,
        Ordering::AcqRel,
        Ordering::Acquire,
    );
}

fn loss_reason(observation: &AtomicU8) -> Option<wgpu::DeviceLostReason> {
    match observation.load(Ordering::Acquire) {
        NO_LOSS_REPORTED => None,
        DESTROYED => Some(wgpu::DeviceLostReason::Destroyed),
        UNKNOWN => Some(wgpu::DeviceLostReason::Unknown),
        _ => unreachable!("device-loss observation has an explicit private encoding"),
    }
}

#[derive(Clone)]
pub(super) struct DeviceHealth {
    // Keep identity anchors outside the callback's Arc: the device owns its callback.
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    observation: Arc<AtomicU8>,
}

impl DeviceHealth {
    pub(super) fn new(device: &Arc<wgpu::Device>, queue: &Arc<wgpu::Queue>) -> Self {
        let observation = Arc::new(AtomicU8::new(NO_LOSS_REPORTED));
        let reported = Arc::clone(&observation);
        // Capture only the reason latch, never the device, queue, or owning context.
        device.set_device_lost_callback(move |reason, _message| {
            report_loss(&reported, reason);
        });
        Self {
            device: Arc::clone(device),
            queue: Arc::clone(queue),
            observation,
        }
    }
}

impl WgpuContext {
    /// Read the first reported reason without polling or consuming the observation.
    ///
    /// `None` means no loss has been reported; it does not certify physical device health.
    /// Clones observe the same reason. Raw handles must leave this context's callback installed.
    pub fn device_loss_reason(&self) -> Option<wgpu::DeviceLostReason> {
        loss_reason(&self.device_health.observation)
    }

    pub(crate) fn check_reported_device_health(&self) -> Result<(), WgpuBackendError> {
        // Native wgpu handle equality compares registry-local IDs, which can collide across
        // independent Instances. Authenticate the original owning allocations instead.
        if !Arc::ptr_eq(&self.device, &self.device_health.device)
            || !Arc::ptr_eq(&self.queue, &self.device_health.queue)
        {
            return Err(WgpuBackendError::DeviceIdentityChanged);
        }
        if let Some(reason) = self.device_loss_reason() {
            return Err(WgpuBackendError::DeviceLost { reason });
        }
        Ok(())
    }

    pub(crate) fn check_device_health(&self) -> Result<(), WgpuBackendError> {
        self.check_reported_device_health()?;
        let polled = self.device.poll(wgpu::PollType::Poll);
        // Poll may deliver the callback. A reported reason takes precedence over its result.
        self.check_reported_device_health()?;
        polled.map(|_| ()).map_err(WgpuBackendError::DevicePoll)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_device_loss_reason_sticks_and_reads_do_not_consume_it() {
        for first in [
            wgpu::DeviceLostReason::Destroyed,
            wgpu::DeviceLostReason::Unknown,
        ] {
            let observation = AtomicU8::new(NO_LOSS_REPORTED);
            assert_eq!(loss_reason(&observation), None);
            report_loss(&observation, first);
            for later in [
                wgpu::DeviceLostReason::Unknown,
                wgpu::DeviceLostReason::Destroyed,
            ] {
                report_loss(&observation, later);
                assert_eq!(loss_reason(&observation), Some(first));
                assert_eq!(loss_reason(&observation), Some(first));
            }
        }
    }
}
