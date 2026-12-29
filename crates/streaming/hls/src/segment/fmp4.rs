/// The fMP4 header of a segment that comes behind its own, and the rest.
pub(crate) fn split(mp4: bool, mut bytes: Vec<u8>) -> (Option<Vec<u8>>, Vec<u8>) {
    match moof(&bytes).filter(|at| mp4 && *at > 0) {
        Some(at) => {
            let body = bytes.split_off(at);
            (Some(bytes), body)
        }
        None => (None, bytes),
    }
}

/// Where the first `moof` box starts: what comes before is the fMP4 header.
pub(crate) fn moof(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    while let Some(head) = bytes.get(at..at + 8) {
        if &head[4..] == b"moof" {
            return Some(at);
        }
        let size = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        at += Some(size).filter(|&s| s >= 8)?;
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn moof_splits_the_fmp4_header() {
        let bytes = [
            &[0, 0, 0, 8][..],
            b"ftyp",
            &[0, 0, 0, 8],
            b"moov",
            &[0, 0, 0, 8],
            b"moof",
        ]
        .concat();
        assert_eq!(super::moof(&bytes), Some(16));
    }
}
