//! The images of items and people: a library's cover, and the image files kept on `local`.

mod cover;
mod stored;
mod upload;

pub use cover::cover;
pub use stored::{forget, guide_disk, store_bytes};
pub use upload::store;
