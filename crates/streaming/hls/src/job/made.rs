use std::path::PathBuf;

/// Where a job writes segment `n`: `{dir}/{n}.{ext}`, -1 the fMP4 header.
#[derive(Clone, Debug)]
pub(crate) struct Files {
    pub dir: PathBuf,
    pub ext: &'static str,
}

impl Files {
    pub fn at(&self, n: i64) -> PathBuf {
        self.dir.join(format!("{n}.{}", self.ext))
    }
}

/// What a request for a segment got.
#[derive(Debug)]
pub(crate) enum Made {
    Segment(Vec<u8>),
    /// ffmpeg ended without it, with its error output, or took too long.
    Failed(String),
    /// Its run was stopped: the player seeked or left.
    Stopped,
    /// Its run was stopped for a lighter level: ask again, the level is in the cache.
    Relevel,
    /// A segment of the encoder without restarts, and the cache folder of the setting it was made with.
    Stored(Vec<u8>, String),
}
