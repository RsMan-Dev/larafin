//! The key frames of a Matroska file from its `Cues` index, as Jellyfin's `MatroskaKeyframeExtractor`: read in a few
//! milliseconds where ffprobe reads every packet of the file, longer than a request lasts on a large film.

use std::ffi::OsString;
use std::fs::File;
#[cfg(unix)]
use std::os::unix::fs::FileExt;
#[cfg(windows)]
use std::os::windows::fs::FileExt;
use std::path::Path;

use laravel::prelude::*;
use laravel::process::Process;

use super::Cut;

const EBML: u32 = 0x1A45_DFA3;
const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114D_9B74;
const SEEK: u32 = 0x4DBB;
const SEEK_ID: u32 = 0x53AB;
const SEEK_POSITION: u32 = 0x53AC;
const INFO: u32 = 0x1549_A966;
const TIMESTAMP_SCALE: u32 = 0x2A_D7B1;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK_ENTRY: u32 = 0xAE;
const TRACK_NUMBER: u32 = 0xD7;
const TRACK_TYPE: u32 = 0x83;
const CLUSTER: u32 = 0x1F43_B675;
const CUES: u32 = 0x1C53_BB6B;
const CUE_POINT: u32 = 0xBB;
const CUE_TIME: u32 = 0xB3;
const CUE_TRACK_POSITIONS: u32 = 0xB7;
const CUE_TRACK: u32 = 0xF7;
/// Larger index or header elements are not read.
const ELEMENT_LIMIT: u64 = 64 << 20;

/// An EBML variable-length number and its length: an id keeps its length marker, a size drops it.
fn vint(bytes: &[u8], id: bool) -> Option<(u64, usize)> {
    let first = *bytes.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || bytes.len() < len {
        return None;
    }
    let head = if id { u64::from(first) } else { u64::from(first) & (0xFF >> len) };
    Some((bytes[1..len].iter().fold(head, |v, &b| v << 8 | u64::from(b)), len))
}

/// An element's id, its body's size (`u64::MAX` when unknown) and the length of its header.
fn header(bytes: &[u8]) -> Option<(u32, u64, usize)> {
    let (id, a) = vint(bytes, true)?;
    let (size, s) = vint(&bytes[a..], false)?;
    let unknown = size == (1u64 << (7 * s)) - 1;
    Some((u32::try_from(id).ok()?, if unknown { u64::MAX } else { size }, a + s))
}

/// The child elements of a body held in memory.
fn children(mut bytes: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    std::iter::from_fn(move || {
        let (id, size, at) = header(bytes)?;
        let end = usize::try_from(size).map_or(bytes.len(), |size| at.saturating_add(size).min(bytes.len()));
        let body = &bytes[at..end];
        bytes = &bytes[end..];
        Some((id, body))
    })
}

fn uint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |v, &b| v << 8 | u64::from(b))
}

fn child(bytes: &[u8], id: u32) -> Option<u64> {
    children(bytes).find(|c| c.0 == id).map(|c| uint(c.1))
}

/// The times in seconds of the first video track's key frames listed in the `Cues` of `file`; none when the file is not
/// Matroska or has no index.
pub(super) fn keyframes(file: &Path) -> Option<Vec<f64>> {
    let f = File::open(file).ok()?;
    let head = |at: u64| -> Option<(u32, u64, u64)> {
        let mut bytes = [0; 12];
        #[cfg(unix)]
        let read = f.read_at(&mut bytes, at).ok()?;
        #[cfg(windows)]
        let read = f.seek_read(&mut bytes, at).ok()?;
        let (id, size, len) = header(&bytes[..read])?;
        Some((id, size, at + len as u64))
    };
    let (id, size, body) = head(0)?;
    if id != EBML {
        return None;
    }
    let (id, size, segment) = head(body.checked_add(size)?)?;
    if id != SEGMENT {
        return None;
    }
    let end = segment.saturating_add(size).min(f.metadata().ok()?.len());
    let (mut scale, mut track, mut cues, mut cues_at) = (1_000_000, None, None, None);
    let mut at = segment;
    while at < end && cues.is_none() {
        let (id, size, body) = head(at)?;
        match id {
            // The clusters fill the file: the index after them is reached through the seek head.
            CLUSTER => match cues_at.map(|p: u64| segment.saturating_add(p)).filter(|&p| p > at) {
                Some(p) => {
                    at = p;
                    continue;
                }
                None => break,
            },
            SEEK_HEAD | INFO | TRACKS | CUES if size < ELEMENT_LIMIT => {
                let mut bytes = vec![0; usize::try_from(size).ok()?];
                f.read_exact_at(&mut bytes, body).ok()?;
                match id {
                    SEEK_HEAD => {
                        let to_cues = children(&bytes)
                            .filter(|c| c.0 == SEEK && child(c.1, SEEK_ID) == Some(u64::from(CUES)))
                            .find_map(|c| child(c.1, SEEK_POSITION));
                        cues_at = cues_at.or(to_cues);
                    }
                    INFO => scale = child(&bytes, TIMESTAMP_SCALE).unwrap_or(scale),
                    TRACKS => {
                        track = children(&bytes)
                            .filter(|c| c.0 == TRACK_ENTRY && child(c.1, TRACK_TYPE) == Some(1))
                            .find_map(|c| child(c.1, TRACK_NUMBER));
                    }
                    _ => cues = Some(bytes),
                }
            }
            _ => {}
        }
        at = body.checked_add(size)?;
    }
    let (track, cues) = (track?, cues?);
    let mut times: Vec<f64> = children(&cues)
        .filter(|c| c.0 == CUE_POINT)
        .filter(|c| {
            children(c.1)
                .filter(|p| p.0 == CUE_TRACK_POSITIONS)
                .any(|p| child(p.1, CUE_TRACK) == Some(track))
        })
        .filter_map(|c| child(c.1, CUE_TIME))
        .map(|t| t as f64 * scale as f64 / 1e9)
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    (!times.is_empty()).then_some(times)
}

/// ffprobe's `start_time` and `duration` of `file`, read from its headers.
pub(super) async fn span(ffprobe: &str, file: &Path) -> laravel::Result<(f64, f64)> {
    let args = ["-v", "error", "-show_entries", "format=start_time,duration", "-of", "csv"];
    let out = run(ffprobe, &args, file).await?;
    let format = out.lines().find_map(|l| l.strip_prefix("format,")).or_abort(500)?;
    let mut fields = format.split(',').map(|v| v.parse().unwrap_or(0.0));
    Ok((fields.next().unwrap_or(0.0), fields.next().unwrap_or(0.0)))
}

/// The count of `cut`'s video packets in decoding order from its key frame to the next segment's, read over the cut
/// alone: what the index does not hold and `args::command` drops the packets past.
pub(super) async fn packets(ffprobe: &str, file: &Path, cut: &Cut) -> laravel::Result<usize> {
    // `+` seeks from the file's start time as ffmpeg's `-ss`, onto the same key frame.
    let span = format!("+{:.6}%+{:.6}", cut.seek, cut.end - cut.seek + 10.0);
    let args = ["-v", "error", "-select_streams", "v:0", "-read_intervals", &span];
    let out = run(ffprobe, &[&args[..], &["-show_entries", "packet=pts_time,flags", "-of", "csv"]].concat(), file).await?;
    Some(count(&out, cut.end - cut.start)).filter(|&n| n > 0).or_abort(500)
}

async fn run(ffprobe: &str, args: &[&str], file: &Path) -> laravel::Result<String> {
    let args: Vec<OsString> = [ffprobe].iter().chain(args).map(OsString::from).chain([file.into()]).collect();
    let run = Process::new(args).timeout(2.minutes()).run().await?;
    Ok(String::from_utf8_lossy(run.ensure_successful()?.output_bytes()).into_owned())
}

/// The packets of ffprobe's `packet,pts,flags` lines from the first key frame up to the key frame `length` seconds past it.
fn count(probe: &str, length: f64) -> usize {
    let mut first = None;
    let mut n = 0;
    for line in probe.lines() {
        let ["packet", pts, flags, ..] = line.split(',').collect::<Vec<_>>()[..] else { continue };
        let (pts, key) = (pts.parse::<f64>().ok(), flags.contains('K'));
        match (first, pts) {
            (None, Some(pts)) if key => first = Some(pts),
            (None, _) => continue,
            (Some(from), Some(pts)) if key && pts - from >= length - 0.0005 => break,
            _ => {}
        }
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    #[test]
    fn packets_are_counted_from_the_first_key_frame_to_the_next_cut() {
        let probe = "packet,6.960000,___\npacket,7.000000,K__\npacket,7.200000,___\npacket,9.000000,K__\npacket,8.900000,___\npacket,13.000000,K__\npacket,12.900000,___";
        assert_eq!(super::count(probe, 6.0), 4);
        assert_eq!(super::count(probe, 60.0), 6);
    }
}
