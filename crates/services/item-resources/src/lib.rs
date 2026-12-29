//! The shapes of items as Jellyfin writes them: the base item, its media, tracks, listings and the fields a request asks for.

mod base_item;
mod extras;
mod external_ids;
mod item_attributes;
mod listing;
mod live_tv;
mod media_stream;
mod recordings;
mod resources;
mod shape;
mod tracks;
mod trickplay;

pub use base_item::{BaseItem, Kinds, extends};
pub use extras::DISPLAYED;
pub use item_attributes::{ItemResource, ItemView, ticks_text, ticks_time};
pub use listing::{Page, eager, eager_series, folder_data, total, total_for, view};
pub use live_tv::logo_tag;
pub use media_stream::from_model;
pub use resources::{ChapterJson, NameId, UserDataResource, accepted, album_artist_names, artist_names, as_image, container_bitrate, content_language, culture, data_key, image, key_parent, listed_media_source, media_source, ms, page_numbers, people, run_time_ticks, server_path, studio_id};
pub use shape::Shape;
pub use tracks::{Context, with};
pub use external_ids::{ExternalId, ExternalIds};
