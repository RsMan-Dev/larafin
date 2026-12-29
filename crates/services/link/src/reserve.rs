//! The reserve a device's player holds past its position, and what that reserve pays for on the link.

use crate::links::Links;

/// The reserve, seconds, kept when a segment heavier than the rate decided is served.
const PAYABLE_KEEP: f64 = 10.0;

impl Links {
    /// The seconds the device's player holds past its position; None before its first report.
    pub fn reserve(&self, device: &str) -> Option<f64> {
        self.devices.held(&self.key(device))
    }

    /// The bits the device's reserve pays for on its link as measured now, `PAYABLE_KEEP` seconds kept; None when the link has no
    /// fresh measure.
    pub fn payable(&self, device: &str) -> Option<f64> {
        Some((self.reserve(device)? - PAYABLE_KEEP).max(0.0) * self.carries(device)?)
    }

    /// The bits per second the device's link carries as measured now; None without a fresh measure.
    pub fn carries(&self, device: &str) -> Option<f64> {
        self.devices.link_carries(&self.key(device))
    }

    /// The seconds the device's player fills to, once this stream has shown it.
    pub fn fills_to(&self, device: &str) -> Option<f64> {
        self.devices.fills_to(&self.key(device))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_never_measured_holds_no_reserve_and_pays_nothing() {
        let links = Links::default();
        assert_eq!(links.reserve("test-reserve-unmeasured"), None);
        assert_eq!(links.payable("test-reserve-unmeasured"), None);
    }

    #[test]
    fn a_device_never_measured_fills_to_nothing() {
        assert_eq!(Links::default().fills_to("test-fills-unmeasured"), None);
    }
}
