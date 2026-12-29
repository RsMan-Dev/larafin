//! The covers of books: the first picture of a comic archive, the cover an EPUB declares. Read from the file, not the archive.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use zip::ZipArchive;

use larafin_xml::{Node, tree};

/// Larger entries are refused: a cover is a picture, not a book.
const MAX_ENTRY: u64 = 64 << 20;

/// The cover of a `.cbz` or `.epub` file, as its picture bytes; None for another file, an unreadable one or one without a cover.
pub fn cover(path: &Path) -> Option<Vec<u8>> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "cbz" | "epub") {
        return None;
    }
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    if ext == "cbz" { comic_cover(&mut zip) } else { epub_cover(&mut zip) }
}

/// The first picture of a comic archive by file name, outside the `__MACOSX` folders of macOS archives.
fn comic_cover(zip: &mut ZipArchive<File>) -> Option<Vec<u8>> {
    let first = zip.file_names().flatten().filter(|name| !name.split('/').any(|p| p == "__MACOSX") && is_picture(name)).min_by_key(|name| name.to_lowercase())?.into_owned();
    member(zip, &first)
}

fn is_picture(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["jpg", "jpeg", "png", "webp"].iter().any(|ext| lower.ends_with(*ext))
}

/// The picture the package document of an EPUB declares as its cover.
fn epub_cover(zip: &mut ZipArchive<File>) -> Option<Vec<u8>> {
    let opf_path = package_path(zip)?;
    let opf = document(zip, &opf_path)?;
    let href = cover_href(&opf)?;
    let image = match opf_path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{href}"),
        None => href.to_owned(),
    };
    member(zip, &image)
}

/// The path of the package document of an EPUB, as its container names it.
pub(super) fn package_path(zip: &mut ZipArchive<File>) -> Option<String> {
    let container = document(zip, "META-INF/container.xml")?;
    Some(container.all("rootfile").first()?.attr("full-path")?.to_owned())
}

/// The `href` of the cover item of a package document, by its `cover-image` property or the `cover` meta.
fn cover_href(opf: &Node) -> Option<&str> {
    let items = opf.all("item");
    let declared = opf.all("meta").into_iter().find(|m| m.attr("name") == Some("cover")).and_then(|m| m.attr("content"));
    let item = items.iter().copied().find(|t| t.attr("properties").is_some_and(|p| p.contains("cover-image"))).or_else(|| {
        let id = declared?;
        items.iter().copied().find(|t| t.attr("id") == Some(id))
    })?;
    item.attr("href")
}

/// The XML document of the archive member `name`, None when it is missing or not read.
pub(super) fn document(zip: &mut ZipArchive<File>, name: &str) -> Option<Node> {
    tree(&String::from_utf8_lossy(&member(zip, name)?))
}

/// The bytes of the archive member `name`, None when there is no such member or it is over 64 MiB.
pub(super) fn member(zip: &mut ZipArchive<File>, name: &str) -> Option<Vec<u8>> {
    let entry = zip.by_name(name).ok()?;
    if entry.size().max(entry.compressed_size()) > MAX_ENTRY {
        return None;
    }
    let mut out = Vec::new();
    entry.take(MAX_ENTRY).read_to_end(&mut out).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};
    use std::path::PathBuf;

    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    /// A ZIP archive of deflated entries, written by the `zip` crate.
    fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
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
