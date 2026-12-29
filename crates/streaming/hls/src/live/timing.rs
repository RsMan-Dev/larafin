use std::time::Duration;

/// A run nobody asks a segment of ends after this, as `job`'s.
pub(crate) const IDLE: Duration = Duration::from_secs(60);

/// The longest wait for a segment, then for a command's answer, before ffmpeg takes over.
pub(crate) const WAIT: Duration = Duration::from_secs(20);

pub(crate) const ANSWER: Duration = Duration::from_secs(3);

/// A run pauses this far ahead of the segment asked, seconds: short, since a command only reaches what is not made yet.
pub(crate) const AHEAD: f64 = 6.0;

/// Where a copied film's timestamps start in MPEG-TS, seconds: the muxer's own delay (`master` tells it to the subtitles).
pub(crate) const COPY_CLOCK: f64 = 1.4;

/// And any film's in fMP4: more than a decode time lies before the first picture, as Safari drops a video that starts below 0.
pub(crate) const MP4_CLOCK: f64 = 1.0;

pub(crate) const TOO_SLOW: &str = "slower than real time";
