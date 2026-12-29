//! The metadata a book file holds: its sidecar or EPUB package document (OPF), and the ComicInfo.xml of a comic archive.
//! A file that cannot be read gives none, never an error.

use std::collections::BTreeMap;
use std::fs::File;
use std::path::Path;

use laravel::time::civil::Date;
use zip::ZipArchive;

use crate::covers::{member, package_path};
use larafin_xml::tree;

/// What a book file says about its book: its fields, and the people, genres and identifiers it links.
#[derive(Debug, Default, PartialEq)]
pub struct Book {
    pub name: Option<String>,
    pub sort_name: Option<String>,
    pub overview: Option<String>,
    pub year: Option<i32>,
    pub premiere: Option<Date>,
    pub original_language: Option<String>,
    pub original_title: Option<String>,
    pub index_number: Option<i32>,
    pub community_rating: Option<f64>,
    pub studios: Vec<String>,
    pub genres: Vec<String>,
    pub provider_ids: BTreeMap<String, String>,
    pub people: Vec<(String, &'static str)>,
}

/// The metadata of a book file: its sidecar `.opf` when the folder lists one, else the package of an EPUB or the
/// ComicInfo.xml of a `.cbz`; empty for any other file or one that cannot be read.
pub fn book_meta(path: &Path, listed_sidecar: Option<&Path>) -> Book {
    if let Some(xml) = listed_sidecar.and_then(|p| std::fs::read_to_string(p).ok()) {
        return read_opf(&xml);
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    if !matches!(ext.as_str(), "epub" | "cbz") {
        return Book::default();
    }
    let Some(mut zip) = File::open(path).ok().and_then(|f| ZipArchive::new(f).ok()) else { return Book::default() };
    let meta = if ext == "epub" { package_path(&mut zip).and_then(|p| text(&mut zip, &p)).map(|xml| read_opf(&xml)) } else { text(&mut zip, "ComicInfo.xml").map(|xml| read_comic_info(&xml)) };
    meta.unwrap_or_default()
}

/// The text of an archive member, its bytes read as UTF-8 with the invalid bytes replaced.
fn text(zip: &mut ZipArchive<File>, name: &str) -> Option<String> {
    Some(String::from_utf8_lossy(&member(zip, name)?).into_owned())
}

/// The metadata of an OPF package document, as Jellyfin's `OpfReader` reads it.
fn read_opf(xml: &str) -> Book {
    let Some(root) = tree(xml) else { return Book::default() };
    let titles = root.all("dc:title");
    let metas = root.all("meta");
    let title_by_id = |id: &str| titles.iter().find(|t| t.attr("id") == Some(id)).map(|t| t.text.as_str());
    let content = |name: &str| metas.iter().find(|m| m.attr("name") == Some(name)).and_then(|m| m.attr("content"));
    let first = |name: &str| root.all(name).first().map(|n| n.text.clone()).filter(|t| !t.is_empty());

    // The main title is the one a `title-type` refinement names "main"; else the first title.
    let main = metas.iter().filter(|m| m.attr("property") == Some("title-type") && m.text.eq_ignore_ascii_case("main")).find_map(|m| title_by_id(m.attr("refines")?.trim_start_matches('#')));
    let name = main.or(titles.first().map(|t| t.text.as_str())).filter(|t| !t.is_empty()).map(str::to_owned);
    let file_as = metas.iter().filter(|m| m.attr("property") == Some("file-as")).find(|m| m.attr("refines").is_some_and(|r| title_by_id(r.trim_start_matches('#')).is_some())).map(|m| m.text.as_str());
    let sort_name = file_as.or_else(|| content("calibre:title_sort")).filter(|s| !s.is_empty()).map(str::to_owned);

    let number = |name: &str| content(name).and_then(|c| c.parse::<f64>().ok());
    let (year, premiere) = first("dc:date").map(|d| date_of(&d)).unwrap_or_default();
    let mut provider_ids = BTreeMap::new();
    for (scheme, key) in [("AMAZON", "Amazon"), ("GOOGLE", "GoogleBooks"), ("ISBN", "ISBN")] {
        let id = root.all("dc:identifier").into_iter().find(|n| n.attr("opf:scheme") == Some(scheme)).map(|n| n.text.clone()).filter(|t| !t.is_empty());
        if let Some(id) = id {
            provider_ids.insert(key.to_owned(), id);
        }
    }
    // A subject may hold several genres, split as Jellyfin splits them; each name once.
    let mut genres: Vec<String> = Vec::new();
    for subject in root.all("dc:subject") {
        for genre in subject.text.replace(" - ", ";").split(['/', '&', ',', ';']).map(str::trim).filter(|g| !g.is_empty()) {
            if !genres.iter().any(|g| g == genre) {
                genres.push(genre.to_owned());
            }
        }
    }
    let people = root
        .all("dc:creator")
        .into_iter()
        .flat_map(|creator| {
            let kind = creator_kind(creator.attr("opf:role").unwrap_or_default());
            creator.text.split(';').map(str::trim).filter(|n| !n.is_empty()).map(|n| (spaced_initials(&inverted(n)), kind)).collect::<Vec<_>>()
        })
        .collect();

    Book {
        name,
        sort_name,
        overview: first("dc:description").map(|d| strip_html(&d)).filter(|d| !d.is_empty()),
        year,
        premiere,
        original_language: first("dc:language"),
        original_title: None,
        index_number: number("calibre:series_index").map(f64::round_ties_even).map(|n| n as i32),
        community_rating: number("calibre:rating").map(f64::round_ties_even),
        studios: first("dc:publisher").into_iter().collect(),
        genres,
        provider_ids,
        people,
    }
}

/// The metadata of a ComicInfo.xml, as Jellyfin's `ComicInfoReader` reads it.
fn read_comic_info(xml: &str) -> Book {
    let Some(root) = tree(xml) else { return Book::default() };
    let text = |name: &str| root.kids.iter().find(|k| k.name == name).map(|k| k.text.as_str()).filter(|t| !t.is_empty());
    let number = |name: &str| text(name).and_then(|t| t.parse::<i32>().ok());
    let list = |name: &str| text(name).map(|t| t.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect::<Vec<_>>()).unwrap_or_default();
    let year = number("Year");
    // As Jellyfin, the date needs its three parts: a missing month or day gives none.
    let premiere = match (year, number("Month"), number("Day")) {
        (Some(y), Some(m), Some(d)) => format!("{y:04}-{m:02}-{d:02}").parse().ok(),
        _ => None,
    };
    let people = [("Writer", "Author"), ("Penciller", "Penciller"), ("Inker", "Inker"), ("Letterer", "Letterer"), ("CoverArtist", "CoverArtist"), ("Colourist", "Colorist")]
        .into_iter()
        .flat_map(|(tag, kind)| list(tag).into_iter().map(move |name| (name, kind)))
        .collect();
    let manga = text("Manga").is_some_and(|m| m.eq_ignore_ascii_case("Yes"));

    Book {
        name: text("Title").map(str::to_owned),
        overview: text("Summary").map(strip_html).filter(|s| !s.is_empty()),
        year,
        premiere,
        original_language: text("LanguageISO").map(str::to_owned),
        original_title: if manga { text("AlternateSeries").map(str::to_owned) } else { None },
        index_number: number("Number"),
        studios: text("Publisher").map(str::to_owned).into_iter().collect(),
        genres: list("Genre"),
        people,
        ..Book::default()
    }
}

/// The year and the date of a date: `YYYY-MM-DD`, or only the year, which is taken as the first of January.
pub fn date_of(date: &str) -> (Option<i32>, Option<Date>) {
    let year = date.get(..4).and_then(|y| y.parse::<i32>().ok());
    let full: Option<Date> = date.get(..10).and_then(|d| d.parse().ok());
    (year, full.or_else(|| format!("{:04}-01-01", year?).parse().ok()))
}

/// The kind of a creator from its MARC relator role, as Jellyfin maps them; an author when the role is none of them.
fn creator_kind(role: &str) -> &'static str {
    match role {
        "arr" => "Arranger",
        "art" => "Artist",
        "edt" => "Editor",
        "ill" => "Illustrator",
        "lyr" => "Lyricist",
        "mus" => "AlbumArtist",
        "nrt" => "Narrator",
        "oth" => "Unknown",
        "trl" => "Translator",
        _ => "Author",
    }
}

/// "Last, First" as "First Last"; a name without a first part is kept as it is.
fn inverted(name: &str) -> String {
    match name.split_once(',') {
        Some((last, first)) if !last.trim().is_empty() && !first.trim().is_empty() => format!("{} {}", first.trim(), last.trim()),
        _ => name.to_owned(),
    }
}

/// A space after each initial's dot, as Jellyfin writes "J. R. R.": a dot after a letter and before a non-blank.
fn spaced_initials(name: &str) -> String {
    let mut out = String::new();
    let mut prev = None;
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '.' && prev.is_some_and(char::is_alphabetic) && chars.peek().is_some_and(|n| !n.is_whitespace()) {
            out.push(' ');
        }
        prev = Some(c);
    }
    out
}

/// The text of an HTML fragment with its tags removed, as Jellyfin's `StripHtml` does.
fn strip_html(html: &str) -> String {
    let mut text = String::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else { break };
        text.push_str(&rest[..start]);
        rest = &rest[start + end + 1..];
    }
    text.push_str(rest);
    text.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use crate::archives::{write, zip};

    use super::*;

    #[test]
    fn opf_fields_are_read() {
        let xml = r#"<package xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf"><metadata>
            <dc:title>Le Titre</dc:title>
            <dc:creator opf:role="aut">Doe, Jane</dc:creator>
            <dc:creator opf:role="nrt">John Smith</dc:creator>
            <dc:description>&lt;p&gt;Un &lt;b&gt;livre&lt;/b&gt;&lt;/p&gt;</dc:description>
            <dc:publisher>Editions</dc:publisher>
            <dc:date>2001-03-12</dc:date>
            <dc:language>fr</dc:language>
            <dc:subject>Fiction / Policier</dc:subject>
            <dc:subject>Roman</dc:subject>
            <dc:identifier opf:scheme="ISBN">9782070360024</dc:identifier>
        </metadata></package>"#;
        let meta = read_opf(xml);
        assert_eq!(meta.name.as_deref(), Some("Le Titre"));
        assert_eq!(meta.people, [("Jane Doe".to_owned(), "Author"), ("John Smith".to_owned(), "Narrator")]);
        assert_eq!(meta.overview.as_deref(), Some("Un livre"));
        assert_eq!((meta.year, meta.premiere), (Some(2001), "2001-03-12".parse().ok()));
        assert_eq!(meta.studios, ["Editions"]);
        assert_eq!(meta.original_language.as_deref(), Some("fr"));
        assert_eq!(meta.genres, ["Fiction", "Policier", "Roman"]);
        assert_eq!(meta.provider_ids.get("ISBN").map(String::as_str), Some("9782070360024"));
    }

    #[test]
    fn comic_info_fields_are_read() {
        let xml = "<ComicInfo><Title>Tome</Title><Series>Saga</Series><Number>3</Number><Summary>Un</Summary><Year>2012</Year><Month>5</Month><Day>7</Day><Genre>Action, Aventure</Genre><Publisher>Pub</Publisher><Writer>A, B</Writer><Penciller>C</Penciller></ComicInfo>";
        let meta = read_comic_info(xml);
        assert_eq!(meta.name.as_deref(), Some("Tome"));
        assert_eq!((meta.index_number, meta.year), (Some(3), Some(2012)));
        assert_eq!(meta.premiere, "2012-05-07".parse().ok());
        assert_eq!(meta.genres, ["Action", "Aventure"]);
        assert_eq!(meta.studios, ["Pub"]);
        assert_eq!(meta.people, [("A".to_owned(), "Author"), ("B".to_owned(), "Author"), ("C".to_owned(), "Penciller")]);
    }

    #[test]
    fn broken_xml_gives_no_metadata() {
        assert_eq!(read_opf("<package><dc:title>x"), Book::default());
        assert_eq!(read_comic_info("<ComicInfo"), Book::default());
    }

    #[test]
    fn epub_package_is_read_from_its_archive() {
        let container: &[u8] = br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;
        let opf: &[u8] = b"<package><metadata><dc:title>Sample Book</dc:title></metadata></package>";
        let archive = zip(&[("META-INF/container.xml", container), ("OEBPS/content.opf", opf)]);
        assert_eq!(book_meta(&write("package.epub", &archive), None).name.as_deref(), Some("Sample Book"));
    }

    #[test]
    fn listed_sidecar_replaces_the_package_of_the_book() {
        let sidecar = write("sidecar.opf", b"<package><metadata><dc:title>Sample Sidecar</dc:title></metadata></package>");
        assert_eq!(book_meta(Path::new("sample-listed.epub"), Some(&*sidecar)).name.as_deref(), Some("Sample Sidecar"));
    }

    #[test]
    fn pdf_has_no_metadata() {
        assert_eq!(book_meta(&write("sample.pdf", b"%PDF-1.4"), None), Book::default());
    }

    #[test]
    fn comic_without_comic_info_has_no_metadata() {
        assert_eq!(book_meta(&write("no-info.cbz", &zip(&[("a.jpg", b"JPGA")])), None), Book::default());
    }

    #[test]
    fn unreadable_epub_has_no_metadata() {
        assert_eq!(book_meta(&write("broken.epub", b"not a zip at all"), None), Book::default());
    }

    #[test]
    fn full_date_is_read_with_its_year() {
        assert_eq!(date_of("2001-03-12"), (Some(2001), "2001-03-12".parse().ok()));
    }

    #[test]
    fn year_alone_is_the_first_of_january() {
        assert_eq!(date_of("1999"), (Some(1999), "1999-01-01".parse().ok()));
    }

    #[test]
    fn malformed_date_gives_nothing() {
        assert_eq!(date_of("abc"), (None, None));
    }
}
