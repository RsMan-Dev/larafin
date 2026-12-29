//! The blocks of a Matroska file and the clusters that hold them, read at their offsets.

use std::fs::File;

use crate::ebml::{BLOCK, BLOCK_GROUP, CLUSTER, SIMPLE_BLOCK, TIMESTAMP, children, header, uint, vint};
use crate::reads::{head, pread, pread_upto};

/// The longest header of a BlockGroup: an id of one byte, a size of eight.
const GROUP_HEADER: usize = 9;
/// Larger blocks are not read: a subtitle block is a line or a picture.
const BLOCK_LIMIT: u64 = 16 << 20;

/// The id of the element at `at`, the offset just past it, and for a SimpleBlock or BlockGroup its track number and
/// timecode (relative to its cluster). One read of the element's first bytes: a BlockGroup's Block must come within them.
/// The read stops at the end of the file: a block in its last bytes is shorter than the read, and still a block.
pub(crate) fn probe(f: &File, at: u64) -> Option<(u32, u64, u64, i64)> {
    let bytes = pread_upto(f, at, 80)?;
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
pub(crate) fn cluster_body(f: &File, at: u64) -> Option<(u64, u64)> {
    let (id, size, body) = head(f, at)?;
    if id != CLUSTER || size == u64::MAX {
        return None;
    }
    Some((body, body.checked_add(size)?))
}

/// The Timestamp of a cluster: it comes first in the cluster, so only the first few children are read.
pub(crate) fn cluster_stamp(f: &File, body: u64, end: u64) -> Option<u64> {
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

/// The whole element at `at`: its first 4 KB, then the rest when it is larger.
pub(crate) fn element_at(f: &File, at: u64) -> Option<Vec<u8>> {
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
pub(crate) fn block_fields(elem: &[u8]) -> Option<(u32, u64, i64, usize)> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ebml::{BLOCK_GROUP as GROUP, TRACK_ENTRY};
    use crate::fixture::{TempFile, block, cluster, element};

    /// A file's bytes, padded so that a probe of 80 bytes at its start finds them all.
    fn padded(bytes: Vec<u8>) -> Vec<u8> {
        let mut bytes = bytes;
        bytes.extend(vec![0; 80]);
        bytes
    }

    fn open(name: &str, bytes: &[u8]) -> (TempFile, File) {
        let f = TempFile::new(name, bytes);
        let file = File::open(f.path()).unwrap();
        (f, file)
    }

    #[test]
    fn probe_gives_the_track_and_the_timecode_of_a_simple_block() {
        let (_f, file) = open("blocks-probe-simple", &padded(block(2, -5, b"abc")));
        assert_eq!(probe(&file, 0), Some((SIMPLE_BLOCK, 16, 2, -5)));
    }

    #[test]
    fn probe_finds_a_block_in_the_last_bytes_of_the_file() {
        // Fewer than 80 bytes follow the block: the probe reads what is there, as the walk of a cluster's last block needs.
        let bytes = block(2, -5, b"abc");
        assert!(bytes.len() < 80);
        let (_f, file) = open("blocks-probe-tail", &bytes);
        assert_eq!(probe(&file, 0), Some((SIMPLE_BLOCK, bytes.len() as u64, 2, -5)));
    }

    #[test]
    fn probe_gives_no_track_to_an_element_that_is_not_a_block() {
        let (_f, file) = open("blocks-probe-timestamp", &padded(element(TIMESTAMP, &[7])));
        assert_eq!(probe(&file, 0), Some((TIMESTAMP, 10, 0, 0)));
    }

    #[test]
    fn probe_finds_the_block_of_a_block_group() {
        let group = element(GROUP, &element(BLOCK, &[0x81, 0, 3, 0, b'x']));
        let (_f, file) = open("blocks-probe-group", &padded(group.clone()));
        assert_eq!(probe(&file, 0), Some((GROUP, group.len() as u64, 1, 3)));
    }

    #[test]
    fn cluster_body_gives_the_body_and_where_it_ends() {
        let bytes = cluster(0, &[block(1, 0, b"a")]);
        let (_f, file) = open("blocks-cluster-body", &bytes);
        assert_eq!(cluster_body(&file, 0), Some((12, bytes.len() as u64)));
    }

    #[test]
    fn cluster_body_is_none_for_a_cluster_of_unknown_size() {
        let mut bytes = vec![0x1F, 0x43, 0xB6, 0x75, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
        bytes.extend(block(1, 0, b"a"));
        let (_f, file) = open("blocks-cluster-unknown", &bytes);
        assert_eq!(cluster_body(&file, 0), None);
    }

    #[test]
    fn cluster_stamp_reads_the_timestamp_of_the_cluster() {
        let bytes = cluster(42, &[block(1, 0, b"a")]);
        let (_f, file) = open("blocks-stamp", &bytes);
        assert_eq!(cluster_stamp(&file, 12, bytes.len() as u64), Some(42));
    }

    #[test]
    fn cluster_stamp_is_none_for_a_cluster_without_a_timestamp() {
        let bytes = element(CLUSTER, &block(1, 0, b"a"));
        let (_f, file) = open("blocks-stamp-missing", &bytes);
        assert_eq!(cluster_stamp(&file, 12, bytes.len() as u64), None);
    }

    #[test]
    fn element_at_reads_a_whole_block() {
        let bytes = block(1, 0, b"hello");
        let (_f, file) = open("blocks-element", &bytes);
        assert_eq!(element_at(&file, 0), Some(bytes));
    }

    #[test]
    fn element_at_reads_a_block_longer_than_the_first_read() {
        let bytes = block(1, 0, &vec![7; 5000]);
        let (_f, file) = open("blocks-element-long", &bytes);
        assert_eq!(element_at(&file, 0), Some(bytes));
    }

    #[test]
    fn element_at_takes_the_block_group_that_holds_a_bare_block() {
        let group = element(GROUP, &element(BLOCK, &[0x81, 0, 3, 0, b'x']));
        let (_f, file) = open("blocks-element-group", &group);
        assert_eq!(element_at(&file, 9), Some(group));
    }

    #[test]
    fn element_at_is_none_for_a_block_that_claims_more_than_the_file_holds() {
        let bytes = [0xA3, 0x01, 0, 0, 0, 0, 0, 0x03, 0xE8, 0x82, 0, 0, 0x80];
        let (_f, file) = open("blocks-element-short", &bytes);
        assert_eq!(element_at(&file, 0), None);
    }

    #[test]
    fn element_at_is_none_for_a_block_over_the_block_limit() {
        let mut bytes = vec![0xA3, 0x01];
        bytes.extend(&(BLOCK_LIMIT + 1).to_be_bytes()[1..]);
        bytes.extend(&[0x81, 0, 0, 0x80]);
        let (_f, file) = open("blocks-element-limit", &bytes);
        assert_eq!(element_at(&file, 0), None);
    }

    #[test]
    fn block_fields_reads_the_track_timecode_and_where_the_timecode_is() {
        assert_eq!(block_fields(&block(3, 7, b"xy")), Some((SIMPLE_BLOCK, 3, 7, 10)));
    }

    #[test]
    fn block_fields_reads_the_block_inside_a_block_group() {
        let group = element(GROUP, &element(BLOCK, &[0x81, 0, 3, 0, b'x']));
        assert_eq!(block_fields(&group), Some((GROUP, 1, 3, 19)));
    }

    #[test]
    fn block_fields_is_none_for_an_element_that_is_not_a_block() {
        assert_eq!(block_fields(&element(TRACK_ENTRY, &[1])), None);
    }
}
