//! services/server-info: what the server tells its clients about itself: its version, its public information, its receivers and the display preferences.

mod display_preferences;
mod public_info;
mod receivers;
mod version;

pub use display_preferences::{ClientFilter, show_display_preferences};
pub use public_info::{PublicInfo, public_info_of};
pub use receivers::{RECEIVERS, Receiver};
pub use version::VERSION;
