//! The DeviceProfile each client sent, kept per device so the server can adapt to what it plays: stored on every
//! PlaybackInfo that carries one (refreshing it), and read where a stream is planned without one in hand. The memory
//! store keeps the copy read, so a stream reads the cache once, not per segment.

use laravel::cache;
use laravel::prelude::*;

use larafin_link::Links;
use larafin_stream_decision::DeviceProfile;

pub(crate) fn key(links: &Links, device: &str) -> String {
    format!("client.profile.{}", links.resolved(device))
}

/// Stores the device's profile as its PlaybackInfo carried it, for 3 hours, and the memory copy the streams read.
pub async fn store(device: &str, profile: &DeviceProfile) -> laravel::Result<()> {
    let links = laravel::resolve::<Links>().await?;
    let key = key(&links, device);
    cache::put(&key, profile.clone(), 3.hours()).await?;
    cache::store("memory")?.put(&key, profile.clone(), 3.hours()).await?;
    Ok(())
}

/// The device's stored profile: the memory copy first, else the cache, whose value is copied to memory.
pub async fn load(device: &str) -> laravel::Result<Option<DeviceProfile>> {
    let links = laravel::resolve::<Links>().await?;
    let key = key(&links, device);
    let memory = cache::store("memory")?;
    if let Some(profile) = memory.get::<DeviceProfile>(&key).await? {
        return Ok(Some(profile));
    }
    let stored: Option<DeviceProfile> = cache::get(&key).await?;
    if let Some(profile) = &stored {
        memory.put(&key, profile.clone(), 3.hours()).await?;
    }
    Ok(stored)
}

/// Whether the device's stored profile direct plays `codec` in the video profile and range given
/// (`larafin_stream_decision::supports`); false when no profile is stored for it.
pub async fn supports(device: &str, codec: &str, video_profile: &str, range: &str) -> laravel::Result<bool> {
    Ok(load(device).await?.is_some_and(|profile| larafin_stream_decision::supports(&profile, codec, video_profile, range)))
}
