use std::path::Path;

use laravel::time::civil::Date;

use larafin_xml::tree;

/// The fields of a NFO file; a field it does not name stays None or empty.
#[derive(Debug, Default, PartialEq)]
pub struct Nfo {
    pub title: Option<String>,
    pub original_title: Option<String>,
    pub original_language: Option<String>,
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
    pub trailer: Option<String>,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub airs_before_season: Option<i32>,
    pub airs_after_season: Option<i32>,
    pub airs_before_episode: Option<i32>,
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
            "originallanguage" => nfo.original_language = text,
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
            "artist" => nfo.artists.extend(text),
            "album" => nfo.album = text,
            "uniqueid" => {
                let key = match node.attr("type") {
                    Some("tmdb") => "Tmdb",
                    Some("imdb") => "Imdb",
                    Some("tvdb") => "Tvdb",
                    _ => "",
                };
                nfo.provider_ids.extend(text.filter(|_| !key.is_empty()).map(|id| (key.to_owned(), id)));
            }
            "trailer" => nfo.trailer = text.and_then(|t| trailer_url(&t)),
            "airsbefore_season" => nfo.airs_before_season = value.parse().ok(),
            "airsafter_season" => nfo.airs_after_season = value.parse().ok(),
            "airsbefore_episode" => nfo.airs_before_episode = value.parse().ok(),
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

fn some(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

/// A Kodi plugin trailer (`plugin://…videoid=ID`) becomes its watch page; a web address stays as it is.
fn trailer_url(text: &str) -> Option<String> {
    if text.starts_with("plugin://") {
        let id = text.split("videoid=").nth(1)?.split('&').next()?;
        return some(id).map(|id| format!("https://www.youtube.com/watch?v={id}"));
    }
    (text.starts_with("http://") || text.starts_with("https://")).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_movie_fields() {
        let xml = r#"<?xml version="1.0"?>
<movie>
  <title>Alien</title>
  <originallanguage>en</originallanguage>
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
        assert_eq!(nfo.original_language.as_deref(), Some("en"));
        assert_eq!((nfo.year, nfo.runtime_minutes), (Some(1979), Some(117)));
        assert_eq!(nfo.premiere, "1979-06-22".parse().ok());
        assert_eq!(nfo.overview.as_deref(), Some("A crew & a cat"));
        assert_eq!(nfo.genres, ["Horror", "Sci-Fi"]);
        assert_eq!(nfo.studios, ["20th Century Fox"]);
        assert_eq!(nfo.provider_ids, [("Imdb".to_owned(), "tt0078748".to_owned()), ("Tmdb".to_owned(), "348".to_owned())]);
        assert_eq!(nfo.actors, [("Sigourney Weaver".to_owned(), Some("Ripley".to_owned())), ("Tom Skerritt".to_owned(), None)]);
    }

    #[test]
    fn reads_trailer_kinds() {
        let trailer = |t: &str| parse(&format!("<movie><trailer>{t}</trailer></movie>")).trailer;
        assert_eq!(trailer("plugin://plugin.video.youtube/?action=play_video&amp;videoid=abc123").as_deref(), Some("https://www.youtube.com/watch?v=abc123"));
        assert_eq!(trailer("https://example.com/teaser.mp4").as_deref(), Some("https://example.com/teaser.mp4"));
        assert_eq!(trailer(""), None);
    }

    #[test]
    fn reads_airs_tags() {
        let nfo = parse("<episodedetails><airsbefore_season>1</airsbefore_season><airsbefore_episode>2</airsbefore_episode><airsafter_season>3</airsafter_season></episodedetails>");
        assert_eq!((nfo.airs_before_season, nfo.airs_after_season, nfo.airs_before_episode), (Some(1), Some(3), Some(2)));
    }

    #[test]
    fn broken_xml_gives_nothing() {
        assert_eq!(parse("<movie><title>Alien</title>"), Nfo::default());
        assert_eq!(parse("not xml"), Nfo::default());
    }

    #[test]
    fn empty_file_gives_nothing() {
        assert_eq!(parse(""), Nfo::default());
    }

    #[test]
    fn empty_fields_stay_unset() {
        let nfo = parse("<movie><title></title><plot/><genre></genre></movie>");
        assert_eq!((nfo.title, nfo.overview), (None, None));
        assert!(nfo.genres.is_empty());
    }

    #[test]
    fn text_before_the_root_is_ignored() {
        let nfo = parse("Watch at https://example.com/page\n<movie><title>Sample Film</title></movie>");
        assert_eq!(nfo.title.as_deref(), Some("Sample Film"));
    }

    #[test]
    fn address_alone_gives_nothing() {
        assert_eq!(parse("https://www.themoviedb.org/movie/348"), Nfo::default());
    }

    #[test]
    fn truncated_inside_a_tag_gives_nothing() {
        assert_eq!(parse("<movie><title>Sample Film</ti"), Nfo::default());
    }

    #[test]
    fn first_episode_of_a_two_episode_file_is_read() {
        let nfo = parse("<episodedetails><title>First</title></episodedetails>\n<episodedetails><title>Second</title></episodedetails>");
        assert_eq!(nfo.title.as_deref(), Some("First"));
    }

    #[test]
    fn malformed_dates_give_no_date() {
        let nfo = parse("<movie><year>19x9</year><premiered>1979-13-45</premiered></movie>");
        assert_eq!((nfo.year, nfo.premiere), (None, None));
    }

    #[test]
    fn missing_file_gives_nothing() {
        assert_eq!(read_nfo(Path::new("missing-sample.nfo")), None);
    }

    #[test]
    fn file_is_read_from_disk() {
        let path = std::env::temp_dir().join("larafin-nfo-file-is-read-from-disk.nfo");
        std::fs::write(&path, "<movie><title>Sample Film</title></movie>").unwrap();
        let nfo = read_nfo(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(nfo.unwrap().title.as_deref(), Some("Sample Film"));
    }
}
