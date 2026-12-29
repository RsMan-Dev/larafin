//! Kodi-style NFO files (`movie.nfo`, `tvshow.nfo`, `<episode>.nfo`): what they name overrides the file name.

mod reader;

pub use reader::{Nfo, read_nfo};
