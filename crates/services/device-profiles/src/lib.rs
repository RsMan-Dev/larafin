//! services/device-profiles: the DeviceProfile each client reported, kept per device for the streams that adapt to it.

mod profile;

pub use profile::{load, store, supports};
