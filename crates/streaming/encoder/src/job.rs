//! The job read at start: one JSON object, on argv or as the first stdin line.
use serde::Deserialize;

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Job {
    /// Input file.
    pub input: String,
    /// Seek point in seconds on the file's own timeline (`-ss`, accurate: frames before the cut are dropped).
    pub start: f64,
    /// Segment length in seconds (`hls_time`).
    pub segment_length: f64,
    /// Number of the first segment written; segment n covers [n * segment_length, (n + 1) * segment_length).
    pub first_segment: i64,
    /// Directory for `<n>.ts`.
    pub output_dir: String,
    /// Video filter chain without labels; `{w}` and `{h}` stand for the picture size.
    pub filter: String,
    pub width: i64,
    pub height: i64,
    pub video: Encoder,
    /// The card that decodes, scales or encodes; absent: all in memory.
    #[serde(default)]
    pub hardware: Option<crate::gpu::Hardware>,
    /// `mpegts` when absent, or `mp4`: each segment then comes behind its own header, as fragments.
    #[serde(default)]
    pub container: Option<String>,
    /// MPEG-TS packets of 192 bytes, as a Blu-ray's.
    #[serde(default)]
    pub m2ts: bool,
    /// The video goes out as it is in the file, cut at `cuts`, until a command has it encoded.
    #[serde(default)]
    pub copy: bool,
    /// The audio track; absent for no audio.
    #[serde(default)]
    pub audio: Option<AudioJob>,
    /// Read rate after the initial burst, as `-readrate`.
    pub read_rate: f64,
    /// Seconds of film read at full speed before the rate applies (`-readrate_initial_burst`).
    pub read_burst: f64,
    /// Where each segment from the first starts, in seconds: the key frames of a copy whose playlist is taken over. Absent:
    /// one every `segment_length`.
    #[serde(default)]
    pub cuts: Option<Vec<f64>>,
    /// The seconds added to every timestamp written: a copy's clock, when its playlist is taken over.
    #[serde(default)]
    pub base: Option<f64>,
    /// The largest picture the stream may come to: a smaller one's segments start with its header (`Pipe::opening_header`).
    #[serde(default)]
    pub opening: Option<(i64, i64)>,
    /// The stream of the picture subtitle drawn on the video.
    #[serde(default)]
    pub pictures: Option<usize>,
    /// Stop after this many seconds of film (absolute timeline); absent: to the end of the file.
    #[serde(default)]
    pub until: Option<f64>,
}

/// `{stream, copy: true}` copies the track; `{stream, codec, bitrate}` encodes it, with the same codec, channels and
/// sample rate as the source.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct AudioJob {
    pub stream: usize,
    #[serde(default)]
    pub copy: bool,
    pub codec: Option<String>,
    pub bitrate: Option<i64>,
    pub channels: Option<i64>,
    pub sample_rate: Option<i64>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Encoder {
    #[serde(default)]
    pub preset: String,
    /// Constant rate factor; absent: average bitrate (ABR) at `maxrate`, which is what the rate changes steer.
    pub crf: Option<f64>,
    /// Bits per second.
    pub maxrate: i64,
    /// Bits.
    pub bufsize: i64,
    #[serde(default)]
    pub x264opts: String,
    /// Video encoder: libx264 when absent, or a card's H.264 one.
    #[serde(default)]
    pub encoder: Option<String>,
    /// The settings of a card's encoder, by their names in ffmpeg.
    #[serde(default)]
    pub options: std::collections::BTreeMap<String, String>,
}

impl Job {
    pub fn mp4(&self) -> bool {
        self.container.as_deref() == Some("mp4")
    }
}

impl Encoder {
    pub fn name(&self) -> &str {
        self.encoder.as_deref().unwrap_or("libx264")
    }

    /// The highest rate, which QSV takes for a constant one when it is the average too.
    pub fn ceiling(&self) -> i64 {
        self.maxrate + i64::from(self.name() == "h264_qsv")
    }

    pub fn software(&self) -> bool {
        self.name() == "libx264"
    }

    /// Whether a new rate needs a new encoder: ffmpeg changes it in the open one for x264, NVENC and QSV.
    pub fn reopens(&self) -> bool {
        matches!(self.name(), "h264_vaapi" | "h264_amf")
    }
}

pub fn read(argv_job: Option<String>, first_line: impl FnOnce() -> String) -> Result<Job, String> {
    let text = match argv_job {
        Some(t) => t,
        None => first_line(),
    };
    serde_json::from_str(text.trim()).map_err(|e| format!("bad job: {e}"))
}

/// Refuses at once what this program does not make: the server then runs the ffmpeg command for the whole playback.
pub fn check(job: &Job) -> Result<(), String> {
    for (w, h) in [(job.width, job.height)] {
        if !(2..=4096).contains(&w) || !(2..=4096).contains(&h) {
            return Err(format!("size {w}x{h}: each side is from 2 to 4096"));
        }
    }
    if job.video.maxrate <= 0 || job.video.bufsize <= 0 {
        return Err("maxrate and bufsize must be above 0".into());
    }
    if job.until.is_some_and(|u| u <= job.start) {
        return Err(format!("until {} must be after start {}", job.until.unwrap_or_default(), job.start));
    }
    if job.cuts.as_ref().is_some_and(|c| c.first() != Some(&job.start) || c.windows(2).any(|w| w[1] <= w[0])) {
        return Err("cuts must rise from the job's start".into());
    }
    if job.container.as_deref().is_some_and(|c| c != "mpegts" && c != "mp4") {
        return Err("unsupported container: mpegts or mp4".into());
    }
    if job.copy && job.cuts.is_none() {
        return Err("a copy needs its cuts: it only starts a segment on a key frame of the file".into());
    }
    if !matches!(job.video.name(), "libx264" | "h264_nvenc" | "h264_vaapi" | "h264_qsv" | "h264_amf") || !crate::gpu::known(job.video.name()) {
        return Err(format!("unsupported video encoder {}", job.video.name()));
    }
    if job.video.name() == "h264_vaapi" && job.hardware.is_none() {
        return Err("h264_vaapi needs its device".into());
    }
    check_filter(&job.filter)
}

/// Refuses a chain this program does not build.
pub fn check_filter(filter: &str) -> Result<(), String> {
    // A picture subtitle is laid on the frames after the filters (`pictures`); a graph of several chains is not built here.
    // A text one is drawn in the same chain, from a path whose brackets are escaped.
    let mut chars = filter.chars();
    let mut labelled = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' => drop(chars.next()),
            '[' | ';' => labelled = true,
            _ => {}
        }
    }
    if filter.contains("overlay=") || filter.contains("scale2ref") || labelled {
        return Err("unsupported filter graph: a second input or labelled pads".into());
    }
    Ok(())
}
