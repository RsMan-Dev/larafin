//! The covers of books: the first picture of a comic archive, the cover an EPUB declares. Read from the file, not the archive.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use flate2::read::DeflateDecoder;

/// Larger entries are refused: a cover is a picture, not a book.
const MAX_ENTRY: u64 = 64 << 20;

struct Entry {
    name: String,
    method: u16,
    csize: u64,
    size: u64,
    offset: u64,
}

/// The cover of a `.cbz` or `.epub` file, as its picture bytes; None for another file, an unreadable one or one without a cover.
pub fn cover(path: &Path) -> Option<Vec<u8>> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "cbz" | "epub") {
        return None;
    }
    let mut file = File::open(path).ok()?;
    if ext == "cbz" { comic_cover(&mut file) } else { epub_cover(&mut file) }
}

/// The first picture of a comic archive by file name, outside the `__MACOSX` folders of macOS archives.
fn comic_cover(file: &mut File) -> Option<Vec<u8>> {
    let first = entries(file)?.into_iter().filter(|e| !e.name.split('/').any(|p| p == "__MACOSX") && is_picture(&e.name)).min_by_key(|e| e.name.to_lowercase())?;
    data(file, &first)
}

fn is_picture(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["jpg", "jpeg", "png", "webp"].iter().any(|ext| lower.ends_with(*ext))
}

/// The picture the package document of an EPUB declares as its cover.
fn epub_cover(file: &mut File) -> Option<Vec<u8>> {
    let entries = entries(file)?;
    let container = String::from_utf8_lossy(&member(file, &entries, "META-INF/container.xml")?).into_owned();
    let opf_path = attr(elements(&container, "<rootfile ").next()?, "full-path")?.to_owned();
    let opf = String::from_utf8_lossy(&member(file, &entries, &opf_path)?).into_owned();
    let href = cover_href(&opf)?;
    let image = match opf_path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{href}"),
        None => href.to_owned(),
    };
    member(file, &entries, &image)
}

/// The `href` of the cover item of a package document, by its `cover-image` property or the `cover` meta.
fn cover_href(opf: &str) -> Option<&str> {
    let items: Vec<&str> = elements(opf, "<item ").collect();
    let declared = elements(opf, "<meta ").find(|m| attr(m, "name") == Some("cover")).and_then(|m| attr(m, "content"));
    let item = items.iter().copied().find(|t| attr(t, "properties").is_some_and(|p| p.contains("cover-image"))).or_else(|| {
        let id = declared?;
        items.iter().copied().find(|t| attr(t, "id") == Some(id))
    })?;
    attr(item, "href")
}

/// The start tags beginning with `open` (like "<item "), each up to its `>`.
fn elements<'a>(xml: &'a str, open: &'a str) -> impl Iterator<Item = &'a str> {
    xml.split(open).skip(1).map(|rest| rest.split('>').next().unwrap_or_default())
}

/// The value of attribute `name` in a start tag, quoted with `"` or `'`.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let rest = &tag[tag.find(&format!("{name}="))? + name.len() + 1..];
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let value = &rest[1..];
    Some(&value[..value.find(quote)?])
}

/// The bytes of the archive member `name`, None when there is no such member.
fn member(file: &mut File, entries: &[Entry], name: &str) -> Option<Vec<u8>> {
    data(file, entries.iter().find(|e| e.name == name)?)
}

/// The entries of a ZIP archive, from its central directory found through the end record.
fn entries(file: &mut File) -> Option<Vec<Entry>> {
    let len = file.seek(SeekFrom::End(0)).ok()?;
    let tail_len = len.min(65_557);
    let tail = read_at(file, len - tail_len, tail_len)?;
    let end = tail.windows(4).rposition(|w| w == [0x50, 0x4b, 0x05, 0x06])?;
    let dir = read_at(file, le(&tail, end + 16, 4)?, le(&tail, end + 12, 4)?)?;
    let mut entries = Vec::new();
    let mut at = 0;
    for _ in 0..le(&tail, end + 10, 2)? {
        if le(&dir, at, 4)? != 0x02014b50 {
            return None;
        }
        let name_len = le(&dir, at + 28, 2)? as usize;
        let name = String::from_utf8_lossy(dir.get(at + 46..at + 46 + name_len)?).into_owned();
        let next = at + 46 + name_len + le(&dir, at + 30, 2)? as usize + le(&dir, at + 32, 2)? as usize;
        entries.push(Entry { name, method: le(&dir, at + 10, 2)? as u16, csize: le(&dir, at + 20, 4)?, size: le(&dir, at + 24, 4)?, offset: le(&dir, at + 42, 4)? });
        at = next;
    }
    Some(entries)
}

/// The bytes of an entry, stored or deflated; None for another method, or an entry over 64 MiB.
fn data(file: &mut File, entry: &Entry) -> Option<Vec<u8>> {
    if entry.size.max(entry.csize) > MAX_ENTRY {
        return None;
    }
    let head = read_at(file, entry.offset, 30)?;
    if le(&head, 0, 4)? != 0x04034b50 {
        return None;
    }
    let packed = read_at(file, entry.offset + 30 + le(&head, 26, 2)? + le(&head, 28, 2)?, entry.csize)?;
    match entry.method {
        0 => Some(packed),
        8 => {
            let mut out = Vec::new();
            DeflateDecoder::new(&packed[..]).take(MAX_ENTRY).read_to_end(&mut out).ok()?;
            Some(out)
        }
        _ => None,
    }
}

/// `len` bytes at `at`; None when the file ends before.
fn read_at(file: &mut File, at: u64, len: u64) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut buf = Vec::new();
    file.by_ref().take(len).read_to_end(&mut buf).ok()?;
    (buf.len() as u64 == len).then_some(buf)
}

/// The unsigned little-endian number of `n` bytes at `at`.
fn le(bytes: &[u8], at: usize, n: usize) -> Option<u64> {
    Some(bytes.get(at..at + n)?.iter().rev().fold(0, |acc, &b| acc << 8 | u64::from(b)))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A ZIP archive of stored entries: local headers, central directory, end record.
    fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut body, mut dir) = (Vec::new(), Vec::new());
        for (name, data) in entries {
            let (at, size, n) = (body.len() as u32, data.len() as u32, name.len() as u16);
            body.extend(0x04034b50u32.to_le_bytes());
            body.extend([0u8; 22]);
            body.extend(n.to_le_bytes());
            body.extend([0u8; 2]);
            body.extend(name.bytes());
            body.extend(*data);
            dir.extend(0x02014b50u32.to_le_bytes());
            dir.extend([0u8; 16]);
            dir.extend(size.to_le_bytes());
            dir.extend(size.to_le_bytes());
            dir.extend(n.to_le_bytes());
            dir.extend([0u8; 12]);
            dir.extend(at.to_le_bytes());
            dir.extend(name.bytes());
        }
        let count = (entries.len() as u16).to_le_bytes();
        let mut end = 0x06054b50u32.to_le_bytes().to_vec();
        end.extend([0u8; 4]);
        end.extend(count);
        end.extend(count);
        end.extend((dir.len() as u32).to_le_bytes());
        end.extend((body.len() as u32).to_le_bytes());
        end.extend([0u8; 2]);
        [body, dir, end].concat()
    }

    /// Writes `bytes` to a file named `name` in the temp folder.
    fn write(name: &str, bytes: &[u8]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("larafin-cover-{name}"));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn comic_cover_is_the_first_picture_by_name() {
        let archive = zip(&[("b.png", b"PNGB"), ("a.jpg", b"JPGA"), ("__MACOSX/0.jpg", b"MAC")]);
        assert_eq!(cover(&write("comic.cbz", &archive)), Some(b"JPGA".to_vec()));
    }

    #[test]
    fn epub_cover_is_the_declared_item() {
        let container: &[u8] = br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;
        let opf: &[u8] = br#"<package><manifest><item id="c" href="img/c.jpg" properties="cover-image"/></manifest></package>"#;
        let archive = zip(&[("META-INF/container.xml", container), ("OEBPS/content.opf", opf), ("OEBPS/img/c.jpg", b"JPGC")]);
        assert_eq!(cover(&write("book.epub", &archive)), Some(b"JPGC".to_vec()));
    }

    #[test]
    fn other_files_have_no_cover() {
        assert_eq!(cover(&write("book.pdf", &zip(&[("a.jpg", b"JPGA")]))), None);
        assert_eq!(cover(&write("broken.cbz", b"not a zip at all")), None);
    }
}
