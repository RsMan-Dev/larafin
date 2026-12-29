//! The element ids, sizes and children of the EBML that a Matroska file is made of.

pub(crate) const EBML: u32 = 0x1A45_DFA3;
pub(crate) const SEGMENT: u32 = 0x1853_8067;
pub(crate) const SEEK_HEAD: u32 = 0x114D_9B74;
pub(crate) const SEEK: u32 = 0x4DBB;
pub(crate) const SEEK_ID: u32 = 0x53AB;
pub(crate) const SEEK_POSITION: u32 = 0x53AC;
pub(crate) const INFO: u32 = 0x1549_A966;
pub(crate) const TIMESTAMP_SCALE: u32 = 0x2A_D7B1;
pub(crate) const TRACKS: u32 = 0x1654_AE6B;
pub(crate) const TRACK_ENTRY: u32 = 0xAE;
pub(crate) const TRACK_NUMBER: u32 = 0xD7;
pub(crate) const TRACK_TYPE: u32 = 0x83;
pub(crate) const TRACK_UID: u32 = 0x73C5;
pub(crate) const CLUSTER: u32 = 0x1F43_B675;
pub(crate) const TIMESTAMP: u32 = 0xE7;
pub(crate) const SIMPLE_BLOCK: u32 = 0xA3;
pub(crate) const BLOCK_GROUP: u32 = 0xA0;
pub(crate) const BLOCK: u32 = 0xA1;
pub(crate) const CUES: u32 = 0x1C53_BB6B;
pub(crate) const CUE_POINT: u32 = 0xBB;
pub(crate) const CUE_TIME: u32 = 0xB3;
pub(crate) const CUE_TRACK_POSITIONS: u32 = 0xB7;
pub(crate) const CUE_TRACK: u32 = 0xF7;
pub(crate) const CUE_CLUSTER_POSITION: u32 = 0xF1;
pub(crate) const CUE_RELATIVE_POSITION: u32 = 0xF0;
pub(crate) const TAGS: u32 = 0x1254_C367;
pub(crate) const ATTACHMENTS: u32 = 0x1941_A469;
pub(crate) const TAG: u32 = 0x7373;
pub(crate) const TARGETS: u32 = 0x63C0;
pub(crate) const TAG_TRACK_UID: u32 = 0x63C5;
pub(crate) const SIMPLE_TAG: u32 = 0x67C8;
pub(crate) const TAG_NAME: u32 = 0x45A3;
pub(crate) const TAG_STRING: u32 = 0x4487;
pub(crate) const MUXING_APP: u32 = 0x4D80;
pub(crate) const WRITING_APP: u32 = 0x5741;

/// Larger index or header elements are not read.
pub(crate) const ELEMENT_LIMIT: u64 = 64 << 20;

/// An EBML variable-length number and its length: an id keeps its length marker, a size drops it.
pub(crate) fn vint(bytes: &[u8], id: bool) -> Option<(u64, usize)> {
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
pub(crate) fn header(bytes: &[u8]) -> Option<(u32, u64, usize)> {
    let (id, a) = vint(bytes, true)?;
    let (size, s) = vint(&bytes[a..], false)?;
    let unknown = size == (1u64 << (7 * s)) - 1;
    Some((u32::try_from(id).ok()?, if unknown { u64::MAX } else { size }, a + s))
}

/// The child elements of a body held in memory.
pub(crate) fn children(mut bytes: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    std::iter::from_fn(move || {
        let (id, size, at) = header(bytes)?;
        let end = usize::try_from(size).map_or(bytes.len(), |size| at.saturating_add(size).min(bytes.len()));
        let body = &bytes[at..end];
        bytes = &bytes[end..];
        Some((id, body))
    })
}

pub(crate) fn uint(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |v, &b| v << 8 | u64::from(b))
}

pub(crate) fn child(bytes: &[u8], id: u32) -> Option<u64> {
    children(bytes).find(|c| c.0 == id).map(|c| uint(c.1))
}

/// The children of a body, each with its declared size: None unless they parse to the body's exact end, so a child that
/// runs past its parent (a cut file) is no index.
pub(crate) fn children_exact(mut bytes: &[u8]) -> Option<Vec<(u32, &[u8])>> {
    let mut out = Vec::new();
    while !bytes.is_empty() {
        let (id, size, at) = header(bytes)?;
        let end = at.checked_add(usize::try_from(size).ok()?)?;
        out.push((id, bytes.get(at..end)?));
        bytes = &bytes[end..];
    }
    Some(out)
}

/// Writes an EBML element with a known size: id, eight-byte size, body.
pub(crate) fn put(out: &mut Vec<u8>, id: u32, body: &[u8]) {
    let bytes = id.to_be_bytes();
    out.extend(&bytes[bytes.iter().take_while(|&&b| b == 0).count()..]);
    out.push(0x01);
    out.extend(&(body.len() as u64).to_be_bytes()[1..]);
    out.extend(body);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vint_keeps_the_length_marker_of_an_id() {
        assert_eq!(vint(&[0x1A, 0x45, 0xDF, 0xA3], true), Some((0x1A45_DFA3, 4)));
    }

    #[test]
    fn vint_drops_the_length_marker_of_a_size() {
        assert_eq!(vint(&[0x81], false), Some((1, 1)));
        assert_eq!(vint(&[0x40, 0x02], false), Some((2, 2)));
    }

    #[test]
    fn vint_is_none_when_its_bytes_are_cut_short() {
        assert_eq!(vint(&[0x40], false), None);
        assert_eq!(vint(&[], true), None);
    }

    #[test]
    fn header_reads_an_unknown_size_as_the_largest_number() {
        let bytes = [0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
        assert_eq!(header(&bytes), Some((SEGMENT, u64::MAX, 12)));
    }

    #[test]
    fn children_are_cut_at_the_end_of_their_body() {
        let body = [0xAE, 0x85, 1, 2];
        assert_eq!(children(&body).map(|c| (c.0, c.1.len())).collect::<Vec<_>>(), vec![(TRACK_ENTRY, 2)]);
    }

    #[test]
    fn children_exact_gives_each_child_of_a_body_that_ends_exactly() {
        let body = [0xAE, 0x82, 1, 2, 0xAE, 0x81, 9];
        let sizes = children_exact(&body).map(|kids| kids.iter().map(|k| k.1.len()).collect::<Vec<_>>());
        assert_eq!(sizes, Some(vec![2, 1]));
    }

    #[test]
    fn children_exact_is_none_when_a_child_runs_past_its_body() {
        assert_eq!(children_exact(&[0xAE, 0x85, 1, 2]).map(|kids| kids.len()), None);
    }

    #[test]
    fn child_reads_an_unsigned_number_big_endian() {
        assert_eq!(child(&[0xD7, 0x82, 0x01, 0x00], TRACK_NUMBER), Some(256));
    }

    #[test]
    fn put_writes_an_id_without_its_leading_zero_bytes_and_an_eight_byte_size() {
        let mut out = Vec::new();
        put(&mut out, 0x4DBB, &[]);
        assert_eq!(out, [0x4D, 0xBB, 0x01, 0, 0, 0, 0, 0, 0, 0]);
        let mut out = Vec::new();
        put(&mut out, 0xA3, &[9]);
        assert_eq!(out, [0xA3, 0x01, 0, 0, 0, 0, 0, 0, 1, 9]);
    }
}
