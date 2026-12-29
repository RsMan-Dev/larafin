//! The key frames of a Matroska file: the times of the video track's Cues.

use std::path::Path;

use crate::ebml::{CUE_POINT, CUE_TIME, CUE_TRACK, CUE_TRACK_POSITIONS, child, children};
use crate::index::{Index, VIDEO};

/// The times in seconds of the first video track's key frames listed in the `Cues` of `file`; none when the file is not
/// Matroska or has no index.
pub fn keyframes(file: &Path) -> Option<Vec<f64>> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ebml::{CUES, SEEK_HEAD};
    use crate::fixture::{TempFile, block, cluster, cue, cues, file, header, offsets, seek, seek_head, track, tracks, info};
    use crate::index::{SUBTITLE, VIDEO};

    /// Cues of the video track at the times `times`, in ticks of a millisecond.
    fn video_cues(times: &[u64]) -> Vec<u8> {
        let points: Vec<Vec<u8>> = times.iter().map(|&t| cue(t, 1, 0, None)).collect();
        cues(&points)
    }

    fn video_tracks() -> Vec<u8> {
        tracks(&[track(1, VIDEO, 1)])
    }

    /// The children of a file whose first SeekHead names a second one, and that names the Cues: `second` and `cues_at` are
    /// their positions in the Segment's body.
    fn second_seek_head_file(second: u64, cues_at: u64) -> Vec<Vec<u8>> {
        vec![
            seek_head(&[seek(SEEK_HEAD, second)]),
            info("test"),
            video_tracks(),
            cluster(0, &[block(1, 0, b"frame")]),
            seek_head(&[seek(CUES, cues_at)]),
            video_cues(&[0]),
        ]
    }

    #[test]
    fn keyframes_gives_the_cue_times_of_the_video_track_in_seconds() {
        let bytes = file(&[info("test"), video_tracks(), video_cues(&[0, 2000])]);
        let f = TempFile::new("keyframes-seconds", &bytes);
        assert_eq!(keyframes(f.path()), Some(vec![0.0, 2.0]));
    }

    #[test]
    fn keyframes_leaves_out_the_cues_of_other_tracks() {
        let audio_cue = cue(500, 2, 0, None);
        let bytes = file(&[
            info("test"),
            tracks(&[track(1, VIDEO, 1), track(2, SUBTITLE, 2)]),
            cues(&[audio_cue, cue(1000, 1, 0, None)]),
        ]);
        let f = TempFile::new("keyframes-other-tracks", &bytes);
        assert_eq!(keyframes(f.path()), Some(vec![1.0]));
    }

    #[test]
    fn keyframes_sorts_the_times_and_drops_repeated_ones() {
        let bytes = file(&[info("test"), video_tracks(), video_cues(&[3000, 1000, 1000])]);
        let f = TempFile::new("keyframes-sorted", &bytes);
        assert_eq!(keyframes(f.path()), Some(vec![1.0, 3.0]));
    }

    #[test]
    fn keyframes_is_none_without_a_video_track() {
        let bytes = file(&[info("test"), tracks(&[track(1, SUBTITLE, 1)]), video_cues(&[0])]);
        let f = TempFile::new("keyframes-no-video", &bytes);
        assert_eq!(keyframes(f.path()), None);
    }

    #[test]
    fn keyframes_is_none_when_the_file_has_no_cues() {
        let bytes = file(&[info("test"), video_tracks(), cluster(0, &[block(1, 0, b"frame")])]);
        let f = TempFile::new("keyframes-no-cues", &bytes);
        assert_eq!(keyframes(f.path()), None);
    }

    #[test]
    fn keyframes_is_none_for_an_empty_file() {
        let f = TempFile::new("keyframes-empty", &[]);
        assert_eq!(keyframes(f.path()), None);
    }

    #[test]
    fn keyframes_is_none_for_bytes_that_are_not_matroska() {
        let f = TempFile::new("keyframes-not-matroska", b"this is not a Matroska file at all");
        assert_eq!(keyframes(f.path()), None);
    }

    #[test]
    fn keyframes_is_none_for_a_segment_of_unknown_size() {
        let mut bytes = header();
        bytes.extend([0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        bytes.extend([info("test"), video_tracks(), video_cues(&[0])].concat());
        let f = TempFile::new("keyframes-unknown-segment", &bytes);
        assert_eq!(keyframes(f.path()), None);
    }

    #[test]
    fn keyframes_is_none_when_the_cues_run_past_the_end_of_the_file() {
        let mut cues_el = video_cues(&[0]);
        cues_el.truncate(cues_el.len() - 4);
        let f = TempFile::new("keyframes-cut-cues", &file(&[info("test"), video_tracks(), cues_el]));
        assert_eq!(keyframes(f.path()), None);
    }

    #[test]
    fn keyframes_is_none_when_the_segment_runs_past_the_end_of_the_file() {
        let mut bytes = file(&[info("test"), video_tracks(), video_cues(&[0])]);
        bytes.truncate(bytes.len() - 3);
        let f = TempFile::new("keyframes-cut-segment", &bytes);
        assert_eq!(keyframes(f.path()), None);
    }

    #[test]
    fn keyframes_reads_the_cues_that_a_second_seek_head_names() {
        let at = offsets(&second_seek_head_file(0, 0));
        let f = TempFile::new("keyframes-second-seek-head", &file(&second_seek_head_file(at[4], at[5])));
        assert_eq!(keyframes(f.path()), Some(vec![0.0]));
    }

    #[test]
    fn keyframes_is_none_when_a_second_seek_head_points_past_the_end_of_the_file() {
        let bytes = file(&[
            seek_head(&[seek(SEEK_HEAD, 1 << 40)]),
            info("test"),
            video_tracks(),
            cluster(0, &[block(1, 0, b"frame")]),
            video_cues(&[0]),
        ]);
        let f = TempFile::new("keyframes-far-seek-head", &bytes);
        assert_eq!(keyframes(f.path()), None);
    }
}
