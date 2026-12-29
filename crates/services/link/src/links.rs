//! The state of every device's link, and the service that keeps it.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use laravel::container::singleton;

use crate::abr::SavedLink;
use crate::cuts::Cuts;
use crate::sending::Sending;
use crate::size::HeldSize;
use crate::video_rate::Held;
use crate::watch::Watch;

/// Every device's link in this process, one lock per field. A method takes them in this order and no other, or two methods
/// could each hold the lock the other waits for: `watches` first, then `caps`, `sending`, `cuts`, `sizes` and `held`, and
/// `aliases` last, which `sending` takes while it keys a device. `ended` and `saved` are never taken with another lock held.
/// `devices` is the adaptive bitrate's state, a leaf: it calls back into no field here, so it may be called whatever is held.
#[derive(Default)]
pub struct Links {
    pub(crate) watches: Mutex<HashMap<String, Watch>>,
    /// Device ids a client also goes by, to the id of its signed-in device: Jellyfin for Android TV signs in as one id and
    /// asks PlaybackInfo (so its stream URLs) under another, derived from the user.
    pub(crate) aliases: Mutex<HashMap<String, String>>,
    /// Play sessions whose stream must end: the player, failing on its next segment, starts again from PlaybackInfo.
    pub(crate) ended: Mutex<HashMap<String, Instant>>,
    pub(crate) caps: Mutex<HashMap<String, (i64, Instant)>>,
    /// Per device: the picture size its stream runs at, and the one its rate permits since when.
    pub(crate) sizes: Mutex<HashMap<String, HeldSize>>,
    /// Per device, the `Held` of its transcode (`video_rate`).
    pub(crate) held: Mutex<HashMap<String, Held>>,
    pub(crate) sending: Mutex<HashMap<String, Sending>>,
    pub(crate) cuts: Mutex<HashMap<String, Cuts>>,
    /// Each device's link in this process, and when it was last saved.
    pub(crate) saved: Mutex<HashMap<String, SavedLink>>,
    /// Each device's adaptive bitrate in this process: its measurement and the rules of its stream.
    pub devices: larafin_abr::Devices,
}

#[singleton]
async fn links() -> laravel::Result<Links> {
    Ok(Links::default())
}
