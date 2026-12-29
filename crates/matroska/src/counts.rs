//! The NUMBER_OF_FRAMES that mkvmerge writes into the Tags of a Matroska file, by track.

use std::collections::HashMap;

use crate::ebml::{ELEMENT_LIMIT, SIMPLE_TAG, TAG, TAG_NAME, TAG_STRING, TAG_TRACK_UID, TAGS, TARGETS, child, children};
use crate::index::Index;
use crate::reads::{head, pread};

/// The NUMBER_OF_FRAMES statistics of each track by its UID: the block count mkvmerge writes into the Tags. A file made again
/// from another may hold several, the old one's or the same twice. Empty when the file has no such Tags; None when they can
/// not be read.
pub(crate) fn frames(index: &Index) -> Option<HashMap<u64, Vec<u64>>> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ebml::TAGS as TAGS_ID;
    use crate::fixture::{TempFile, file, frames_tag, info, seek, seek_head, tags, track, tracks};
    use crate::index::VIDEO;

    /// A file whose SeekHead names its Tags, which hold `entries`, after an Info and a video track.
    fn with_tags(entries: Vec<u8>) -> Vec<u8> {
        let before = seek_head(&[seek(TAGS_ID, 0)]).len() + info("test").len() + tracks(&[track(1, VIDEO, 1)]).len();
        file(&[
            seek_head(&[seek(TAGS_ID, before as u64)]),
            info("test"),
            tracks(&[track(1, VIDEO, 1)]),
            entries,
        ])
    }

    #[test]
    fn frames_counts_each_track_by_its_uid() {
        let bytes = with_tags(tags(&[frames_tag(7, "42\0"), frames_tag(9, "3")]));
        let f = TempFile::new("counts-by-uid", &bytes);
        let index = Index::open(f.path()).unwrap();
        assert_eq!(frames(&index), Some(HashMap::from([(7, vec![42]), (9, vec![3])])));
    }

    #[test]
    fn frames_keeps_every_count_a_track_has() {
        let bytes = with_tags(tags(&[frames_tag(7, "42"), frames_tag(7, "40")]));
        let f = TempFile::new("counts-repeated", &bytes);
        let index = Index::open(f.path()).unwrap();
        assert_eq!(frames(&index), Some(HashMap::from([(7, vec![42, 40])])));
    }

    #[test]
    fn frames_is_empty_when_the_file_has_no_tags() {
        let bytes = file(&[info("test"), tracks(&[track(1, VIDEO, 1)])]);
        let f = TempFile::new("counts-no-tags", &bytes);
        let index = Index::open(f.path()).unwrap();
        assert_eq!(frames(&index), Some(HashMap::new()));
    }

    #[test]
    fn frames_skips_a_count_that_is_not_a_number() {
        let bytes = with_tags(tags(&[frames_tag(7, "many")]));
        let f = TempFile::new("counts-not-number", &bytes);
        let index = Index::open(f.path()).unwrap();
        assert_eq!(frames(&index), Some(HashMap::new()));
    }

    #[test]
    fn frames_is_none_when_the_tags_run_past_the_end_of_the_file() {
        let mut entries = tags(&[frames_tag(7, "42")]);
        entries.truncate(entries.len() - 3);
        let f = TempFile::new("counts-cut", &with_tags(entries));
        let index = Index::open(f.path()).unwrap();
        assert_eq!(frames(&index), None);
    }

    #[test]
    fn frames_is_none_when_the_seek_head_names_another_element_as_tags() {
        let bytes = file(&[seek_head(&[seek(TAGS_ID, 0)]), info("test"), tracks(&[track(1, VIDEO, 1)])]);
        let f = TempFile::new("counts-wrong-element", &bytes);
        let index = Index::open(f.path()).unwrap();
        assert_eq!(frames(&index), None);
    }
}
