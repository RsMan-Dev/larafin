//! Kodi-style NFO files (`movie.nfo`, `tvshow.nfo`, `<episode>.nfo`): what they name overrides the file name.

use std::path::Path;

use laravel::time::civil::Date;

/// The fields of a NFO file; a field it does not name stays None or empty.
#[derive(Debug, Default, PartialEq)]
pub struct Nfo {
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub sort_title: Option<String>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    pub year: Option<i32>,
    pub premiere: Option<Date>,
    pub rating: Option<f64>,
    pub runtime_minutes: Option<i32>,
    pub official_rating: Option<String>,
    pub genres: Vec<String>,
    pub studios: Vec<String>,
    pub provider_ids: Vec<(String, String)>,
    pub actors: Vec<(String, Option<String>)>,
}

/// The NFO file at `path`, None when it cannot be read.
pub fn read_nfo(path: &Path) -> Option<Nfo> {
    Some(parse(&std::fs::read_to_string(path).ok()?))
}

fn parse(xml: &str) -> Nfo {
    let mut nfo = Nfo::default();
    let Some(root) = tree(xml) else { return nfo };
    for node in &root.kids {
        let (text, value) = (some(&node.text), node.text.as_str());
        match node.name.as_str() {
            "title" => nfo.title = text,
            "originaltitle" => nfo.original_title = text,
            "sorttitle" => nfo.sort_title = text,
            "plot" => nfo.overview = text,
            "tagline" => nfo.tagline = text,
            "year" => nfo.year = value.parse().ok(),
            "premiered" | "aired" => nfo.premiere = nfo.premiere.or(value.parse().ok()),
            "rating" => nfo.rating = value.parse().ok(),
            "runtime" => nfo.runtime_minutes = value.split(|c: char| !c.is_ascii_digit()).next().and_then(|d| d.parse().ok()),
            "mpaa" => nfo.official_rating = text,
            "genre" => nfo.genres.extend(text),
            "studio" => nfo.studios.extend(text),
            "uniqueid" => {
                let key = match node.kind.as_deref() {
                    Some("tmdb") => "Tmdb",
                    Some("imdb") => "Imdb",
                    Some("tvdb") => "Tvdb",
                    _ => "",
                };
                nfo.provider_ids.extend(text.filter(|_| !key.is_empty()).map(|id| (key.to_owned(), id)));
            }
            "tmdbid" => nfo.provider_ids.extend(text.map(|id| ("Tmdb".to_owned(), id))),
            "imdbid" => nfo.provider_ids.extend(text.map(|id| ("Imdb".to_owned(), id))),
            "actor" => {
                let field = |name: &str| node.kids.iter().find(|k| k.name == name).and_then(|k| some(&k.text));
                nfo.actors.extend(field("name").map(|name| (name, field("role"))));
            }
            _ => {}
        }
    }
    nfo
}

/// An element: its name, its `type` attribute, its text and its child elements.
struct Node {
    name: String,
    kind: Option<String>,
    text: String,
    kids: Vec<Node>,
}

impl Node {
    fn new(tag: &str) -> Node {
        let tag = tag.trim_end_matches('/');
        let name = tag.split_whitespace().next().unwrap_or_default();
        let kind = tag.split_once("type=\"").and_then(|(_, rest)| rest.split('"').next()).map(str::to_owned);
        Node { name: name.to_owned(), kind, text: String::new(), kids: Vec::new() }
    }
}

/// The root element of a document. Only what NFO files use: no namespaces, CDATA or attributes but `type`.
fn tree(xml: &str) -> Option<Node> {
    let mut stack: Vec<Node> = Vec::new();
    let mut text = "";
    for piece in xml.split('<').skip(1) {
        let (tag, after) = piece.split_once('>')?;
        let mut closed = None;
        if tag.starts_with('/') {
            let mut node = stack.pop()?;
            node.text = unescape(text.trim());
            closed = Some(node);
        } else if tag.ends_with('/') {
            closed = Some(Node::new(tag));
        } else if !tag.starts_with(['?', '!']) {
            stack.push(Node::new(tag));
        }
        if let Some(node) = closed {
            match stack.last_mut() {
                Some(parent) => parent.kids.push(node),
                None => return Some(node),
            }
        }
        text = after;
    }
    None
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn some(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_movie_fields() {
        let xml = r#"<?xml version="1.0"?>
<movie>
  <title>Alien</title>
  <year>1979</year>
  <premiered>1979-06-22</premiered>
  <runtime>117 min</runtime>
  <plot>A crew &amp; a cat</plot>
  <genre>Horror</genre>
  <genre>Sci-Fi</genre>
  <studio>20th Century Fox</studio>
  <uniqueid type="imdb" default="true">tt0078748</uniqueid>
  <tmdbid>348</tmdbid>
  <actor><name>Sigourney Weaver</name><role>Ripley</role></actor>
  <actor><name>Tom Skerritt</name></actor>
</movie>"#;
        let nfo = parse(xml);
        assert_eq!(nfo.title.as_deref(), Some("Alien"));
        assert_eq!((nfo.year, nfo.runtime_minutes), (Some(1979), Some(117)));
        assert_eq!(nfo.premiere, "1979-06-22".parse().ok());
        assert_eq!(nfo.overview.as_deref(), Some("A crew & a cat"));
        assert_eq!(nfo.genres, ["Horror", "Sci-Fi"]);
        assert_eq!(nfo.studios, ["20th Century Fox"]);
        assert_eq!(nfo.provider_ids, [("Imdb".to_owned(), "tt0078748".to_owned()), ("Tmdb".to_owned(), "348".to_owned())]);
        assert_eq!(nfo.actors, [("Sigourney Weaver".to_owned(), Some("Ripley".to_owned())), ("Tom Skerritt".to_owned(), None)]);
    }

    #[test]
    fn broken_xml_gives_nothing() {
        assert_eq!(parse("<movie><title>Alien</title>"), Nfo::default());
        assert_eq!(parse("not xml"), Nfo::default());
    }
}
