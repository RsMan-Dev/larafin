//! Item and person images: the stored file as is, or a JPEG fitted to the requested box and cached on `local`.

mod cache;
mod effects;
mod folders;
mod items;
mod provider;
mod query;
mod resize;
mod routes;
mod search;
mod serve;
mod splash;
mod user_images;

pub use folders::{genre, music_genre, studio};
pub use items::{artist, item, item_sized, person};
pub use provider::ImagesServiceProvider;
pub use splash::{splash_destroy, splash_show, splash_store};
pub use user_images::{user_destroy, user_show, user_store};
