//! XMLTV guides: `<channel id>` names a guide channel, `<programme>` gives one programme with its start and stop times.

use laravel::time::Timestamp;
use laravel::time::fmt::strtime;

use larafin_db::GuideChannel;
use larafin_xml::{Node, tree};

/// The flags a programme shows in the guide; each provider reads them its own way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Kinds {
    pub movie: bool,
    pub series: bool,
    pub news: bool,
    pub sports: bool,
    pub kids: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GuideProgram {
    pub channel: String,
    pub start: Timestamp,
    pub stop: Timestamp,
    pub title: String,
    pub sub_title: Option<String>,
    pub desc: Option<String>,
    pub categories: Vec<String>,
    pub kinds: Kinds,
    /// Season and episode from `<episode-num system="xmltv_ns">`, counted from one.
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub year: Option<i32>,
    /// `<previously-shown>` without `<new>`.
    pub is_repeat: bool,
    pub is_live: bool,
    pub is_premiere: bool,
    pub icon: Option<String>,
    pub thumb: Option<String>,
    pub backdrop: Option<String>,
    pub logo: Option<String>,
    /// The first `<star-rating><value>` on the 0-10 scale: `3/5` is 6.0, a bare value is taken as it is.
    pub community_rating: Option<f64>,
    /// The first `<rating><value>`, as Jellyfin's `OfficialRating`.
    pub rating: Option<String>,
}

impl GuideProgram {
    /// Whether one of its categories is one of `names`, whatever the case.
    pub fn has(&self, names: &[&str]) -> bool {
        self.categories.iter().any(|c| names.iter().any(|n| c.eq_ignore_ascii_case(n)))
    }
}

/// The guide channels and the programmes of an XMLTV document; a malformed element is skipped.
pub(crate) fn parse_xmltv(text: &str) -> (Vec<GuideChannel>, Vec<GuideProgram>) {
    let (mut channels, mut programs) = (Vec::new(), Vec::new());
    let Some(root) = tree(text) else { return (channels, programs) };
    for node in &root.kids {
        match node.name.as_str() {
            "channel" => channels.extend(guide_channel(node)),
            "programme" => programs.extend(guide_program(node)),
            _ => {}
        }
    }
    (channels, programs)
}

fn guide_channel(node: &Node) -> Option<GuideChannel> {
    let id = node.attr("id")?.to_owned();
    let name = child(node, "display-name").unwrap_or_else(|| id.clone());
    Some(GuideChannel { id, name })
}

pub(crate) fn guide_program(node: &Node) -> Option<GuideProgram> {
    let has = |name: &str| node.kids.iter().any(|k| k.name == name);
    let episode = node.kids.iter().find(|k| k.name == "episode-num" && k.attr("system") == Some("xmltv_ns")).map(|k| xmltv_ns(&k.text));
    let mut program = GuideProgram {
        channel: node.attr("channel")?.to_owned(),
        start: xmltv_time(node.attr("start")?)?,
        stop: xmltv_time(node.attr("stop")?)?,
        title: child(node, "title")?,
        sub_title: child(node, "sub-title"),
        desc: child(node, "desc"),
        categories: node.kids.iter().filter(|k| k.name == "category").map(|k| k.text.clone()).collect(),
        kinds: Kinds::default(),
        season: episode.and_then(|e| e.0),
        episode: episode.and_then(|e| e.1),
        year: child(node, "date").and_then(|d| d.get(..4)?.parse().ok()),
        is_repeat: has("previously-shown") && !has("new"),
        is_live: has("live"),
        is_premiere: has("premiere"),
        thumb: None,
        backdrop: None,
        logo: None,
        icon: node.kids.iter().find(|k| k.name == "icon").and_then(|k| k.attr("src")).filter(|s| !s.is_empty()).map(str::to_owned),
        rating: node.kids.iter().find(|k| k.name == "rating").and_then(|r| child(r, "value")),
        community_rating: star_rating(node),
    };
    // Jellyfin's XmlTv reads the flags from the categories, and a film has no episode (XmlTvListingsProvider.cs:262-330).
    let movie = program.has(&MOVIE);
    program.kinds = Kinds {
        movie,
        series: !movie && (episode.is_some() || program.sub_title.is_some()),
        news: program.has(&NEWS),
        sports: program.has(&SPORTS),
        kids: program.has(&KIDS),
    };
    if movie {
        program.sub_title = None;
        program.season = None;
        program.episode = None;
    }
    Some(program)
}

// Jellyfin's default category lists (ListingsProviderInfo.cs:13-17).
const MOVIE: [&str; 1] = ["movie"];

const NEWS: [&str; 4] = ["news", "journalism", "documentary", "current affairs"];

const SPORTS: [&str; 4] = ["sports", "basketball", "baseball", "football"];

const KIDS: [&str; 5] = ["kids", "family", "children", "childrens", "disney"];

/// `0 . 4 . 0/1`: zero-based season and episode, either of them may be missing.
fn xmltv_ns(text: &str) -> (Option<i32>, Option<i32>) {
    let mut parts = text.split('.').map(|p| p.split('/').next().unwrap_or("").trim().parse::<i32>().ok().map(|n| n + 1));
    (parts.next().flatten(), parts.next().flatten())
}

fn child(node: &Node, name: &str) -> Option<String> {
    node.kids.iter().find(|k| k.name == name).map(|k| k.text.clone()).filter(|t| !t.is_empty())
}

/// `20261203180000 +0100`: the local time and its UTC offset, read as UTC when the offset is missing.
fn xmltv_time(text: &str) -> Option<Timestamp> {
    match strtime::parse("%Y%m%d%H%M%S %z", text) {
        Ok(time) => time.to_timestamp().ok(),
        Err(_) => strtime::parse("%Y%m%d%H%M%S", text).ok()?.to_datetime().ok()?.in_tz("UTC").ok().map(|z| z.timestamp()),
    }
}

pub(crate) fn star_rating(node: &Node) -> Option<f64> {
    let text = node.kids.iter().find(|k| k.name == "star-rating").and_then(|r| child(r, "value"))?;
    match text.split_once('/') {
        Some((num, den)) => Some(num.trim().parse::<f64>().ok()? / den.trim().parse::<f64>().ok().filter(|d| *d > 0.0)? * 10.0),
        None => text.trim().parse().ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_channels_and_programmes_in_utc() {
        let xml = r#"<?xml version="1.0"?>
<tv>
  <channel id="news.1"><display-name>News One</display-name></channel>
  <programme start="20261203180000 +0100" stop="20261203190000 +0100" channel="news.1">
    <title>Evening</title><sub-title>Weather &amp; more</sub-title><desc>Daily.</desc><category>News</category>
  </programme>
  <programme start="20261203200000 +0000" stop="20261203220000 +0000" channel="news.1">
    <title>Alien</title><category>Movie</category>
  </programme>
</tv>"#;
        let (channels, programs) = parse_xmltv(xml);
        assert_eq!(channels, vec![GuideChannel { id: "news.1".into(), name: "News One".into() }]);
        assert_eq!(programs.len(), 2);
        assert_eq!(programs[0].start.to_string(), "2026-12-03T17:00:00Z");
        assert_eq!(programs[0].stop.to_string(), "2026-12-03T18:00:00Z");
        assert_eq!(programs[0].sub_title.as_deref(), Some("Weather & more"));
        assert!(programs[1].has(&["movie"]) && !programs[0].has(&["movie"]));
        assert_eq!(xmltv_time("20261203180000 -0230").unwrap().to_string(), "2026-12-03T20:30:00Z");
        assert_eq!(xmltv_time("20261203180000").unwrap().to_string(), "2026-12-03T18:00:00Z");
        assert!(xmltv_time("2026").is_none());
        assert_eq!(xmltv_ns("0 . 4 . 0/1"), (Some(1), Some(5)));
        assert_eq!(xmltv_ns(". 2 ."), (None, Some(3)));
    }

    #[test]
    fn reads_episode_numbers_and_airing_flags() {
        let xml = r#"<tv><programme start="20261203180000" stop="20261203190000" channel="a">
    <title>Show</title><episode-num system="xmltv_ns">1.2.</episode-num><date>20190514</date><previously-shown/><live/>
  </programme></tv>"#;
        let p = &parse_xmltv(xml).1[0];
        assert_eq!((p.season, p.episode, p.year), (Some(2), Some(3), Some(2019)));
        assert!(p.is_repeat && p.is_live && !p.is_premiere);
        assert_eq!(parse_xmltv(r#"<tv><programme start="20261203180000" stop="20261203190000" channel="a"><title>T</title><rating system="VCHIP"><value>TV-14</value></rating></programme></tv>"#).1[0].rating.as_deref(), Some("TV-14"));
        let stars = |s: &str| parse_xmltv(&format!(r#"<tv><programme start="20261203180000" stop="20261203190000" channel="a"><title>T</title><star-rating><value>{s}</value></star-rating></programme></tv>"#)).1[0].community_rating;
        assert_eq!((stars("3/5"), stars("7.5")), (Some(6.0), Some(7.5)));
        assert_eq!(stars("3/0"), None);
    }
}
