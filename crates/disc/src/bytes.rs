use std::path::Path;

/// Big-endian numbers read by position: None past the end.
pub(crate) struct Bytes(pub(crate) Vec<u8>);

impl Bytes {
    pub(crate) fn of(path: &Path) -> Option<Bytes> {
        // The indexes of a disc are small: a larger file is none.
        let small = std::fs::metadata(path).ok()?.len() < 16 << 20;
        small.then(|| std::fs::read(path).ok().map(Bytes)).flatten()
    }

    pub(crate) fn uint(&self, at: usize, len: usize) -> Option<usize> {
        Some(self.0.get(at..at.checked_add(len)?)?.iter().fold(0, |n, &b| n << 8 | usize::from(b)))
    }

    pub(crate) fn text(&self, at: usize, len: usize) -> Option<String> {
        let text = std::str::from_utf8(self.0.get(at..at.checked_add(len)?)?).ok()?;
        Some(text.trim_matches(|c: char| !c.is_ascii_alphanumeric()).to_owned())
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::scratch;

    #[test]
    fn a_number_is_read_big_endian() {
        assert_eq!(Bytes(vec![1, 2, 3]).uint(0, 3), Some(0x01_02_03));
        assert_eq!(Bytes(vec![1, 2, 3]).uint(1, 2), Some(0x02_03));
    }

    #[test]
    fn a_number_past_the_end_is_none() {
        assert_eq!(Bytes(vec![1, 2, 3]).uint(2, 2), None);
        assert_eq!(Bytes(vec![1, 2, 3]).uint(usize::MAX, 2), None);
    }

    #[test]
    fn a_text_is_trimmed_of_its_padding() {
        assert_eq!(Bytes(b"..fra..".to_vec()).text(2, 3), Some("fra".to_owned()));
        assert_eq!(Bytes(b"\0\0".to_vec()).text(0, 2), Some(String::new()));
    }

    #[test]
    fn a_text_that_is_no_utf8_is_none() {
        assert_eq!(Bytes(vec![0xFF, 0xFE]).text(0, 2), None);
    }

    #[test]
    fn an_index_is_read_only_below_16_mebibytes() {
        let dir = scratch("bytes-size");
        let big = dir.join("big.bdmv");
        std::fs::File::create(&big).unwrap().set_len(16 << 20).unwrap();
        assert!(Bytes::of(&big).is_none());
        let small = dir.join("small.bdmv");
        std::fs::write(&small, [1, 2]).unwrap();
        assert_eq!(Bytes::of(&small).map(|bytes| bytes.0), Some(vec![1, 2]));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
