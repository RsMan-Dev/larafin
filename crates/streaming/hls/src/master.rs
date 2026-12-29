//! Jellyfin's `DynamicHlsHelper.GetMasterHlsPlaylist`: the variants a client picks from, each pointing to `main.m3u8`.

mod codecs;
mod playlist;
mod query;
mod size;
mod variant;

pub use playlist::master_playlist;
