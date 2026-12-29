//! DVD and Blu-ray folder structures, each one film as Jellyfin plays them: the main title, without the menus and the
//! trailers. Named by the disc's own index file (`VIDEO_TS/VIDEO_TS.IFO`, `BDMV/index.bdmv`), a disc is opened as a list of its
//! main title's parts (`view`), which ffmpeg and the encoder read as one, with the options of `opening`.

mod blu_ray;
mod bytes;
mod dvd;
#[cfg(test)]
mod fixture;
mod kind;
mod view;

use std::path::{Path, PathBuf};

pub use kind::{Kind, folder, holds, kind, shown};
pub use view::{opening, view};

/// The main title of a disc.
#[derive(Debug, Default, PartialEq)]
pub struct Title {
    parts: Vec<Part>,
    /// Where its chapters start, in seconds.
    pub chapters: Vec<f64>,
    pub audio: Vec<String>,
    pub subtitles: Vec<String>,
    /// The tracks as ffmpeg numbers them in a DVD, whose parts each show them in another order; none for a Blu-ray.
    tracks: Vec<usize>,
    /// The size and the colours of a DVD's subtitles, as ffmpeg reads them.
    palette: String,
}

/// A piece of the main title whose clock runs without a break.
#[derive(Debug, Clone, PartialEq)]
struct Part {
    /// The files to read end to end: a DVD cuts its own every gigabyte, in the middle of a picture.
    files: Vec<PathBuf>,
    /// The bytes to read of them; all when None.
    bytes: Option<(u64, u64)>,
    seconds: f64,
}

/// The main title of the disc whose index file is `index`.
pub fn title(index: &Path) -> Option<Title> {
    match kind(&index.to_string_lossy())? {
        Kind::Dvd => dvd::dvd(index.parent()?),
        Kind::BluRay => blu_ray::blu_ray(index.parent()?),
    }
}

/// The bytes of the main title of the disc whose index file is `index`.
pub fn size(index: &Path) -> i64 {
    let bytes = |file: &PathBuf| std::fs::metadata(file).map_or(0, |m| m.len());
    let parts = title(index).map(|title| title.parts).unwrap_or_default();
    parts.iter().map(|part| part.bytes.map_or_else(|| part.files.iter().map(bytes).sum(), |(from, to)| to - from) as i64).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_no_index_has_no_title() {
        assert_eq!(title(Path::new("films/Heat (1995).mkv")), None);
    }

    #[test]
    fn a_disc_that_is_not_on_disk_has_no_size() {
        assert_eq!(size(Path::new("/nowhere/VIDEO_TS/VIDEO_TS.IFO")), 0);
    }
}
