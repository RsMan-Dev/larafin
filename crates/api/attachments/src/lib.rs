//! Files carried inside a video (fonts for ASS subtitles), and the fallback fonts an admin drops in `fonts/`.

mod attachments;
mod provider;
mod routes;

pub use attachments::{font, fonts, show};
pub use provider::AttachmentsServiceProvider;
