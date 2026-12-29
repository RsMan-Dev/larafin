//! The peak bitrates of a file: read from the file, or taken from the media document where they are kept as a cache.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use laravel::model::update;

use larafin_db::{Document, Item, Media, Stored};

/// The largest Cues read; a longer index is not read at all.
const MAX_CUES: u64 = 16 << 20;

/// The peak total bitrates in bit/s over windows of 10, 30 and 60 seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peaks {
    pub p10: i64,
    pub p30: i64,
    pub p60: i64,
}

impl Peaks {
    /// Writes the three peaks into a media's fields.
    pub fn apply(self, media: &mut Media) {
        media.peak_bitrate_10 = Some(self.p10);
        media.peak_bitrate_30 = Some(self.p30);
        media.peak_bitrate_60 = Some(self.p60);
    }

    /// The peaks a media already holds; None unless all three are there.
    fn stored(media: &Media) -> Option<Peaks> {
        Some(Peaks { p10: media.peak_bitrate_10?, p30: media.peak_bitrate_30?, p60: media.peak_bitrate_60? })
    }
}

/// The peaks of a Matroska file at `path`. `Ok(None)` when it has no peaks to give (not Matroska, no index, too few
/// points, a malformed or oversized index); `Err` only when the file cannot be opened.
fn read(path: &Path) -> io::Result<Option<Peaks>> {
    // Opened here so that an unreadable file is an error, which is logged, and not one without peaks.
    File::open(path)?;
    let Some(cues) = larafin_matroska::cue_points(path, MAX_CUES) else { return Ok(None) };
    // A TimestampScale of zero would make every time zero: such a file has no peaks.
    if cues.scale == 0 {
        return Ok(None);
    }
    let mut points = cues.points;
    points.sort_unstable();
    points.dedup();
    if points.len() < 3 {
        return Ok(None);
    }
    let scale = cues.scale as f64;
    let times: Vec<f64> = points.iter().map(|&(t, _)| t as f64 * scale / 1e9).collect();
    let positions: Vec<f64> = points.iter().map(|&(_, p)| p as f64).collect();
    Ok(Some(Peaks {
        p10: peak(&times, &positions, 10.0),
        p30: peak(&times, &positions, 30.0),
        p60: peak(&times, &positions, 60.0),
    }))
}

/// `read` on a blocking thread, for async code. A file that cannot be read is logged and has no peaks.
pub async fn read_blocking(path: PathBuf) -> Option<Peaks> {
    match tokio::task::spawn_blocking(move || read(&path)).await {
        Ok(Ok(peaks)) => peaks,
        Ok(Err(e)) => {
            tracing::warn!(error = ?e, "reading peak bitrates failed");
            None
        }
        Err(e) => {
            tracing::warn!(error = ?e, "reading peak bitrates panicked");
            None
        }
    }
}

/// The item's peak bitrates. Those stored in its media come back as they are; otherwise the file is read now (on a
/// blocking thread) and the peaks are stored in the item's media document as a cache.
///
/// The item's `media` must be loaded (`Item::query().with(Item::media)`), as `media_data` reads it. A file that cannot be
/// read gives None, and a save that fails is logged; neither is an error for the caller.
pub async fn peaks_cached(item: &Item) -> Option<Peaks> {
    if let Some(peaks) = item.media_data().and_then(Peaks::stored) {
        return Some(peaks);
    }
    let path = item.local_path().ok()?;
    let peaks = read_blocking(path).await?;
    if let Err(e) = store(item, peaks).await {
        tracing::warn!(item = %item.id, error = ?e, "storing peak bitrates failed");
    }
    Some(peaks)
}

/// Writes the peaks into the item's media document; an item without one keeps nothing.
async fn store(item: &Item, peaks: Peaks) -> laravel::Result<()> {
    let (Some(id), Some(mut media)) = (item.media_id, item.media_data().cloned()) else { return Ok(()) };
    peaks.apply(&mut media);
    let data: Stored = media.into();
    let mut document = Document::find_or_fail(id).await?;
    update!(document { data: data }).await?;
    Ok(())
}

/// The best bitrate in bit/s from each point to the first point at least `window` seconds later. Times are sorted.
pub(crate) fn peak(times: &[f64], positions: &[f64], window: f64) -> i64 {
    let mut best = 0.0_f64;
    let mut j = 0;
    for i in 0..times.len() {
        while j < times.len() && times[j] - times[i] < window {
            j += 1;
        }
        if j < times.len() {
            let rate = (positions[j] - positions[i]) * 8.0 / (times[j] - times[i]);
            best = best.max(rate);
        }
    }
    best.round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The bytes of a test file, written to a file for `read`, which takes a path: the tests keep giving a cursor and its
    /// length, as they did when the index was read from a reader.
    fn parse(cursor: Cursor<Vec<u8>>, _len: u64) -> io::Result<Option<Peaks>> {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("larafin-peaks-{}-{}.mkv", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&path, cursor.into_inner())?;
        let result = read(&path);
        let _ = std::fs::remove_file(&path);
        result
    }

    const EBML_ID: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];
    const CUES: u32 = 0x1C53_BB6B;
    const SEGMENT_ID: [u8; 4] = [0x18, 0x53, 0x80, 0x67];

    /// An element with an 8-byte size field.
    fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
        let mut out = id.to_vec();
        out.push(0x01);
        out.extend_from_slice(&(body.len() as u64).to_be_bytes()[1..]);
        out.extend_from_slice(body);
        out
    }

    fn uint_el(id: &[u8], value: u64) -> Vec<u8> {
        el(id, &value.to_be_bytes())
    }

    fn seek_head(cues_pos: u64) -> Vec<u8> {
        let seek = [uint_el(&[0x53, 0xAB], u64::from(CUES)), uint_el(&[0x53, 0xAC], cues_pos)].concat();
        el(&[0x11, 0x4D, 0x9B, 0x74], &el(&[0x4D, 0xBB], &seek))
    }

    fn info(scale: u64) -> Vec<u8> {
        el(&[0x15, 0x49, 0xA9, 0x66], &uint_el(&[0x2A, 0xD7, 0xB1], scale))
    }

    fn cluster() -> Vec<u8> {
        el(&[0x1F, 0x43, 0xB6, 0x75], &[0u8; 16])
    }

    fn cues(points: &[(u64, u64)]) -> Vec<u8> {
        let body: Vec<u8> = points
            .iter()
            .flat_map(|&(time, position)| {
                let track = [uint_el(&[0xF7], 1), uint_el(&[0xF1], position)].concat();
                el(&[0xBB], &[uint_el(&[0xB3], time), el(&[0xB7], &track)].concat())
            })
            .collect();
        el(&[0x1C, 0x53, 0xBB, 0x6B], &body)
    }

    fn file(segment: &[u8]) -> Vec<u8> {
        [el(&EBML_ID, &[]), el(&SEGMENT_ID, segment)].concat()
    }

    /// A file with SeekHead → Cues, Info, a Cluster placeholder and the Cues of `points` (ticks, cluster position).
    fn mkv(scale: u64, points: &[(u64, u64)]) -> Vec<u8> {
        let cues_pos = (seek_head(0).len() + info(scale).len() + cluster().len()) as u64;
        file(&[seek_head(cues_pos), info(scale), cluster(), cues(points)].concat())
    }

    /// Cues of one point a second for 71 s, the bytes of each second 125 000 except 625 000 in the fifth (4 s to 5 s).
    fn burst_points() -> Vec<(u64, u64)> {
        (0..=70u64).map(|t| (t, 125_000 * t + if t >= 5 { 500_000 } else { 0 })).collect()
    }

    #[test]
    fn peaks_of_a_synthetic_file() {
        // TimestampScale of a second, so the times are whole seconds.
        let bytes = mkv(1_000_000_000, &burst_points());
        let len = bytes.len() as u64;
        // The best 10 s is the burst's first 10 s: 1.75 MB over 10 s; 30 s: 4.25 MB; 60 s: 8 MB.
        assert_eq!(parse(Cursor::new(bytes), len).unwrap(), Some(Peaks { p10: 1_400_000, p30: 1_133_333, p60: 1_066_667 }));
    }

    #[test]
    fn millisecond_timestamp_scale_gives_the_same_peaks() {
        // The default TimestampScale, one millisecond: the same points counted in milliseconds give the same peaks.
        let points: Vec<(u64, u64)> = burst_points().into_iter().map(|(t, p)| (t * 1000, p)).collect();
        let bytes = mkv(1_000_000, &points);
        let len = bytes.len() as u64;
        assert_eq!(parse(Cursor::new(bytes), len).unwrap(), Some(Peaks { p10: 1_400_000, p30: 1_133_333, p60: 1_066_667 }));
    }

    #[test]
    fn garbage_has_no_peaks() {
        let inputs = [
            Vec::new(),
            vec![0xFF; 64],
            b"not a matroska file at all".to_vec(),
            vec![0x1A, 0x45, 0xDF, 0xA3, 0x80, 0x18, 0x53, 0x80, 0x67, 0x01],
        ];
        for bytes in inputs {
            let len = bytes.len() as u64;
            assert_eq!(parse(Cursor::new(bytes), len).unwrap(), None);
        }
    }

    #[test]
    fn truncated_files_have_no_peaks() {
        let bytes = mkv(1_000_000_000, &burst_points());
        for cut in 0..bytes.len() {
            let head = bytes[..cut].to_vec();
            let len = head.len() as u64;
            assert_eq!(parse(Cursor::new(head), len).unwrap(), None, "cut at {cut}");
        }
    }

    #[test]
    fn unknown_size_segment_has_no_peaks() {
        let mut bytes = mkv(1_000_000_000, &burst_points());
        // The Segment's size field follows its id, after the 13-byte EBML header: make it "unknown".
        let size_at = el(&EBML_ID, &[]).len() + SEGMENT_ID.len();
        bytes[size_at..size_at + 8].copy_from_slice(&[0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        let len = bytes.len() as u64;
        assert_eq!(parse(Cursor::new(bytes), len).unwrap(), None);
    }

    #[test]
    fn fewer_than_three_points_have_no_peaks() {
        let bytes = mkv(1_000_000_000, &[(0, 0), (1, 125_000)]);
        let len = bytes.len() as u64;
        assert_eq!(parse(Cursor::new(bytes), len).unwrap(), None);
    }

    #[test]
    fn no_seek_head_has_no_peaks() {
        let bytes = file(&[info(1_000_000_000), cluster(), cues(&burst_points())].concat());
        let len = bytes.len() as u64;
        assert_eq!(parse(Cursor::new(bytes), len).unwrap(), None);
    }

    #[test]
    fn cues_over_the_limit_are_not_read() {
        let cues_pos = (seek_head(0).len() + info(1_000_000_000).len() + cluster().len()) as u64;
        let big = el(&[0x1C, 0x53, 0xBB, 0x6B], &vec![0u8; MAX_CUES as usize + 1]);
        let bytes = file(&[seek_head(cues_pos), info(1_000_000_000), cluster(), big].concat());
        let len = bytes.len() as u64;
        assert_eq!(parse(Cursor::new(bytes), len).unwrap(), None);
    }

    #[test]
    fn random_bytes_never_panic() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for round in 0..300usize {
            let mut bytes = vec![0u8; 1 + round * 7];
            for b in &mut bytes {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                *b = state as u8;
            }
            if round % 2 == 0 && bytes.len() > 4 {
                bytes[..4].copy_from_slice(&EBML_ID);
            }
            let len = bytes.len() as u64;
            assert!(parse(Cursor::new(bytes), len).is_ok());
        }
    }

    #[test]
    fn overwritten_bytes_never_panic() {
        let valid = mkv(1_000_000_000, &burst_points());
        for at in 0..valid.len() {
            for value in [0x00, 0xFF, 0x80] {
                let mut bytes = valid.clone();
                bytes[at] = value;
                let len = bytes.len() as u64;
                assert!(parse(Cursor::new(bytes), len).is_ok(), "byte {at} = {value:#x}");
            }
        }
    }
}
