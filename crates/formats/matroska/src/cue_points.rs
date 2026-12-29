//! The cue points of a Matroska file: each one's time, and where the cluster it points at is.

use std::path::Path;

use crate::ebml::{CUE_CLUSTER_POSITION, CUE_POINT, CUE_TIME, CUE_TRACK_POSITIONS, children_exact, uint};
use crate::index::Index;

/// The TimestampScale of a file (nanoseconds per tick), and its cue points as (time in ticks, position of the cluster).
pub struct CuePoints {
    pub scale: u64,
    pub points: Vec<(u64, u64)>,
}

/// The cue points of `file`, in the order its Cues list them; a point without a time or a cluster is left out. None when
/// the file is not Matroska, has no Cues, or its Cues are longer than `max_cues` bytes.
pub fn cue_points(file: &Path, max_cues: u64) -> Option<CuePoints> {
    let index = Index::open(file)?;
    let cues = index.cues.as_ref()?;
    if cues.len() as u64 > max_cues {
        return None;
    }
    let mut points = Vec::new();
    for (id, point) in children_exact(cues)? {
        if id != CUE_POINT {
            continue;
        }
        let (mut time, mut position) = (None, None);
        for (id, child) in children_exact(point)? {
            match id {
                CUE_TIME => time = uint_within_8(child),
                // The first track position that names a cluster: a point's others name the same one for another track.
                CUE_TRACK_POSITIONS if position.is_none() => position = first_cluster_position(child)?,
                _ => {}
            }
        }
        if let (Some(time), Some(position)) = (time, position) {
            points.push((time, index.segment.checked_add(position)?));
        }
    }
    Some(CuePoints { scale: index.scale, points })
}

/// The CueClusterPosition of a CueTrackPositions, its first one. None when malformed; `Some(None)` when it has none.
fn first_cluster_position(track: &[u8]) -> Option<Option<u64>> {
    for (id, body) in children_exact(track)? {
        if id == CUE_CLUSTER_POSITION {
            return Some(uint_within_8(body));
        }
    }
    Some(None)
}

/// An unsigned integer element's value; None when it is wider than 8 bytes.
fn uint_within_8(body: &[u8]) -> Option<u64> {
    (body.len() <= 8).then(|| uint(body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ebml::SEGMENT;
    use crate::fixture::{TempFile, block, cluster, cue, cues, element, file, header, info};

    #[test]
    fn cue_points_gives_each_time_and_the_position_of_its_cluster() {
        // The Cues come before the first Cluster, so the index needs no seek head.
        let bytes = file(&[info("test"), cues(&[cue(0, 1, 0, None), cue(2000, 1, 40, None)]), cluster(0, &[block(1, 0, b"frame")])]);
        let f = TempFile::new("cue-points", &bytes);
        let segment_body = (header().len() + element(SEGMENT, &[]).len()) as u64;
        let got = cue_points(f.path(), 1 << 20).unwrap();
        assert_eq!(got.scale, 1_000_000);
        assert_eq!(got.points, vec![(0, segment_body), (2000, segment_body + 40)]);
    }

    #[test]
    fn cue_points_is_none_for_cues_longer_than_the_limit() {
        let bytes = file(&[info("test"), cues(&[cue(0, 1, 0, None), cue(2000, 1, 40, None)]), cluster(0, &[block(1, 0, b"frame")])]);
        let f = TempFile::new("cue-points-limit", &bytes);
        assert!(cue_points(f.path(), 4).is_none());
    }
}
