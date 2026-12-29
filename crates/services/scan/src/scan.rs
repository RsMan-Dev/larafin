//! Scans the library folders of the `media` disk: new files become items, vanished files are removed.

mod add;
mod announce;
mod media;
mod names;
mod nfo;
mod people;
mod refresh;
mod shows;
mod walk;

pub use add::add_recording;
pub use announce::relay;
pub use media::media_of_file;
pub use names::title_and_year;
pub use people::attach_people;
pub use refresh::refresh_stack;
pub use walk::{refresh_statistics, scan};

pub(crate) use add::modified_at;
pub(crate) use media::media_of;
pub(crate) use names::{below, digits, is_video, stem_of};
pub(crate) use walk::{Counts, destroy, prune};
