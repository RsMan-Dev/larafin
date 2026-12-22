//! Peak bitrates of a Matroska file, read from its Cues index without decoding anything.
//!
//! A cue point is a (time, byte position of its cluster) pair, so the bytes between two points over the time between
//! them is the bitrate of that stretch; the peak over a window is the best such stretch of at least the window. Only the
//! SeekHead, the Info and the Cues are read, and the Cues at most [`MAX_CUES`] bytes. Other containers, and files whose
//! index is missing, too large or malformed, have no peaks.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use laravel::model::update;

use crate::models::{Document, Item, Media, Stored};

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

/// The largest Cues element read; a longer index is not read at all.
pub const MAX_CUES: u64 = 16 << 20;
/// The largest SeekHead or Info read.
const MAX_HEAD: u64 = 1 << 20;
/// The longest element header: a 4-byte id and an 8-byte size.
const MAX_HEADER: u64 = 12;
/// Matroska's default TimestampScale, 1 ms in nanoseconds.
const DEFAULT_SCALE: u64 = 1_000_000;

const EBML: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114D_9B74;
const SEEK: u32 = 0x4DBB;
const SEEK_ID: u32 = 0x53AB;
const SEEK_POSITION: u32 = 0x53AC;
const INFO: u32 = 0x1549_A966;
const TIMESTAMP_SCALE: u32 = 0x2A_D7B1;
const CLUSTER: u32 = 0x1F43_B675;
const CUES: u32 = 0x1C53_BB6B;
const CUE_POINT: u32 = 0xBB;
const CUE_TIME: u32 = 0xB3;
const CUE_TRACK_POSITIONS: u32 = 0xB7;
const CUE_CLUSTER_POSITION: u32 = 0xF1;

/// The peaks of a Matroska file at `path`. `Ok(None)` when it has no peaks to give (not Matroska, no index, too few
/// points, a malformed or oversized index); `Err` only when the file cannot be opened or read.
pub fn read(path: &Path) -> io::Result<Option<Peaks>> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    parse(file, len)
}

/// [`read`] on a blocking thread, for async code. A file that cannot be read is logged and has no peaks.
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

fn parse<R: Read + Seek>(inner: R, len: u64) -> io::Result<Option<Peaks>> {
    Source { reader: BufReader::new(inner), len }.peaks()
}

/// The id, the header's length and the data size of the element starting `buf`. None when the header is cut short,
/// malformed, or of unknown size (a live stream's, not a finished file's).
fn header(buf: &[u8]) -> Option<(u32, usize, u64)> {
    let first = *buf.first()?;
    let id_len = first.leading_zeros() as usize + 1;
    if id_len > 4 {
        return None;
    }
    let id = buf.get(..id_len)?.iter().fold(0u32, |id, &b| (id << 8) | u32::from(b));
    let size_first = *buf.get(id_len)?;
    let size_len = size_first.leading_zeros() as usize + 1;
    if size_len > 8 {
        return None;
    }
    let field = buf.get(id_len..id_len + size_len)?;
    let mut size = u64::from(size_first) & (0xFF_u64 >> size_len);
    for &b in &field[1..] {
        size = (size << 8) | u64::from(b);
    }
    if size == (1u64 << (7 * size_len)) - 1 {
        return None;
    }
    Some((id, id_len + size_len, size))
}

/// The elements of a body as (id, data); None when one is malformed, of unknown size, or runs past the body.
fn elements(mut buf: &[u8]) -> Option<Vec<(u32, &[u8])>> {
    let mut out = Vec::new();
    while !buf.is_empty() {
        let (id, header_len, size) = header(buf)?;
        let end = header_len.checked_add(usize::try_from(size).ok()?)?;
        out.push((id, buf.get(header_len..end)?));
        buf = buf.get(end..)?;
    }
    Some(out)
}

/// An unsigned integer element's value; None when it is wider than 8 bytes.
fn uint(body: &[u8]) -> Option<u64> {
    if body.len() > 8 {
        return None;
    }
    Some(body.iter().fold(0u64, |v, &b| (v << 8) | u64::from(b)))
}

/// The TimestampScale of an Info element, the default when it has none; None when malformed or zero.
fn timestamp_scale(info: &[u8]) -> Option<u64> {
    let mut scale = DEFAULT_SCALE;
    for (id, body) in elements(info)? {
        if id == TIMESTAMP_SCALE {
            scale = uint(body)?;
        }
    }
    Some(scale).filter(|&s| s > 0)
}

/// The position of the Cues in a SeekHead, relative to the segment's data. None when malformed; `Some(None)` when it
/// lists no Cues.
fn cues_position(head: &[u8]) -> Option<Option<u64>> {
    let mut cues = None;
    for (id, seek) in elements(head)? {
        if id != SEEK {
            continue;
        }
        let (mut target, mut position) = (None, None);
        for (id, body) in elements(seek)? {
            match id {
                SEEK_ID => target = uint(body),
                SEEK_POSITION => position = uint(body),
                _ => {}
            }
        }
        if target == Some(u64::from(CUES)) {
            cues = position.or(cues);
        }
    }
    Some(cues)
}

/// The first CueClusterPosition of a CueTrackPositions. None when malformed; `Some(None)` when it has none.
fn cluster_position(track: &[u8]) -> Option<Option<u64>> {
    for (id, body) in elements(track)? {
        if id == CUE_CLUSTER_POSITION {
            return Some(uint(body));
        }
    }
    Some(None)
}

/// The (time in ticks, cluster position) of each cue point that has both. None when the Cues are malformed.
fn cue_points(body: &[u8]) -> Option<Vec<(u64, u64)>> {
    let mut points = Vec::new();
    for (id, point) in elements(body)? {
        if id != CUE_POINT {
            continue;
        }
        let (mut time, mut position) = (None, None);
        for (id, child) in elements(point)? {
            match id {
                CUE_TIME => time = uint(child),
                CUE_TRACK_POSITIONS if position.is_none() => position = cluster_position(child)?,
                _ => {}
            }
        }
        if let (Some(time), Some(position)) = (time, position) {
            points.push((time, position));
        }
    }
    Some(points)
}

/// The best bitrate in bit/s from each point to the first point at least `window` seconds later. Times are sorted.
fn peak(times: &[f64], positions: &[f64], window: f64) -> i64 {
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

/// The file being read: its length is the bound every element is checked against.
struct Source<R> {
    reader: BufReader<R>,
    len: u64,
}

impl<R: Read + Seek> Source<R> {
    /// `count` bytes at `at`; None when they are not all in the file, or `count` is over `limit`.
    fn bytes(&mut self, at: u64, count: u64, limit: u64) -> io::Result<Option<Vec<u8>>> {
        if count > limit || at.checked_add(count).is_none_or(|end| end > self.len) {
            return Ok(None);
        }
        let Ok(count) = usize::try_from(count) else { return Ok(None) };
        let mut buf = vec![0u8; count];
        self.reader.seek(SeekFrom::Start(at))?;
        self.reader.read_exact(&mut buf)?;
        Ok(Some(buf))
    }

    /// The element at `at`: its id, where its data starts and its size. None when the header is malformed or of unknown
    /// size, or the data runs past the end of the file.
    fn element(&mut self, at: u64) -> io::Result<Option<(u32, u64, u64)>> {
        let count = MAX_HEADER.min(self.len.saturating_sub(at));
        let Some(head) = self.bytes(at, count, MAX_HEADER)? else { return Ok(None) };
        let Some((id, header_len, size)) = header(&head) else { return Ok(None) };
        let start = at + header_len as u64;
        if start.checked_add(size).is_none_or(|end| end > self.len) {
            return Ok(None);
        }
        Ok(Some((id, start, size)))
    }

    fn peaks(&mut self) -> io::Result<Option<Peaks>> {
        let Some((id, start, size)) = self.element(0)? else { return Ok(None) };
        if id != EBML {
            return Ok(None);
        }
        let Some((id, seg, seg_size)) = self.element(start + size)? else { return Ok(None) };
        if id != SEGMENT {
            return Ok(None);
        }
        let seg_end = seg + seg_size;
        let mut scale = DEFAULT_SCALE;
        let mut cues_at = None;
        // The top level up to the first Cluster: SeekHead and Info, everything else skipped.
        let mut at = seg;
        while at < seg_end {
            let Some((id, start, size)) = self.element(at)? else { return Ok(None) };
            let end = start + size;
            if end > seg_end {
                return Ok(None);
            }
            match id {
                CLUSTER => break,
                SEEK_HEAD => {
                    let Some(head) = self.bytes(start, size, MAX_HEAD)? else { return Ok(None) };
                    let Some(position) = cues_position(&head) else { return Ok(None) };
                    cues_at = position.or(cues_at);
                }
                INFO => {
                    let Some(info) = self.bytes(start, size, MAX_HEAD)? else { return Ok(None) };
                    let Some(s) = timestamp_scale(&info) else { return Ok(None) };
                    scale = s;
                }
                _ => {}
            }
            at = end;
        }
        let Some(cues_at) = cues_at else { return Ok(None) };
        let Some(at) = seg.checked_add(cues_at) else { return Ok(None) };
        let Some((id, start, size)) = self.element(at)? else { return Ok(None) };
        if id != CUES {
            return Ok(None);
        }
        let Some(body) = self.bytes(start, size, MAX_CUES)? else { return Ok(None) };
        let Some(mut points) = cue_points(&body) else { return Ok(None) };
        points.sort_unstable();
        points.dedup();
        if points.len() < 3 {
            return Ok(None);
        }
        let scale = scale as f64;
        let times: Vec<f64> = points.iter().map(|&(t, _)| t as f64 * scale / 1e9).collect();
        let positions: Vec<f64> = points.iter().map(|&(_, p)| p as f64).collect();
        Ok(Some(Peaks {
            p10: peak(&times, &positions, 10.0),
            p30: peak(&times, &positions, 30.0),
            p60: peak(&times, &positions, 60.0),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const EBML_ID: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];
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
