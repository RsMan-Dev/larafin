//! Matroska files read through their index. `Cues` gives the key frames (as Jellyfin's `MatroskaKeyframeExtractor`), and
//! the subtitle blocks: each cue names where a block sits, so a film's text tracks are read in milliseconds where ffmpeg
//! reads every packet of the file.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs::File;
#[cfg(unix)]
use std::os::unix::fs::FileExt;
#[cfg(windows)]
use std::os::windows::fs::FileExt;
use std::path::Path;

use crate::prelude::*;
use laravel::process::Process;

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
const TRACK_UID: u32 = 0x73C5;
const CLUSTER: u32 = 0x1F43_B675;
const TIMESTAMP: u32 = 0xE7;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK_GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;
const CUES: u32 = 0x1C53_BB6B;
const CUE_POINT: u32 = 0xBB;
const CUE_TIME: u32 = 0xB3;
const CUE_TRACK_POSITIONS: u32 = 0xB7;
const CUE_TRACK: u32 = 0xF7;
const CUE_CLUSTER_POSITION: u32 = 0xF1;
const CUE_RELATIVE_POSITION: u32 = 0xF0;
const TAGS: u32 = 0x1254_C367;
const ATTACHMENTS: u32 = 0x1941_A469;
const TAG: u32 = 0x7373;
const TARGETS: u32 = 0x63C0;
const TAG_TRACK_UID: u32 = 0x63C5;
const SIMPLE_TAG: u32 = 0x67C8;
const TAG_NAME: u32 = 0x45A3;
const TAG_STRING: u32 = 0x4487;
const MUXING_APP: u32 = 0x4D80;
const WRITING_APP: u32 = 0x5741;
/// The track types of Matroska: video, subtitle.
const VIDEO: u64 = 1;
const SUBTITLE: u64 = 0x11;
/// Larger index or header elements are not read.
const ELEMENT_LIMIT: u64 = 64 << 20;
/// The longest header of a BlockGroup: an id of one byte, a size of eight.
const GROUP_HEADER: usize = 9;
/// Larger blocks are not read: a subtitle block is a line or a picture.
const BLOCK_LIMIT: u64 = 16 << 20;
/// The most subtitle bytes held in memory: a PGS film is tens of megabytes.
const EXCERPT_LIMIT: usize = 256 << 20;

/// An EBML variable-length number and its length: an id keeps its length marker, a size drops it.
fn vint(bytes: &[u8], id: bool) -> Option<(u64, usize)> {
    let first = *bytes.first()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || bytes.len() < len {
        return None;
    }
    let head = if id {
        u64::from(first)
    } else {
        u64::from(first) & (0xFF >> len)
    };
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

/// The bytes of `f` from `at` up to `len`, fewer only at the end of the file.
fn pread_upto(f: &File, at: u64, len: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; len];
    let mut done = 0;
    while done < len {
        #[cfg(unix)]
        let read = f.read_at(&mut bytes[done..], at + done as u64).ok()?;
        #[cfg(windows)]
        let read = f.seek_read(&mut bytes[done..], at + done as u64).ok()?;
        if read == 0 {
            break;
        }
        done += read;
    }
    bytes.truncate(done);
    Some(bytes)
}

/// Exactly `len` bytes of `f` from `at`: a short read is no bytes at all (a file cut or still being copied).
fn pread(f: &File, at: u64, len: usize) -> Option<Vec<u8>> {
    let bytes = pread_upto(f, at, len)?;
    (bytes.len() == len).then_some(bytes)
}

/// The children of a body, each with its declared size: None unless they parse to the body's exact end, so a child that
/// runs past its parent (a cut file) is no index.
fn children_exact(mut bytes: &[u8]) -> Option<Vec<(u32, &[u8])>> {
    let mut out = Vec::new();
    while !bytes.is_empty() {
        let (id, size, at) = header(bytes)?;
        let end = at.checked_add(usize::try_from(size).ok()?)?;
        out.push((id, bytes.get(at..end)?));
        bytes = &bytes[end..];
    }
    Some(out)
}

/// The id, body size and body start of the element at `at`.
fn head(f: &File, at: u64) -> Option<(u32, u64, u64)> {
    let bytes = pread(f, at, 12)?;
    let (id, size, len) = header(&bytes)?;
    Some((id, size, at.checked_add(len as u64)?))
}

/// A track of the file: its position is its ffmpeg stream index, among the tracks.
pub(super) struct Track {
    number: u64,
    kind: u64,
    uid: Option<u64>,
    /// The TrackEntry body, kept as it is so the codec data and the language stay right.
    body: Vec<u8>,
}

/// The parts of a Matroska file's header and index that are read here.
pub(super) struct Index {
    file: File,
    /// The EBML header element, raw.
    header: Vec<u8>,
    /// The start of the Segment's body.
    segment: u64,
    scale: u64,
    /// The Info body, raw.
    info: Option<Vec<u8>>,
    tracks: Vec<Track>,
    /// The Cues body.
    cues: Option<Vec<u8>>,
    /// Where the Tags element is, as the seek head names it.
    tags_at: Option<u64>,
    /// The muxing and writing applications named in Info, in lower case.
    writer: String,
    /// Where the first cluster is.
    first_cluster: Option<u64>,
    /// Where the Attachments element is: the fonts.
    attachments_at: Option<u64>,
}

impl Index {
    /// The index of `path`, from its header and its seek head: the walk stops once the `Cues` are read and the first cluster is
    /// met (a file made to be streamed has them in that order). None when the
    /// file is not Matroska or has no `Cues`.
    fn open(path: &Path) -> Option<Index> {
        let f = File::open(path).ok()?;
        let (id, size, body) = head(&f, 0)?;
        if id != EBML {
            return None;
        }
        let after = body.checked_add(size)?;
        if after > ELEMENT_LIMIT {
            return None;
        }
        let header = pread(&f, 0, after as usize)?;
        let (id, size, segment) = head(&f, after)?;
        if id != SEGMENT {
            return None;
        }
        // A Segment of unknown size, or one that runs past the file, is a copy still under way (or cut): no index.
        if size == u64::MAX || segment.checked_add(size)? > f.metadata().ok()?.len() {
            return None;
        }
        let end = segment + size;
        let (mut scale, mut info, mut tracks, mut cues, mut tags_at) = (1_000_000, None, Vec::new(), None, None);
        let mut writer = String::new();
        let (mut first_cluster, mut attachments_at) = (None, None);
        let (mut cues_at, mut at) = (None, segment);
        while at < end && (cues.is_none() || first_cluster.is_none()) {
            let (id, size, body) = head(&f, at)?;
            match id {
                // The clusters fill the file: the index after them is reached through the seek head.
                CLUSTER => {
                    first_cluster = first_cluster.or(Some(at));
                    if cues.is_some() {
                        break;
                    }
                    match cues_at.map(|p: u64| segment.saturating_add(p)).filter(|&p| p > at) {
                        Some(p) => {
                            at = p;
                            continue;
                        }
                        None => break,
                    }
                }
                SEEK_HEAD | INFO | TRACKS | CUES if size < ELEMENT_LIMIT => {
                    let bytes = pread(&f, body, size as usize)?;
                    match id {
                        SEEK_HEAD => {
                            // mkvmerge may leave here nothing but the place of a second seek head, at the end of the file.
                            let second = children(&bytes)
                                .filter(|c| c.0 == SEEK && child(c.1, SEEK_ID) == Some(u64::from(SEEK_HEAD)))
                                .find_map(|c| child(c.1, SEEK_POSITION))
                                .and_then(|p| head(&f, segment.checked_add(p)?))
                                .filter(|&(id, size, _)| id == SEEK_HEAD && size < ELEMENT_LIMIT)
                                .and_then(|(_, size, body)| pread(&f, body, size as usize))
                                .unwrap_or_default();
                            for seek in children(&bytes).chain(children(&second)).filter(|c| c.0 == SEEK) {
                                let target = child(seek.1, SEEK_ID);
                                let position = child(seek.1, SEEK_POSITION);
                                if target == Some(u64::from(CUES)) {
                                    cues_at = cues_at.or(position);
                                }
                                if target == Some(u64::from(ATTACHMENTS)) {
                                    attachments_at = attachments_at.or(position.map(|p| segment.saturating_add(p)));
                                }
                                if target == Some(u64::from(TAGS)) {
                                    tags_at = tags_at.or(position.map(|p| segment.saturating_add(p)));
                                }
                            }
                        }
                        INFO => {
                            scale = child(&bytes, TIMESTAMP_SCALE).unwrap_or(scale);
                            for app in children(&bytes).filter(|c| c.0 == MUXING_APP || c.0 == WRITING_APP) {
                                writer += &String::from_utf8_lossy(app.1).to_ascii_lowercase();
                                writer.push(' ');
                            }
                            info = Some(bytes);
                        }
                        TRACKS => {
                            tracks = children(&bytes)
                                .filter(|c| c.0 == TRACK_ENTRY)
                                .map(|c| Track {
                                    number: child(c.1, TRACK_NUMBER).unwrap_or(0),
                                    kind: child(c.1, TRACK_TYPE).unwrap_or(0),
                                    uid: child(c.1, TRACK_UID),
                                    body: c.1.to_vec(),
                                })
                                .collect();
                        }
                        _ => {
                            // The Cues must parse to their exact end: a child cut short is a cut index.
                            children_exact(&bytes)?;
                            cues = Some(bytes);
                        }
                    }
                }
                ATTACHMENTS => attachments_at = Some(at),
                _ => {}
            }
            at = body.checked_add(size)?;
        }
        Some(Index {
            file: f,
            header,
            segment,
            scale,
            info,
            tracks,
            cues,
            tags_at,
            writer,
            first_cluster,
            attachments_at,
        })
    }
}

/// The times in seconds of the first video track's key frames listed in the `Cues` of `file`; none when the file is not
/// Matroska or has no index.
pub(super) fn keyframes(file: &Path) -> Option<Vec<f64>> {
    let index = Index::open(file)?;
    let track = index.tracks.iter().find(|t| t.kind == VIDEO)?.number;
    let mut times: Vec<f64> = children(index.cues.as_ref()?)
        .filter(|c| c.0 == CUE_POINT)
        .filter(|c| {
            children(c.1)
                .filter(|p| p.0 == CUE_TRACK_POSITIONS)
                .any(|p| child(p.1, CUE_TRACK) == Some(track))
        })
        .filter_map(|c| child(c.1, CUE_TIME))
        .map(|t| t as f64 * index.scale as f64 / 1e9)
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    (!times.is_empty()).then_some(times)
}

/// The NUMBER_OF_FRAMES statistics of each track by its UID: the block count mkvmerge writes into the Tags. A file made again
/// from another may hold several, the old one's or the same twice. Empty when the file has no such Tags; None when they can
/// not be read.
fn frames(index: &Index) -> Option<HashMap<u64, Vec<u64>>> {
    let Some(at) = index.tags_at else {
        return Some(HashMap::new());
    };
    let (id, size, body) = head(&index.file, at)?;
    if id != TAGS || size >= ELEMENT_LIMIT {
        return None;
    }
    let bytes = pread(&index.file, body, size as usize)?;
    let mut counts: HashMap<u64, Vec<u64>> = HashMap::new();
    for tag in children(&bytes).filter(|c| c.0 == TAG).map(|c| c.1) {
        let Some(uid) = children(tag).find(|c| c.0 == TARGETS).and_then(|t| child(t.1, TAG_TRACK_UID)) else {
            continue;
        };
        for simple in children(tag).filter(|c| c.0 == SIMPLE_TAG).map(|c| c.1) {
            let name = children(simple).find(|c| c.0 == TAG_NAME).map(|c| c.1);
            if name != Some(b"NUMBER_OF_FRAMES") {
                continue;
            }
            let text = children(simple).find(|c| c.0 == TAG_STRING).and_then(|c| std::str::from_utf8(c.1).ok());
            if let Some(n) = text.and_then(|text| text.trim_end_matches('\0').trim().parse().ok()) {
                counts.entry(uid).or_default().push(n);
            }
        }
    }
    Some(counts)
}

/// The id of the element at `at`, the offset just past it, and for a SimpleBlock or BlockGroup its track number and
/// timecode (relative to its cluster). One read of the element's first bytes: a BlockGroup's Block must come within them.
fn probe(f: &File, at: u64) -> Option<(u32, u64, u64, i64)> {
    let bytes = pread(f, at, 80)?;
    let (id, size, len) = header(&bytes)?;
    let next = at.checked_add(len as u64)?.checked_add(size)?;
    let block: &[u8] = match id {
        SIMPLE_BLOCK => &bytes[len.min(bytes.len())..],
        BLOCK_GROUP => children(&bytes[len.min(bytes.len())..]).find(|c| c.0 == BLOCK)?.1,
        _ => return Some((id, next, 0, 0)),
    };
    let (track, n) = vint(block, false)?;
    let timecode = i16::from_be_bytes([*block.get(n)?, *block.get(n + 1)?]);
    Some((id, next, track, i64::from(timecode)))
}

/// The body start and end of the cluster at `at`.
fn cluster_body(f: &File, at: u64) -> Option<(u64, u64)> {
    let (id, size, body) = head(f, at)?;
    if id != CLUSTER || size == u64::MAX {
        return None;
    }
    Some((body, body.checked_add(size)?))
}

/// The Timestamp of a cluster: it comes first in the cluster, so only the first few children are read.
fn cluster_stamp(f: &File, body: u64, end: u64) -> Option<u64> {
    let mut at = body;
    for _ in 0..8 {
        if at >= end {
            break;
        }
        let (id, size, data) = head(f, at)?;
        if id == TIMESTAMP && size <= 8 {
            return Some(uint(&pread(f, data, size as usize)?));
        }
        at = data.checked_add(size)?;
    }
    None
}

/// Writes an EBML element with a known size: id, eight-byte size, body.
fn put(out: &mut Vec<u8>, id: u32, body: &[u8]) {
    let bytes = id.to_be_bytes();
    out.extend(&bytes[bytes.iter().take_while(|&&b| b == 0).count()..]);
    out.push(0x01);
    out.extend(&(body.len() as u64).to_be_bytes()[1..]);
    out.extend(body);
}

/// An excerpt written by `excerpt`: the ffmpeg stream indexes it checks and holds, its subtitle block count, and whether
/// the count came from the writer rather than the Tags.
pub(super) struct Excerpt {
    pub(super) streams: Vec<u32>,
    pub(super) blocks: usize,
    pub(super) by_writer: bool,
}

/// Reads at random: the kernel does not read ahead after each seek, which would read 128 KB or more per block.
fn advise_random(f: &File) {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::io::AsRawFd;
        unsafe extern "C" {
            fn posix_fadvise(fd: i32, offset: i64, len: i64, advice: i32) -> i32;
        }
        const POSIX_FADV_RANDOM: i32 = 1;
        // SAFETY: the descriptor is open for the life of the call; the advice does not touch the data.
        unsafe { posix_fadvise(f.as_raw_fd(), 0, 0, POSIX_FADV_RANDOM) };
    }
}

/// Runs `read` at each offset with 32 blocking reads in flight on a fixed pool of threads, the offsets taken in ascending
/// order so the disk can order its seeks. Each slot is None when its read panicked.
fn parallel<T: Send>(offsets: &[u64], read: impl Fn(u64) -> T + Sync) -> Vec<Option<T>> {
    const WORKERS: usize = 32;
    let mut order: Vec<usize> = (0..offsets.len()).collect();
    order.sort_by_key(|&i| offsets[i]);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<Option<T>> = (0..offsets.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS.min(offsets.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    while let Some(&i) = order.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        done.push((i, read(offsets[i])));
                    }
                    done
                })
            })
            .collect();
        for worker in workers {
            for (i, value) in worker.join().unwrap_or_default() {
                out[i] = Some(value);
            }
        }
    });
    out
}

/// The whole element at `at`: its first 4 KB, then the rest when it is larger.
fn element_at(f: &File, at: u64) -> Option<Vec<u8>> {
    let mut at = at;
    let mut first = pread_upto(f, at, 4096)?;
    // Old mkvmerge versions name the Block in its BlockGroup: the group, which holds the block's duration, starts just before.
    if header(&first)?.0 == BLOCK {
        let before = pread(f, at.checked_sub(GROUP_HEADER as u64)?, GROUP_HEADER)?;
        let start = (0..GROUP_HEADER).rev().find(|&s| header(&before[s..]).is_some_and(|(id, _, len)| id == BLOCK_GROUP && s + len == GROUP_HEADER))?;
        at -= (GROUP_HEADER - start) as u64;
        first = pread_upto(f, at, 4096)?;
    }
    let (_, size, len) = header(&first)?;
    if size == u64::MAX || size > BLOCK_LIMIT {
        return None;
    }
    let total = len as u64 + size;
    if total as usize <= first.len() {
        return Some(first[..total as usize].to_vec());
    }
    let bytes = pread(f, at, total as usize)?;
    (bytes.len() as u64 == total).then_some(bytes)
}

/// The id, track number and timecode of a SimpleBlock or BlockGroup element, and where its timecode bytes are.
fn block_fields(elem: &[u8]) -> Option<(u32, u64, i64, usize)> {
    let (id, _, len) = header(elem)?;
    let block_at = match id {
        SIMPLE_BLOCK => len,
        BLOCK_GROUP => {
            let mut pos = len;
            loop {
                let (child_id, size, head_len) = header(elem.get(pos..)?)?;
                if child_id == BLOCK {
                    break pos + head_len;
                }
                pos = pos.checked_add(head_len)?.checked_add(usize::try_from(size).ok()?)?;
            }
        }
        _ => return None,
    };
    let (track, n) = vint(elem.get(block_at..)?, false)?;
    let tc_at = block_at + n;
    let tc = i16::from_be_bytes([*elem.get(tc_at)?, *elem.get(tc_at + 1)?]);
    Some((id, track, i64::from(tc), tc_at))
}

/// The subtitle tracks `wanted` (ffmpeg stream indexes) of `file`, read block by block from the cues and checked against
/// the block count mkvmerge declares for each (or the writer rule). The blocks go into `out`, a small Matroska file with
/// the same header, Info and every TrackEntry, so every stream keeps its index and ffmpeg converts it as the whole file.
/// Each subtitle block sits in a cluster stamped with its cue's time and keeps a zero timecode; the first block of every
/// track is kept at its original place, so ffmpeg finds the same start time. `required`, when given, must pass: None
/// otherwise. None when the index can not be trusted.
pub(super) fn excerpt(file: &Path, wanted: &[u32], out: &Path, required: Option<u32>, fonts_too: bool) -> Option<Excerpt> {
    let index = Index::open(file)?;
    let counts = frames(&index)?;
    let cues = index.cues.as_ref()?;
    let f = &index.file;
    advise_random(f);
    // The subtitle tracks asked for. The required one must pass; the others that fail the check are left out.
    let mut kept: Vec<(u32, &Track, Option<&Vec<u64>>)> = Vec::new();
    for &s in wanted {
        let picked = index.tracks.get(s as usize).and_then(|t| {
            let frames = t.uid.and_then(|uid| counts.get(&uid));
            (t.kind == SUBTITLE).then_some((t, frames))
        });
        match picked {
            Some((t, frames)) => kept.push((s, t, frames)),
            None if Some(s) == required => return None,
            None => {}
        }
    }
    kept.sort_by_key(|k| k.0);
    let numbers: BTreeSet<u64> = kept.iter().map(|k| k.1.number).collect();
    // Every cue of a kept track: its track, cluster, relative position and time in ticks.
    let mut cued = BTreeSet::new();
    let mut points: Vec<(u64, u64, Option<u64>, u64)> = Vec::new();
    for point in children(cues).filter(|c| c.0 == CUE_POINT).map(|c| c.1) {
        let time = child(point, CUE_TIME)?;
        for pos in children(point).filter(|c| c.0 == CUE_TRACK_POSITIONS).map(|c| c.1) {
            let Some(track) = child(pos, CUE_TRACK).filter(|t| numbers.contains(t)) else {
                continue;
            };
            cued.insert(track);
            let cluster = index.segment.checked_add(child(pos, CUE_CLUSTER_POSITION)?)?;
            points.push((track, cluster, child(pos, CUE_RELATIVE_POSITION), time));
        }
    }
    // Where each block is: its offset, with its track and its time in ticks.
    let mut targets: BTreeMap<u64, (u64, i64)> = BTreeMap::new();
    // A cue with a relative position: the cluster's body is read once per cluster, in parallel, then each block once.
    let clusters: Vec<u64> = points
        .iter()
        .filter(|p| p.2.is_some())
        .map(|p| p.1)
        .collect::<BTreeSet<u64>>()
        .into_iter()
        .collect();
    // A cluster's size is written in eight bytes by mkvmerge and ffmpeg alike, so its body starts 12 bytes in: the first
    // and last clusters are checked, and the header of each cluster is read only if they disagree.
    let eight_bytes = [clusters.first(), clusters.last()]
        .into_iter()
        .flatten()
        .all(|&c| pread(f, c + 4, 1).is_some_and(|b| b.first() == Some(&0x01)));
    let mut bodies = BTreeMap::new();
    if eight_bytes {
        for &cluster in &clusters {
            bodies.insert(cluster, cluster + 12);
        }
    } else {
        for (cluster, body) in clusters.iter().zip(parallel(&clusters, |c| cluster_body(f, c))) {
            bodies.insert(*cluster, body??.0);
        }
    }
    for &(track, cluster, rel, time) in &points {
        let Some(rel) = rel else { continue };
        let at = bodies.get(&cluster)?.checked_add(rel)?;
        let time = i64::try_from(time).ok()?;
        if let Some(old) = targets.insert(at, (track, time))
            && old != (track, time)
        {
            return None;
        }
    }
    // A cue without one: its cluster's children are walked, and every block of a kept track is taken.
    let mut walked = BTreeSet::new();
    for &(_, cluster, rel, _) in &points {
        if rel.is_some() || !walked.insert(cluster) {
            continue;
        }
        let (body, end) = cluster_body(f, cluster)?;
        let stamp = i64::try_from(cluster_stamp(f, body, end)?).ok()?;
        let mut at = body;
        while at < end {
            let (id, next, found, tc) = probe(f, at)?;
            if (id == SIMPLE_BLOCK || id == BLOCK_GROUP)
                && numbers.contains(&found)
                && let Some(old) = targets.insert(at, (found, stamp + tc))
                && old != (found, stamp + tc)
            {
                return None;
            }
            at = next;
        }
    }
    // The completeness check: each track holds as many blocks as declared, or the writer rule holds for it.
    let mut per_track: HashMap<u64, u64> = HashMap::new();
    for &(track, _) in targets.values() {
        *per_track.entry(track).or_default() += 1;
    }
    let trusted_writer = ["libebml", "lavf", "mkvmerge"].iter().any(|w| index.writer.contains(w));
    let mut by_writer = false;
    let mut passed = Vec::new();
    for &(stream, t, frames) in &kept {
        let counted = per_track.get(&t.number).copied().unwrap_or(0);
        let ok = match frames {
            Some(frames) => frames.contains(&counted),
            None => {
                let ok = trusted_writer && cued.contains(&t.number);
                by_writer |= ok;
                ok
            }
        };
        if ok {
            passed.push((stream, t));
        } else if Some(stream) == required {
            return None;
        }
    }
    let passed_numbers: BTreeSet<u64> = passed.iter().map(|p| p.1.number).collect();
    // The subtitle blocks of the passed tracks, read in parallel and checked against what was found.
    let chosen: Vec<u64> = targets
        .iter()
        .filter(|(_, (track, _))| passed_numbers.contains(track))
        .map(|(at, _)| *at)
        .collect();
    let mut groups: BTreeMap<(i64, u8), Vec<u8>> = BTreeMap::new();
    let mut total = 0;
    let mut bytes_total = 0;
    for (at, elem) in chosen.iter().zip(parallel(&chosen, |at| element_at(f, at))) {
        let mut elem = elem??;
        bytes_total += elem.len();
        if bytes_total > EXCERPT_LIMIT {
            return None;
        }
        let (_, track, _, tc_at) = block_fields(&elem)?;
        let (want, time) = targets[at];
        if track != want || time < 0 {
            return None;
        }
        // The cluster carries the time, so the block's own timecode is zero.
        elem[tc_at..tc_at + 2].copy_from_slice(&[0, 0]);
        groups.entry((time, 1)).or_default().extend(elem);
        total += 1;
    }
    // The first block of every track, from the first cluster: ffmpeg starts the file's times at the earliest of them.
    let first = index.first_cluster?;
    let (body, end) = cluster_body(f, first)?;
    let first_stamp = i64::try_from(cluster_stamp(f, body, end)?).ok()?;
    let mut firsts: Vec<u64> = Vec::new();
    let mut seen_tracks = BTreeSet::new();
    let mut at = body;
    while at < end && seen_tracks.len() < index.tracks.len() {
        let (id, next, found, _) = probe(f, at)?;
        if (id == SIMPLE_BLOCK || id == BLOCK_GROUP) && seen_tracks.insert(found) {
            firsts.push(at);
        }
        at = next;
    }
    let chosen_set: BTreeSet<u64> = chosen.iter().copied().collect();
    let firsts: Vec<u64> = firsts.into_iter().filter(|a| !chosen_set.contains(a)).collect();
    for elem in parallel(&firsts, |at| element_at(f, at)) {
        let elem = elem??;
        bytes_total += elem.len();
        if bytes_total > EXCERPT_LIMIT {
            return None;
        }
        groups.entry((first_stamp, 0)).or_default().extend(elem);
    }
    // The file: the header, then a Segment with Info, every TrackEntry body, and the clusters in time order.
    let mut segment = Vec::new();
    if let Some(info) = &index.info {
        put(&mut segment, INFO, info);
    }
    let mut tracks = Vec::new();
    for t in &index.tracks {
        put(&mut tracks, TRACK_ENTRY, &t.body);
    }
    put(&mut segment, TRACKS, &tracks);
    // The fonts an ASS track is drawn with, a few megabytes. Without them it is drawn with others.
    let fonts = index.attachments_at.and_then(|at| head(f, at)).filter(|&(id, size, _)| id == ATTACHMENTS && size < ELEMENT_LIMIT);
    if let Some(fonts) = fonts.filter(|_| fonts_too).and_then(|(_, size, body)| pread(f, body, size as usize)) {
        put(&mut segment, ATTACHMENTS, &fonts);
    }
    for ((stamp, _), elems) in &groups {
        let mut body = Vec::new();
        put(&mut body, TIMESTAMP, &u64::try_from(*stamp).ok()?.to_be_bytes());
        body.extend(elems);
        put(&mut segment, CLUSTER, &body);
    }
    let mut file_bytes = index.header.clone();
    put(&mut file_bytes, SEGMENT, &segment);
    std::fs::write(out, &file_bytes).ok()?;
    Some(Excerpt {
        streams: passed.iter().map(|p| p.0).collect(),
        blocks: total,
        by_writer,
    })
}

/// ffprobe's `start_time` and `duration` of `file`, and the pts of its first video packet.
pub(super) async fn span(ffprobe: &str, file: &Path) -> laravel::Result<(f64, f64, f64)> {
    let args = [
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-read_intervals",
        "%+#1",
        "-show_entries",
        "packet=pts_time:format=start_time,duration",
        "-of",
        "csv",
    ];
    let out = run(ffprobe, &args, file).await?;
    let number = |prefix: &str, n: usize| {
        out.lines()
            .find_map(|l| l.strip_prefix(prefix))
            .and_then(|l| l.split(',').nth(n)?.parse().ok())
    };
    let start = number("format,", 0).unwrap_or(0.0);
    Ok((
        start,
        number("format,", 1).unwrap_or(0.0),
        number("packet,", 0).unwrap_or(start),
    ))
}

async fn run(ffprobe: &str, args: &[&str], file: &Path) -> laravel::Result<String> {
    let args: Vec<OsString> = [ffprobe]
        .iter()
        .chain(args)
        .chain(crate::scan::disc::opening(file))
        .map(OsString::from)
        .chain([file.into()])
        .collect();
    let run = Process::new(args).timeout(2.minutes()).run().await?;
    Ok(String::from_utf8_lossy(run.ensure_successful()?.output_bytes()).into_owned())
}

#[cfg(test)]
mod library {
    use super::*;

    /// Why the index of `file` does not give its text subtitles; None when it does. `read`: the blocks are read too.
    fn refused(file: &Path, read: bool) -> Option<String> {
        let Some(index) = Index::open(file) else { return Some("the header does not parse".into()) };
        let texts: Vec<(u32, &Track)> = index
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind == SUBTITLE && t.body.windows(6).any(|w| w == b"S_TEXT"))
            .map(|(n, t)| (n as u32, t))
            .collect();
        if texts.is_empty() {
            return None;
        }
        let Some(cues) = &index.cues else { return Some("no Cues".into()) };
        let Some(counts) = frames(&index) else { return Some("the Tags do not parse".into()) };
        for (stream, track) in texts {
            let places: BTreeSet<(Option<u64>, Option<u64>)> = children(cues)
                .filter(|c| c.0 == CUE_POINT)
                .flat_map(|c| children(c.1).filter(|p| p.0 == CUE_TRACK_POSITIONS))
                .filter(|p| child(p.1, CUE_TRACK) == Some(track.number))
                .map(|p| (child(p.1, CUE_CLUSTER_POSITION), child(p.1, CUE_RELATIVE_POSITION)))
                .collect();
            let found = places.len() as u64;
            let declared = track.uid.and_then(|uid| counts.get(&uid));
            if found == 0 && declared.is_none_or(|d| !d.contains(&0)) {
                return Some(format!("no cue for a subtitle, written by {}", index.writer));
            }
            if declared.is_some_and(|d| !d.contains(&found)) {
                return Some(format!("{found} cues, {declared:?} declared, written by {}", index.writer));
            }
            let out = std::env::temp_dir().join("library.mkv");
            if read && excerpt(file, &[stream], &out, Some(stream), true).is_none() {
                return Some(format!("accepted but not read, written by {}", index.writer));
            }
        }
        None
    }

    /// The films of `LISTE`, one path a line, `+` before those whose blocks are read too.
    #[test]
    #[ignore = "reads a library: LISTE=files.txt cargo test every_index -- --ignored --nocapture"]
    fn every_index_gives_its_subtitles() {
        let list = std::fs::read_to_string(std::env::var("LISTE").unwrap()).unwrap();
        let (mut files, mut kinds) = (0, BTreeMap::<String, (usize, String)>::new());
        for line in list.lines() {
            let path = line.trim_start_matches('+');
            files += 1;
            if let Some(why) = refused(Path::new(path), line.starts_with('+')) {
                let kind = kinds.entry(why).or_insert((0, path.to_owned()));
                kind.0 += 1;
            }
        }
        println!("{files} files, {} refused", kinds.values().map(|k| k.0).sum::<usize>());
        for (why, (n, example)) in kinds {
            println!("{n} x {why} | {example}");
        }
    }
}
