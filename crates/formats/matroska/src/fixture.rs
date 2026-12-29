//! Matroska files written by the tests, element by element as the format lays them out.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ebml::{
    CLUSTER, CUE_CLUSTER_POSITION, CUE_POINT, CUE_RELATIVE_POSITION, CUE_TIME, CUE_TRACK, CUE_TRACK_POSITIONS, CUES, EBML, INFO, SEEK, SEEK_HEAD,
    SEEK_ID, SEEK_POSITION, SEGMENT, SIMPLE_BLOCK, SIMPLE_TAG, TAG, TAG_NAME, TAG_STRING, TAG_TRACK_UID, TAGS, TARGETS, TIMESTAMP, TIMESTAMP_SCALE,
    TRACK_ENTRY, TRACK_NUMBER, TRACK_TYPE, TRACK_UID, TRACKS, WRITING_APP, put,
};

/// An element as mkvmerge and ffmpeg write it: its id, an eight-byte size, the body.
pub(crate) fn element(id: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put(&mut out, id, body);
    out
}

/// The shortest big-endian bytes of `value`.
pub(crate) fn uint_bytes(value: u64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    bytes[bytes.iter().position(|&b| b != 0).unwrap_or(7)..].to_vec()
}

pub(crate) fn uint_el(id: u32, value: u64) -> Vec<u8> {
    element(id, &uint_bytes(value))
}

/// The EBML header, with an empty body.
pub(crate) fn header() -> Vec<u8> {
    element(EBML, &[])
}

pub(crate) fn segment(children: &[Vec<u8>]) -> Vec<u8> {
    element(SEGMENT, &children.concat())
}

/// A whole file: the header, then a Segment of `children`.
pub(crate) fn file(children: &[Vec<u8>]) -> Vec<u8> {
    [header(), segment(children)].concat()
}

/// Where each of `parts` starts within their concatenation.
pub(crate) fn offsets(parts: &[Vec<u8>]) -> Vec<u64> {
    let mut at = 0;
    parts
        .iter()
        .map(|part| {
            let start = at;
            at += part.len() as u64;
            start
        })
        .collect()
}

/// An Info with a millisecond timestamp scale, written by `writer`.
pub(crate) fn info(writer: &str) -> Vec<u8> {
    element(INFO, &[uint_el(TIMESTAMP_SCALE, 1_000_000), element(WRITING_APP, writer.as_bytes())].concat())
}

pub(crate) fn track(number: u64, kind: u64, uid: u64) -> Vec<u8> {
    element(TRACK_ENTRY, &[uint_el(TRACK_NUMBER, number), uint_el(TRACK_TYPE, kind), uint_el(TRACK_UID, uid)].concat())
}

pub(crate) fn tracks(entries: &[Vec<u8>]) -> Vec<u8> {
    element(TRACKS, &entries.concat())
}

/// A cue of `track` at `time` in the cluster at `cluster` (from the Segment's body), at `relative` within that cluster when given.
pub(crate) fn cue(time: u64, track: u64, cluster: u64, relative: Option<u64>) -> Vec<u8> {
    let mut position = [uint_el(CUE_TRACK, track), uint_el(CUE_CLUSTER_POSITION, cluster)].concat();
    if let Some(relative) = relative {
        position.extend(uint_el(CUE_RELATIVE_POSITION, relative));
    }
    element(CUE_POINT, &[uint_el(CUE_TIME, time), element(CUE_TRACK_POSITIONS, &position)].concat())
}

pub(crate) fn cues(points: &[Vec<u8>]) -> Vec<u8> {
    element(CUES, &points.concat())
}

/// A SeekHead entry: `id` is at `position` in the Segment's body. The position takes eight bytes, so a SeekHead's size does not
/// depend on where its targets are.
pub(crate) fn seek(id: u32, position: u64) -> Vec<u8> {
    element(SEEK, &[uint_el(SEEK_ID, u64::from(id)), element(SEEK_POSITION, &position.to_be_bytes())].concat())
}

pub(crate) fn seek_head(seeks: &[Vec<u8>]) -> Vec<u8> {
    element(SEEK_HEAD, &seeks.concat())
}

/// A SimpleBlock of `track`, its timecode `timecode` ticks from its cluster's.
pub(crate) fn block(track: u8, timecode: i16, payload: &[u8]) -> Vec<u8> {
    let [hi, lo] = timecode.to_be_bytes();
    let mut body = vec![0x80 | track, hi, lo, 0x80];
    body.extend(payload);
    element(SIMPLE_BLOCK, &body)
}

/// A Cluster stamped `stamp`, then `blocks`.
pub(crate) fn cluster(stamp: u64, blocks: &[Vec<u8>]) -> Vec<u8> {
    element(CLUSTER, &[uint_el(TIMESTAMP, stamp), blocks.concat()].concat())
}

/// A Tag of track `uid` whose NUMBER_OF_FRAMES is `count`, as mkvmerge writes it.
pub(crate) fn frames_tag(uid: u64, count: &str) -> Vec<u8> {
    let target = element(TARGETS, &uint_el(TAG_TRACK_UID, uid));
    let simple = element(SIMPLE_TAG, &[element(TAG_NAME, b"NUMBER_OF_FRAMES"), element(TAG_STRING, count.as_bytes())].concat());
    element(TAG, &[target, simple].concat())
}

pub(crate) fn tags(entries: &[Vec<u8>]) -> Vec<u8> {
    element(TAGS, &entries.concat())
}

/// A file under the temp dir of its own, as tests run side by side, removed when dropped.
pub(crate) struct TempFile(PathBuf);

impl TempFile {
    pub(crate) fn new(name: &str, bytes: &[u8]) -> TempFile {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("larafin-matroska-{}-{}-{name}.mkv", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&path, bytes).unwrap();
        TempFile(path)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
