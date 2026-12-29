use super::excerpt;
use crate::ebml::{CUES, TAGS, TIMESTAMP};
use crate::fixture::{TempFile, block, cluster, cue, cues, element, file, frames_tag, info, seek, seek_head, tags, track, tracks};
use crate::index::{Index, SUBTITLE, VIDEO};

/// The tracks of the files of these tests: a video track (1) and a subtitle track (2, the stream 1).
fn tracks_el() -> Vec<u8> {
    tracks(&[track(1, VIDEO, 1), track(2, SUBTITLE, 2)])
}

fn tags_el(count: Option<&str>) -> Vec<u8> {
    match count {
        Some(count) => tags(&[frames_tag(2, count)]),
        None => tags(&[]),
    }
}

/// Where the cluster of a `file_with` file starts: after its SeekHead, Info, tracks and Tags.
fn cluster_at(writer: &str, count: Option<&str>) -> u64 {
    let head = seek_head(&[seek(TAGS, 0), seek(CUES, 0)]).len();
    (head + info(writer).len() + tracks_el().len() + tags_el(count).len()) as u64
}

/// A file: a SeekHead naming its Tags and Cues, Info, the tracks, the Tags (declaring `count` frames for the subtitle
/// track when given), then `cluster`, then `points` as Cues.
fn file_with(writer: &str, count: Option<&str>, cluster: &[u8], points: &[Vec<u8>]) -> Vec<u8> {
    let head = seek_head(&[seek(TAGS, 0), seek(CUES, 0)]).len();
    let tags_at = (head + info(writer).len() + tracks_el().len()) as u64;
    let cues_at = cluster_at(writer, count) + cluster.len() as u64;
    file(&[
        seek_head(&[seek(TAGS, tags_at), seek(CUES, cues_at)]),
        info(writer),
        tracks_el(),
        tags_el(count),
        cluster.to_vec(),
        cues(points),
    ])
}

/// The two blocks of the subtitle track in one cluster, and the position of each within the cluster.
fn two_blocks() -> (Vec<u8>, [u64; 2]) {
    let timestamp = element_len(TIMESTAMP);
    let blocks = [block(2, 0, b"one"), block(2, 10, b"two")];
    let relative = [timestamp, timestamp + blocks[0].len() as u64];
    (cluster(0, &blocks), relative)
}

/// The length of an element with a one-byte body, which is all the timestamp of these files takes.
fn element_len(id: u32) -> u64 {
    element(id, &[0]).len() as u64
}

fn out_file() -> TempFile {
    TempFile::new("excerpt-out", &[])
}

#[test]
fn excerpt_takes_the_blocks_of_a_subtitle_track_at_their_cues() {
    let (cluster_el, relative) = two_blocks();
    let at = cluster_at("test", Some("2"));
    let points = [cue(1000, 2, at, Some(relative[0])), cue(2000, 2, at, Some(relative[1]))];
    let f = TempFile::new("excerpt-cues", &file_with("test", Some("2"), &cluster_el, &points));
    let out = out_file();
    let got = excerpt(f.path(), &[1], out.path(), None, false).unwrap();
    assert_eq!((got.streams, got.blocks, got.by_writer), (vec![1], 2, false));
    let written = std::fs::read(out.path()).unwrap();
    assert!(written.windows(3).any(|w| w == b"one") && written.windows(3).any(|w| w == b"two"));
    assert_eq!(Index::open(out.path()).unwrap().tracks.len(), 2);
}

#[test]
fn excerpt_finds_the_blocks_by_walking_the_cluster_when_a_cue_gives_no_position() {
    let (cluster_el, _) = two_blocks();
    let at = cluster_at("lavf", None);
    let f = TempFile::new("excerpt-walk", &file_with("lavf", None, &cluster_el, &[cue(0, 2, at, None), cue(0, 2, at, None)]));
    let out = out_file();
    let got = excerpt(f.path(), &[1], out.path(), None, false).unwrap();
    assert_eq!((got.streams, got.blocks, got.by_writer), (vec![1], 2, true));
}

#[test]
fn excerpt_is_none_when_the_declared_block_count_differs_from_the_blocks_found() {
    let (cluster_el, relative) = two_blocks();
    let at = cluster_at("test", Some("3"));
    let points = [cue(1000, 2, at, Some(relative[0])), cue(2000, 2, at, Some(relative[1]))];
    let f = TempFile::new("excerpt-count-differs", &file_with("test", Some("3"), &cluster_el, &points));
    let out = out_file();
    assert!(excerpt(f.path(), &[1], out.path(), Some(1), false).is_none());
}

#[test]
fn excerpt_leaves_out_a_track_whose_count_fails_when_none_is_required() {
    let (cluster_el, relative) = two_blocks();
    let at = cluster_at("test", Some("3"));
    let points = [cue(1000, 2, at, Some(relative[0])), cue(2000, 2, at, Some(relative[1]))];
    let f = TempFile::new("excerpt-left-out", &file_with("test", Some("3"), &cluster_el, &points));
    let out = out_file();
    let got = excerpt(f.path(), &[1], out.path(), None, false).unwrap();
    assert_eq!((got.streams, got.blocks), (Vec::new(), 0));
}

#[test]
fn excerpt_is_none_when_the_required_stream_is_not_a_subtitle_track() {
    let (cluster_el, relative) = two_blocks();
    let at = cluster_at("test", Some("2"));
    let points = [cue(1000, 2, at, Some(relative[0])), cue(2000, 2, at, Some(relative[1]))];
    let f = TempFile::new("excerpt-required-video", &file_with("test", Some("2"), &cluster_el, &points));
    let out = out_file();
    assert!(excerpt(f.path(), &[0], out.path(), Some(0), false).is_none());
}

#[test]
fn excerpt_is_none_for_an_empty_file() {
    let f = TempFile::new("excerpt-empty", &[]);
    let out = out_file();
    assert!(excerpt(f.path(), &[1], out.path(), None, false).is_none());
}

#[test]
fn excerpt_is_none_for_a_file_without_cues() {
    let (cluster_el, _) = two_blocks();
    let f = TempFile::new("excerpt-no-cues", &file(&[info("test"), tracks_el(), cluster_el]));
    let out = out_file();
    assert!(excerpt(f.path(), &[1], out.path(), None, false).is_none());
}

#[test]
fn excerpt_is_none_when_a_block_claims_more_than_the_file_holds() {
    let bad_block = [0xA3, 0x01, 0, 0, 0, 0, 0, 0x03, 0xE8, 0x82, 0, 0, 0x80];
    let cluster_el = cluster(0, &[bad_block.to_vec()]);
    let at = cluster_at("test", None);
    // Two identical cues keep the file longer than the 80 bytes a probe reads, so the block alone is what fails.
    let points = [cue(1000, 2, at, Some(10)), cue(1000, 2, at, Some(10))];
    let f = TempFile::new("excerpt-claims-more", &file_with("test", None, &cluster_el, &points));
    let out = out_file();
    assert!(excerpt(f.path(), &[1], out.path(), None, false).is_none());
}

#[test]
fn excerpt_is_none_when_a_cluster_of_unknown_size_must_be_walked() {
    let mut cluster_el = vec![0x1F, 0x43, 0xB6, 0x75, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
    cluster_el.extend(two_blocks().0[12..].to_vec());
    let at = cluster_at("lavf", None);
    let f = TempFile::new("excerpt-unknown-cluster", &file_with("lavf", None, &cluster_el, &[cue(0, 2, at, None)]));
    let out = out_file();
    assert!(excerpt(f.path(), &[1], out.path(), None, false).is_none());
}

#[test]
fn excerpt_is_none_when_a_block_is_cued_at_two_different_times() {
    let (cluster_el, relative) = two_blocks();
    let at = cluster_at("test", Some("2"));
    let points = [cue(1000, 2, at, Some(relative[0])), cue(3000, 2, at, Some(relative[0]))];
    let f = TempFile::new("excerpt-two-times", &file_with("test", Some("2"), &cluster_el, &points));
    let out = out_file();
    assert!(excerpt(f.path(), &[1], out.path(), None, false).is_none());
}
