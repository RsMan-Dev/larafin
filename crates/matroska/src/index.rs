//! The header and the index of a Matroska file: its Info, its tracks and its Cues, and where the other elements are.

use std::fs::File;
use std::path::Path;

use crate::ebml::{
    ATTACHMENTS, CLUSTER, CUES, EBML, ELEMENT_LIMIT, INFO, MUXING_APP, SEEK, SEEK_HEAD, SEEK_ID, SEEK_POSITION, SEGMENT, TAGS, TIMESTAMP_SCALE,
    TRACK_ENTRY, TRACK_NUMBER, TRACK_TYPE, TRACK_UID, TRACKS, WRITING_APP, child, children, children_exact,
};
use crate::reads::{head, pread};

/// The track types of Matroska: video, subtitle.
pub(crate) const VIDEO: u64 = 1;
pub(crate) const SUBTITLE: u64 = 0x11;

/// A track of the file: its position is its ffmpeg stream index, among the tracks.
pub(crate) struct Track {
    pub(crate) number: u64,
    pub(crate) kind: u64,
    pub(crate) uid: Option<u64>,
    /// The TrackEntry body, kept as it is so the codec data and the language stay right.
    pub(crate) body: Vec<u8>,
}

/// The parts of a Matroska file's header and index that are read here.
pub(crate) struct Index {
    pub(crate) file: File,
    /// The EBML header element, raw.
    pub(crate) header: Vec<u8>,
    /// The start of the Segment's body.
    pub(crate) segment: u64,
    pub(crate) scale: u64,
    /// The Info body, raw.
    pub(crate) info: Option<Vec<u8>>,
    pub(crate) tracks: Vec<Track>,
    /// The Cues body.
    pub(crate) cues: Option<Vec<u8>>,
    /// Where the Tags element is, as the seek head names it.
    pub(crate) tags_at: Option<u64>,
    /// The muxing and writing applications named in Info, in lower case.
    pub(crate) writer: String,
    /// Where the first cluster is.
    pub(crate) first_cluster: Option<u64>,
    /// Where the Attachments element is: the fonts.
    pub(crate) attachments_at: Option<u64>,
}

impl Index {
    /// The index of `path`, from its header and its seek head: the walk stops once the `Cues` are read and the first cluster is
    /// met (a file made to be streamed has them in that order). None when the
    /// file is not Matroska or has no `Cues`.
    pub(crate) fn open(path: &Path) -> Option<Index> {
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

#[cfg(test)]
mod tests {
    use super::*;

    use crate::fixture::{TempFile, element, file, header, info, track, tracks};

    #[test]
    fn open_reads_the_tracks_and_the_writer() {
        let bytes = file(&[info("lavf"), tracks(&[track(1, VIDEO, 1), track(2, SUBTITLE, 2)])]);
        let f = TempFile::new("index-tracks", &bytes);
        let index = Index::open(f.path()).unwrap();
        assert_eq!(index.tracks.iter().map(|t| t.kind).collect::<Vec<_>>(), vec![VIDEO, SUBTITLE]);
        assert!(index.writer.contains("lavf"));
    }

    #[test]
    fn open_has_no_cues_when_the_file_has_none() {
        let bytes = file(&[info("test"), tracks(&[track(1, VIDEO, 1)])]);
        let f = TempFile::new("index-no-cues", &bytes);
        let index = Index::open(f.path()).unwrap();
        assert!(index.cues.is_none());
    }

    #[test]
    fn open_is_none_when_the_cues_do_not_parse_to_their_end() {
        let bytes = file(&[info("test"), tracks(&[track(1, VIDEO, 1)]), element(CUES, &[0xBB, 0x85, 0x01, 0x02])]);
        let f = TempFile::new("index-cut-cues", &bytes);
        assert!(Index::open(f.path()).is_none());
    }

    #[test]
    fn open_is_none_for_an_empty_file() {
        let f = TempFile::new("index-empty", &[]);
        assert!(Index::open(f.path()).is_none());
    }

    #[test]
    fn open_is_none_for_a_header_cut_short() {
        let f = TempFile::new("index-cut-header", &header()[..6]);
        assert!(Index::open(f.path()).is_none());
    }

    #[test]
    fn open_is_none_for_a_file_whose_first_element_is_not_the_ebml_header() {
        let f = TempFile::new("index-no-ebml", &element(INFO, &[0; 4]));
        assert!(Index::open(f.path()).is_none());
    }
}
